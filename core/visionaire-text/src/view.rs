//! One look at a document: what is selected, what is folded, how the lines
//! are broken into rows. A split editor is two views of one document.

use std::ops::Range;
use std::sync::{Arc, Mutex};

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::doc::{Change, Doc, Sel, Splice, map};
use crate::fold::{self, Fold};
use crate::linevec::{HIDDEN, LineVec};
use crate::measure::{Breaks, LONG, Metrics};

#[derive(Clone)]
pub struct Layout {
    pub metrics: Arc<Metrics>,
    /// The width of a row; `None`: lines aren't broken.
    pub wrap: Option<f32>,
    /// How many more spaces the rows after the first are moved by.
    pub hang: f32,
}

/// A row on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub row: u64,
    pub line: usize,
    pub sub: usize,
    /// In the whole text.
    pub start: usize,
    pub end: usize,
    /// Where its line starts.
    pub line_start: usize,
    /// How far it is moved to the right.
    pub indent: f32,
    pub is_last: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    PageUp,
    PageDown,
    RowStart,
    RowEnd,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
    /// To the next empty line.
    BlockUp,
    BlockDown,
}

/// What happened to the lines since the shell last drew them.
#[derive(Clone, Debug, PartialEq)]
pub enum Shift {
    Lines(Vec<Splice>),
    All,
}

pub struct View {
    pub sels: Vec<Sel>,
    /// The one that was made last: the screen follows it.
    pub main: usize,
    pub layout: Layout,
    pub folds: Vec<Fold>,
    /// Text being composed with an input method.
    pub marked: Option<Range<usize>>,
    /// Rows a page has, for the page keys.
    pub page: u64,
    pub shift: Shift,
    rows: LineVec,
    /// The widest line there was, when lines aren't broken.
    pub widest: f32,
    long: Mutex<Vec<Long>>,
}

/// How a very long line is broken, to break only a part of it again.
struct Long {
    line: usize,
    /// Of the text it was made for, and where it is in it.
    revision: u64,
    at: Range<usize>,
    breaks: Arc<Breaks>,
}

impl View {
    pub fn new(doc: &Doc, layout: Layout) -> View {
        let mut v = View {
            sels: vec![Sel::caret(0)],
            main: 0,
            layout,
            folds: vec![],
            marked: None,
            page: 40,
            shift: Shift::All,
            rows: LineVec::default(),
            widest: 0.0,
            long: Mutex::default(),
        };
        v.reflow(doc);
        v
    }

    pub fn main_sel(&self) -> Sel {
        self.sels[self.main.min(self.sels.len() - 1)]
    }

    // ----- rows ---------------------------------------------------------------

    /// Breaks all lines again. Large files on several cores.
    pub fn reflow(&mut self, doc: &Doc) {
        let n = doc.text.lines();
        self.widest = 0.0;
        self.long.lock().unwrap().clear();
        let Layout { metrics, wrap, hang } = &self.layout;
        let Some(width) = *wrap else {
            self.rows = LineVec::filled(n, 1);
            self.widest = widest(doc, metrics, 0..n);
            self.hide();
            return;
        };
        let cores = if doc.text.len() < 1 << 20 { 1 } else { std::thread::available_parallelism().map_or(4, |c| c.get()).min(8) };
        let part = n.div_ceil(cores).max(1);
        let count = |from: usize| {
            let to = (from + part).min(n);
            let mut out = Vec::with_capacity(to - from);
            doc.text.each_line(from, |i, l| {
                if i >= to {
                    return false;
                }
                out.push(metrics.rows(l, width, *hang));
                i + 1 < to
            });
            out
        };
        self.rows = if cores == 1 {
            LineVec::from_iter(count(0))
        } else {
            std::thread::scope(|t| {
                let jobs: Vec<_> = (0..n).step_by(part).map(|from| t.spawn(move || count(from))).collect();
                LineVec::from_iter(jobs.into_iter().flat_map(|j| j.join().unwrap()).collect::<Vec<_>>())
            })
        };
        self.hide();
    }

    fn hide(&mut self) {
        let folds = std::mem::take(&mut self.folds);
        for f in &folds {
            self.rows.update(f.hidden().start.min(self.rows.len())..f.hidden().end.min(self.rows.len()), |_, v| v | HIDDEN);
        }
        self.folds = folds;
    }

    pub fn total_rows(&self) -> u64 {
        self.rows.total()
    }

    pub fn is_hidden(&self, line: usize) -> bool {
        self.rows.get(line) & HIDDEN != 0
    }

    pub fn breaks(&self, doc: &Doc, line: usize, text: &str) -> Arc<Breaks> {
        let Some(width) = self.layout.wrap else { return Arc::default() };
        if self.rows.get(line) & !HIDDEN <= 1 {
            return Arc::default();
        }
        let make = || Arc::new(self.layout.metrics.breaks(text, width, self.layout.hang));
        if text.len() < LONG {
            return make();
        }
        let mut long = self.long.lock().unwrap();
        if let Some(l) = long.iter().find(|l| (l.line, l.revision) == (line, doc.revision)) {
            return l.breaks.clone();
        }
        let breaks = make();
        View::keep(&mut long, Long { line, revision: doc.revision, at: doc.text.line(line), breaks: breaks.clone() });
        breaks
    }

    fn keep(all: &mut Vec<Long>, l: Long) {
        if all.len() >= 6 {
            all.remove(0);
        }
        all.push(l);
    }

    /// Very long lines after an edit: those it didn't touch are where they
    /// moved to, those it did are broken again from there on.
    fn follow_long(&mut self, doc: &Doc, changes: &[Change], splices: &[Splice]) {
        let mut long = std::mem::take(self.long.get_mut().unwrap());
        let Some(width) = self.layout.wrap else { return };
        for l in long.drain(..) {
            // `Splice`s are from the last to the first, all in lines of the text before.
            let moved: isize = splices.iter().filter(|s| s.line + s.old <= l.line).map(|s| s.new as isize - s.old as isize).sum();
            let line = (l.line as isize + moved) as usize;
            let mine: Vec<&Splice> = splices.iter().filter(|s| s.line <= l.line && l.line < s.line + s.old).collect();
            let mut put = |line: usize, breaks: Arc<Breaks>| {
                if line < doc.text.lines() {
                    View::keep(self.long.get_mut().unwrap(), Long { line, revision: doc.revision, at: doc.text.line(line), breaks });
                }
            };
            if mine.is_empty() {
                put(line, l.breaks);
                continue;
            }
            // One line that stays one, or that is broken in two or more at one place.
            if !(mine.iter().all(|s| s.old == 1 && s.new == 1) || (mine.len() == 1 && mine[0].old == 1)) {
                continue;
            }
            let near = || changes.iter().filter(|c| c.at.start <= l.at.end && c.at.end >= l.at.start);
            let (Some(first), Some(last)) = (near().next(), near().next_back()) else { continue };
            if first.at.start < l.at.start || last.at.end > l.at.end {
                continue;
            }
            let (same, tail) = (first.at.start - l.at.start, l.at.end - last.at.end);
            let new = mine.iter().map(|s| s.new).max().unwrap_or(1);
            for k in if new == 1 { vec![line] } else { vec![line, line + new - 1] } {
                if k >= doc.text.lines() {
                    continue;
                }
                let text = doc.line_text(k);
                if text.len() < LONG {
                    continue;
                }
                let is_first = k == line;
                let end = if k == line + new - 1 && tail <= text.len() { (text.len() - tail, last.at.end - l.at.start) } else { (usize::MAX, 0) };
                let same = if is_first { same.min(text.len()) } else { 0 };
                put(k, Arc::new(self.layout.metrics.breaks_again(&text, width, self.layout.hang, &l.breaks, same, end)));
            }
        }
    }

    fn row(line: usize, sub: usize, before: u64, full: Range<usize>, b: &Breaks) -> Row {
        let start = if sub == 0 { full.start } else { full.start + b.at[sub - 1] as usize };
        let end = b.at.get(sub).map_or(full.end, |e| full.start + *e as usize);
        Row { row: before + sub as u64, line, sub, start, end, line_start: full.start, indent: if sub == 0 { 0.0 } else { b.indent }, is_last: sub == b.at.len() }
    }

    /// The row a place is in. A place in a fold is in the fold's own line.
    pub fn row_of(&self, doc: &Doc, at: usize, up: bool) -> Row {
        let mut line = doc.text.line_of(at);
        let mut at = at;
        while self.is_hidden(line) {
            let Some(f) = self.folds.iter().find(|f| f.hidden().contains(&line)) else { break };
            line = f.line;
            at = doc.text.line(line).end;
        }
        let full = doc.text.line(line);
        let text = doc.line_at(full.clone());
        let b = self.breaks(doc, line, &text);
        let k = (at.min(full.end) - full.start) as u32;
        let mut sub = b.at.partition_point(|s| *s <= k);
        if up && sub > 0 && b.at[sub - 1] == k {
            sub -= 1;
        }
        View::row(line, sub, self.rows.sum_before(line), full, &b)
    }

    pub fn row_at(&self, doc: &Doc, row: u64) -> Row {
        let row = row.min(self.total_rows().saturating_sub(1));
        let (line, sub) = self.rows.find(row);
        let full = doc.text.line(line);
        let text = doc.line_at(full.clone());
        let b = self.breaks(doc, line, &text);
        View::row(line, (sub as usize).min(b.at.len()), row - sub, full, &b)
    }

    /// The rows from `first` on, one after another.
    pub fn each_row(&self, doc: &Doc, first: u64, mut f: impl FnMut(Row, &str) -> bool) {
        let total = self.total_rows();
        if first >= total {
            return;
        }
        let (mut line, sub) = self.rows.find(first);
        let mut sub = sub as usize;
        let mut before = first - sub as u64;
        while line < self.rows.len() {
            if !self.is_hidden(line) {
                let full = doc.text.line(line);
                let text = doc.line_at(full.clone());
                let b = self.breaks(doc, line, &text);
                while sub <= b.at.len() {
                    if !f(View::row(line, sub, before, full.clone(), &b), &text) {
                        return;
                    }
                    sub += 1;
                }
                before += b.at.len() as u64 + 1;
            }
            sub = 0;
            line += 1;
        }
    }

    pub fn x_of(&self, doc: &Doc, row: &Row, at: usize) -> f32 {
        let text = doc.line_text(row.line);
        let s = row.line_start;
        row.indent + self.layout.metrics.x(&text, row.start - s..row.end - s, at.clamp(row.start, row.end) - s)
    }

    /// The place in a row nearest to `x`, and whether it is the row's end
    /// where the line goes on below.
    pub fn at_x(&self, doc: &Doc, row: &Row, x: f32) -> (usize, bool) {
        let text = doc.line_text(row.line);
        let s = row.line_start;
        let at = self.layout.metrics.at_x(&text, row.start - s..row.end - s, x - row.indent) + s;
        self.in_row(doc, row, at)
    }

    /// A place of this row: at its end the space it is broken after stays behind.
    pub fn in_row(&self, doc: &Doc, row: &Row, at: usize) -> (usize, bool) {
        let at = snap(doc, at.clamp(row.start, row.end));
        (at, at == row.end && !row.is_last)
    }

    // ----- the text changed ------------------------------------------------------

    /// Follows an edit: `None` splices when there were too many to follow.
    pub fn changed(&mut self, doc: &Doc, changes: &[Change], splices: Option<&[Splice]>) {
        let moved = |at| map(changes, at, false);
        self.marked = self.marked.take().map(|r| moved(r.start)..map(changes, r.end, true));
        for s in &mut self.sels {
            (s.anchor, s.head) = (map(changes, s.anchor, true), map(changes, s.head, true));
        }
        let Some(splices) = splices else {
            self.folds.clear();
            self.shift = Shift::All;
            self.reflow(doc);
            return;
        };
        for s in splices {
            self.rows.splice(s.line..s.line + s.old, std::iter::repeat_n(1, s.new));
            let mut gone = Vec::new();
            self.folds.retain_mut(|f| {
                let end = s.line + s.old;
                if f.line >= end {
                    f.line = f.line + s.new - s.old;
                    f.last = f.last + s.new - s.old;
                } else if f.last >= s.line {
                    // Only a change inside of the line that stays leaves the fold.
                    let keeps = s.line == f.line && s.old == 1 && s.new == 1;
                    if !keeps {
                        gone.push(*f);
                    }
                    return keeps;
                }
                true
            });
            for f in gone {
                // Its lines may have moved either way; what else is folded is hidden again below.
                let r = f.hidden();
                self.rows.update(r.start.min(s.line).min(self.rows.len())..(r.end + s.new).min(self.rows.len()), |_, v| v & !HIDDEN);
            }
            match &mut self.shift {
                Shift::Lines(l) if l.len() < 2000 => l.push(*s),
                other => *other = Shift::All,
            }
        }
        self.follow_long(doc, changes, splices);
        let mut shift = 0isize;
        for s in splices.iter().rev() {
            let line = (s.line as isize + shift).max(0) as usize;
            shift += s.new as isize - s.old as isize;
            let range = line..(line + s.new).min(self.rows.len());
            if self.layout.wrap.is_some()
                && range.len() < 8
            {
                for l in range {
                    // So that it is asked for as one of several rows.
                    self.rows.set(l, 2);
                    let n = self.breaks(doc, l, &doc.line_text(l)).at.len() as u32 + 1;
                    self.rows.set(l, n);
                }
            } else if let Some(width) = self.layout.wrap {
                let mut counts = Vec::with_capacity(range.len());
                doc.text.each_line(range.start, |i, l| {
                    counts.push(self.layout.metrics.rows(l, width, self.layout.hang));
                    i + 1 < range.end
                });
                let mut it = counts.into_iter();
                self.rows.update(range, |_, _| it.next().unwrap_or(1));
            } else {
                self.widest = self.widest.max(widest(doc, &self.layout.metrics, range));
            }
        }
        // A fold whose line doesn't open anything any more is no fold.
        let folds = std::mem::take(&mut self.folds);
        for f in folds {
            let near = splices.iter().any(|s| s.line.abs_diff(f.line) <= splices.len() + 1);
            if !near || fold::can(doc, f.line) {
                self.folds.push(f);
            } else {
                self.rows.update(f.hidden(), |_, v| v & !HIDDEN);
            }
        }
        self.hide();
    }

    // ----- folding ----------------------------------------------------------------

    pub fn is_folded(&self, line: usize) -> bool {
        self.folds.binary_search_by_key(&line, |f| f.line).is_ok()
    }

    pub fn fold(&mut self, doc: &Doc, f: Fold) {
        if let Err(i) = self.folds.binary_search_by_key(&f.line, |x| x.line) {
            self.folds.insert(i, f);
            self.rows.update(f.hidden(), |_, v| v | HIDDEN);
        }
        // What was selected inside now is the end of the line that stays.
        let end = doc.text.line(f.line).end;
        let hidden = end + 1..doc.text.line(f.last).end + 1;
        for s in &mut self.sels {
            if hidden.contains(&s.head) || hidden.contains(&s.anchor) {
                *s = Sel::caret(end);
            }
        }
        self.tidy();
    }

    pub fn unfold(&mut self, line: usize) -> bool {
        let Ok(i) = self.folds.binary_search_by_key(&line, |f| f.line) else { return false };
        let f = self.folds.remove(i);
        self.rows.update(f.hidden(), |_, v| v & !HIDDEN);
        self.hide();
        true
    }

    pub fn unfold_all(&mut self) {
        self.folds.clear();
        self.rows.update(0..self.rows.len(), |_, v| v & !HIDDEN);
    }

    pub fn fold_many(&mut self, doc: &Doc, folds: impl Iterator<Item = Fold>) {
        self.unfold_all();
        self.folds = folds.collect();
        self.folds.sort_by_key(|f| f.line);
        let mut on = vec![false; self.rows.len()];
        for f in &self.folds {
            on[f.hidden()].iter_mut().for_each(|x| *x = true);
        }
        self.rows.update(0..self.rows.len(), |i, v| if on[i] { v | HIDDEN } else { v });
        for i in 0..self.sels.len() {
            let mut line = doc.text.line_of(self.sels[i].head);
            if self.is_hidden(line) || self.is_hidden(doc.text.line_of(self.sels[i].anchor)) {
                while self.is_hidden(line) {
                    line -= 1;
                }
                self.sels[i] = Sel::caret(doc.text.line(line).end);
            }
        }
        self.tidy();
    }

    /// Opens every fold that hides a place.
    pub fn reveal(&mut self, doc: &Doc, at: usize) {
        let line = doc.text.line_of(at);
        while self.is_hidden(line) {
            let Some(f) = self.folds.iter().find(|f| f.hidden().contains(&line)).copied() else { break };
            self.unfold(f.line);
        }
    }

    // ----- selections ----------------------------------------------------------------

    /// In order, and those that meet become one.
    pub fn tidy(&mut self) {
        if self.sels.len() < 2 {
            self.main = 0;
            return;
        }
        let main = self.main_sel();
        self.sels.sort_by_key(|s| (s.range().start, s.range().end));
        let mut out: Vec<Sel> = Vec::with_capacity(self.sels.len());
        for s in self.sels.drain(..) {
            if let Some(l) = out.last_mut() {
                let (a, b) = (l.range(), s.range());
                if b.start < a.end || (b.start == a.end && (a.is_empty() || b.is_empty())) {
                    let whole = a.start..a.end.max(b.end);
                    *l = Sel { goal: l.goal, up: l.up, ..(if s.is_caret() { *l } else { s }).over(whole) };
                    continue;
                }
            }
            out.push(s);
        }
        self.sels = out;
        let at = main.range();
        self.main = self.sels.iter().position(|s| s.range().start <= at.start && s.range().end >= at.end).unwrap_or(0);
    }

    pub fn select(&mut self, doc: &Doc, sels: Vec<Sel>, main: usize) {
        if sels.is_empty() {
            return;
        }
        self.sels = sels.into_iter().map(|s| Sel { anchor: doc.text.clamp(s.anchor), head: doc.text.clamp(s.head), ..s }).collect();
        self.main = main.min(self.sels.len() - 1);
        self.tidy();
        // Nothing is selected where it can't be seen.
        for i in 0..if self.folds.is_empty() { 0 } else { self.sels.len() } {
            let s = self.sels[i];
            self.reveal(doc, s.head);
            self.reveal(doc, s.anchor);
        }
    }

    pub fn move_all(&mut self, doc: &Doc, m: Motion, extend: bool) {
        let moved: Vec<Sel> = self.sels.iter().map(|s| self.moved(doc, *s, m, extend)).collect();
        self.sels = moved;
        self.tidy();
    }

    fn moved(&self, doc: &Doc, s: Sel, m: Motion, extend: bool) -> Sel {
        let r = s.range();
        // Without shift an arrow first gives up what is selected.
        if !extend && !s.is_caret() {
            match m {
                Motion::Left => return Sel::caret(r.start),
                Motion::Right => return Sel::caret(r.end),
                _ => {}
            }
        }
        let from = match m {
            Motion::Up | Motion::PageUp | Motion::RowStart | Motion::LineStart if !extend => r.start,
            Motion::Down | Motion::PageDown | Motion::RowEnd | Motion::LineEnd if !extend => r.end,
            _ => s.head,
        };
        let (mut goal, mut up) = (None, false);
        let head = match m {
            Motion::Left => self.shown(doc, prev(doc, from), false),
            Motion::Right => self.shown(doc, next(doc, from), true),
            Motion::WordLeft => self.shown(doc, word_left(doc, from), false),
            Motion::WordRight => self.shown(doc, word_right(doc, from), true),
            Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown => {
                let row = self.row_of(doc, from, s.up);
                let x = s.goal.unwrap_or_else(|| self.x_of(doc, &row, from));
                goal = Some(x);
                let by = if matches!(m, Motion::Up | Motion::Down) { 1 } else { self.page.max(1) };
                let last = self.total_rows() - 1;
                if matches!(m, Motion::Up | Motion::PageUp) {
                    if row.row == 0 {
                        0
                    } else {
                        let (at, u) = self.at_x(doc, &self.row_at(doc, row.row.saturating_sub(by)), x);
                        up = u;
                        at
                    }
                } else if row.row == last {
                    doc.text.len()
                } else {
                    let (at, u) = self.at_x(doc, &self.row_at(doc, (row.row + by).min(last)), x);
                    up = u;
                    at
                }
            }
            Motion::RowStart => {
                let row = self.row_of(doc, from, s.up);
                let text = doc.text.slice(row.start..row.end);
                let first = row.start + text.len() - text.trim_start_matches([' ', '\t']).len();
                // First to the text, then to the edge.
                if row.sub == 0 && from != first { first } else { row.start }
            }
            Motion::RowEnd => {
                let row = self.row_of(doc, from, s.up);
                up = !row.is_last;
                row.end
            }
            Motion::LineStart => doc.text.line(doc.text.line_of(from)).start,
            Motion::LineEnd => doc.text.line(doc.text.line_of(from)).end,
            Motion::DocStart => 0,
            Motion::DocEnd => doc.text.len(),
            Motion::BlockUp => {
                let mut l = doc.text.line_of(from);
                while l > 0 && fold::blank(&doc.line_text(l)) {
                    l -= 1;
                }
                while l > 0 && !fold::blank(&doc.line_text(l)) {
                    l -= 1;
                }
                doc.text.line(l).start
            }
            Motion::BlockDown => {
                let (mut l, n) = (doc.text.line_of(from), doc.text.lines() - 1);
                while l < n && fold::blank(&doc.line_text(l)) {
                    l += 1;
                }
                while l < n && !fold::blank(&doc.line_text(l)) {
                    l += 1;
                }
                if l == n { doc.text.len() } else { doc.text.line(l).start }
            }
        };
        Sel { anchor: if extend { s.anchor } else { head }, head, goal, up }
    }

    /// The nearest place that isn't in a fold.
    fn shown(&self, doc: &Doc, at: usize, forward: bool) -> usize {
        let mut line = doc.text.line_of(at);
        if !self.is_hidden(line) {
            return at;
        }
        if forward {
            while line + 1 < self.rows.len() && self.is_hidden(line) {
                line += 1;
            }
            if !self.is_hidden(line) {
                return doc.text.line(line).start;
            }
        }
        while self.is_hidden(line) {
            line -= 1;
        }
        doc.text.line(line).end
    }

    /// One caret more on the row above or below each.
    pub fn add_row(&mut self, doc: &Doc, down: bool) {
        let mut all = self.sels.clone();
        let edge = if down { self.sels[self.sels.len() - 1] } else { self.sels[0] };
        let row = self.row_of(doc, edge.head, edge.up);
        if (down && row.row + 1 >= self.total_rows()) || (!down && row.row == 0) {
            return;
        }
        let next = self.row_at(doc, if down { row.row + 1 } else { row.row - 1 });
        let place = |at: usize, goal: Option<f32>| {
            let r = self.row_of(doc, at, edge.up);
            let x = goal.unwrap_or_else(|| self.x_of(doc, &r, at));
            (self.at_x(doc, &next, x), x)
        };
        let ((head, up), x) = place(edge.head, edge.goal);
        let anchor = if edge.is_caret() { head } else { place(edge.anchor, None).0.0 };
        all.push(Sel { anchor, head, goal: Some(x), up });
        self.main = all.len() - 1;
        self.sels = all;
        self.tidy();
    }

    /// A box from one corner to the other: a selection on each of its rows.
    pub fn select_box(&mut self, doc: &Doc, from: (u64, f32), to: (u64, f32)) {
        let (a, b) = (from.0.min(to.0), from.0.max(to.0));
        let mut sels = Vec::new();
        for r in a..=b.min(a + 20_000) {
            let row = self.row_at(doc, r);
            let (s, _) = self.at_x(doc, &row, from.1);
            let (e, up) = self.at_x(doc, &row, to.1);
            sels.push(Sel { up, ..Sel::new(s, e) });
        }
        let main = if to.0 >= from.0 { sels.len() - 1 } else { 0 };
        // Rows too short for the box say nothing where others have text.
        if sels.iter().any(|s| !s.is_caret()) {
            let keep = sels[main];
            sels.retain(|s| !s.is_caret());
            let main = sels.iter().position(|s| *s == keep).unwrap_or(if main == 0 { 0 } else { sels.len() - 1 });
            self.select(doc, sels, main);
        } else {
            self.select(doc, sels, main);
        }
    }

    /// Moves every other place of the text too, as an edit in another view did.
    pub fn take_shift(&mut self) -> Shift {
        std::mem::replace(&mut self.shift, Shift::Lines(vec![]))
    }
}

fn widest(doc: &Doc, m: &Metrics, lines: Range<usize>) -> f32 {
    let (mut most, mut line, mut bytes) = (0.0f32, 0, 0);
    doc.text.each_line(lines.start, |i, l| {
        // Only a line with more letters than the longest one can be wider.
        if l.len() > bytes || (l.len() as f32 * m.tab / m.cell > most / m.cell && l.contains('\t') && l.len() < LONG) {
            let x = m.x(l, 0..l.len(), l.len());
            if x > most {
                (most, line) = (x, i);
            }
            bytes = bytes.max(l.len());
        }
        i + 1 < lines.end
    });
    let _ = line;
    most
}

/// The start of the letter a place is in, when a letter is several signs.
pub fn snap(doc: &Doc, at: usize) -> usize {
    if doc.text.byte_at(at).is_none_or(|b| b < 0x80) && doc.text.byte_at(at.wrapping_sub(1)).is_none_or(|b| b < 0x80) {
        return at;
    }
    let line = doc.text.line(doc.text.line_of(at));
    let from = doc.text.clamp(at.saturating_sub(120)).max(line.start);
    let to = doc.text.clamp(at + 120).min(line.end).max(at);
    let near = doc.text.slice(from..to);
    let mut c = GraphemeCursor::new(at - from, near.len(), true);
    match c.is_boundary(&near, 0) {
        Ok(false) => c.prev_boundary(&near, 0).ok().flatten().map_or(at, |p| p + from),
        _ => at,
    }
}

pub fn next(doc: &Doc, at: usize) -> usize {
    let line = doc.text.line_of(at);
    let end = doc.text.line(line).end;
    if at >= end {
        return doc.text.line_start(line + 1);
    }
    let near = doc.text.slice(at..doc.text.clamp(at + 200).min(end).max(at));
    near.graphemes(true).next().map_or(end, |g| at + g.len())
}

pub fn prev(doc: &Doc, at: usize) -> usize {
    let line = doc.text.line_of(at);
    let start = doc.text.line_start(line);
    if at <= start {
        return if line == 0 { 0 } else { doc.text.line(line - 1).end };
    }
    let near = doc.text.slice(doc.text.clamp(at.saturating_sub(200)).max(start)..at);
    near.graphemes(true).next_back().map_or(start, |g| at - g.len())
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Class {
    Space,
    Word,
    Sign,
    Kana,
    Break,
}

fn class(c: char) -> Class {
    match c {
        '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => Class::Break,
        c if c.is_whitespace() => Class::Space,
        '\u{3040}'..='\u{30FF}' => Class::Kana,
        c if c.is_alphanumeric() || c == '_' || matches!(c as u32, 0x300..0x370 | 0x200C..0x200E) => Class::Word,
        _ => Class::Sign,
    }
}

pub fn word_right(doc: &Doc, at: usize) -> usize {
    let n = doc.text.len();
    let mut i = at;
    // Over what is between words, and then to the end of the word.
    let mut found = None;
    while i < n {
        let c = doc.text.char_at(i).unwrap();
        let k = class(c);
        match found {
            None if k == Class::Break && i > at => return i,
            None if matches!(k, Class::Word | Class::Kana) => found = Some(k),
            Some(f) if f != k => return i,
            _ => {}
        }
        i += c.len_utf8();
        if c == '\r' && doc.text.byte_at(i) == Some(b'\n') {
            i += 1;
        }
    }
    n
}

pub fn word_left(doc: &Doc, at: usize) -> usize {
    let mut i = at;
    let mut found = None;
    while i > 0 {
        let c = doc.text.char_before(i).unwrap();
        let k = class(c);
        match found {
            None if k == Class::Break && i < at => return i,
            None if matches!(k, Class::Word | Class::Kana) => found = Some(k),
            Some(f) if f != k => return i,
            _ => {}
        }
        i -= c.len_utf8();
        if c == '\n' && i > 0 && doc.text.byte_at(i - 1) == Some(b'\r') {
            i -= 1;
        }
    }
    0
}

/// What a double click takes: a word, or signs or spaces of one kind.
pub fn word_at(doc: &Doc, at: usize) -> Range<usize> {
    let line = doc.text.line(doc.text.line_of(at));
    if line.is_empty() {
        return at..at;
    }
    let from = doc.text.clamp(at.saturating_sub(2000)).max(line.start);
    let to = doc.text.clamp(at + 2000).min(line.end);
    let near = doc.text.slice(from..to);
    let k = at.min(to) - from;
    let (left, right) = near.split_at(k);
    let of = match (left.chars().next_back().map(class), right.chars().next().map(class)) {
        (Some(l), Some(r)) if r != Class::Word && l == Class::Word => l,
        (_, Some(r)) => r,
        (Some(l), None) => l,
        _ => return at..at,
    };
    let s = k - left.chars().rev().take_while(|c| class(*c) == of).map(|c| c.len_utf8()).sum::<usize>();
    let e = k + right.chars().take_while(|c| class(*c) == of).map(|c| c.len_utf8()).sum::<usize>();
    if of == Class::Sign {
        // A bracket or a comma is taken alone.
        let one = if right.is_empty() { prev(doc, at)..at } else { at..next(doc, at) };
        return one;
    }
    from + s..from + e
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::lang;
    use crate::measure::Fixed;
    use crate::rope::Rope;

    pub fn view(text: &str, wrap: Option<f32>) -> (Doc, View) {
        let d = Doc::new(Rope::new(text), lang::by_name("Rust").unwrap());
        let layout = Layout { metrics: Arc::new(Metrics::new(Arc::new(Fixed(10.0)), 4)), wrap, hang: 0.0 };
        let v = View::new(&d, layout);
        (d, v)
    }

    fn at(d: &Doc, v: &mut View, from: usize, m: Motion) -> usize {
        v.sels = vec![Sel::caret(from)];
        v.move_all(d, m, false);
        v.sels[0].head
    }

    #[test]
    fn arrows() {
        let (d, mut v) = view("fn go() {\r\n    abc, d\r\n}\r\n", None);
        assert_eq!(at(&d, &mut v, 9, Motion::Right), 11);
        assert_eq!(at(&d, &mut v, 11, Motion::Left), 9);
        assert_eq!(at(&d, &mut v, 0, Motion::WordRight), 2);
        assert_eq!(at(&d, &mut v, 2, Motion::WordRight), 5);
        assert_eq!(at(&d, &mut v, 18, Motion::WordLeft), 15);
        assert_eq!(at(&d, &mut v, 15, Motion::WordLeft), 11);
        assert_eq!(at(&d, &mut v, 9, Motion::WordRight), 18);
        assert_eq!(at(&d, &mut v, 11, Motion::WordLeft), 3);
        assert_eq!(at(&d, &mut v, 20, Motion::RowStart), 15);
        assert_eq!(at(&d, &mut v, 15, Motion::RowStart), 11);
        assert_eq!(at(&d, &mut v, 11, Motion::RowStart), 15);
        assert_eq!(at(&d, &mut v, 12, Motion::RowEnd), 21);
        // The goal is kept over a short line.
        v.sels = vec![Sel::caret(8)];
        for m in [Motion::Down, Motion::Down, Motion::Up] {
            v.move_all(&d, m, false);
        }
        assert_eq!(v.sels[0].head, 19);
    }

    #[test]
    fn rows_of_broken_lines() {
        let (d, mut v) = view("one two three four\nx", Some(100.0));
        assert_eq!(v.total_rows(), 3);
        let r = v.row_of(&d, 8, false);
        assert_eq!((r.row, r.start, r.end), (1, 8, 18));
        let r = v.row_of(&d, 8, true);
        assert_eq!((r.row, r.start, r.end), (0, 0, 8));
        v.sels = vec![Sel::caret(2)];
        v.move_all(&d, Motion::RowEnd, false);
        assert_eq!((v.sels[0].head, v.sels[0].up), (8, true));
        assert_eq!(at(&d, &mut v, 2, Motion::Down), 10);
        assert_eq!(at(&d, &mut v, 19, Motion::Up), 8);
    }

    #[test]
    fn folds_hide_and_open() {
        let (d, mut v) = view("a {\n  b {\n    c\n  }\n}\nend", None);
        let inner = fold::at(&d, 1).unwrap();
        v.fold(&d, inner);
        v.fold(&d, fold::at(&d, 0).unwrap());
        assert_eq!(v.total_rows(), 3);
        assert_eq!(at(&d, &mut v, 3, Motion::Right), 20);
        assert_eq!(at(&d, &mut v, 20, Motion::Left), 3);
        assert_eq!(at(&d, &mut v, 0, Motion::Down), 20);
        v.unfold(0);
        assert_eq!(v.total_rows(), 5);
        v.reveal(&d, 14);
        assert_eq!(v.total_rows(), 6);
        assert!(v.folds.is_empty());
    }

    #[test]
    fn selections_that_meet_become_one() {
        let (d, mut v) = view("abc def", None);
        v.select(&d, vec![Sel::new(4, 6), Sel::new(0, 2), Sel::new(5, 7), Sel::caret(2)], 2);
        assert_eq!(v.sels.iter().map(|s| s.range()).collect::<Vec<_>>(), [0..2, 4..7]);
        assert_eq!(v.main, 1);
    }

    #[test]
    fn letters_of_several_signs_are_one_step() {
        let (d, mut v) = view("a👩‍👧e\u{301}z", None);
        assert_eq!(at(&d, &mut v, 1, Motion::Right), 12);
        assert_eq!(at(&d, &mut v, 12, Motion::Right), 15);
        assert_eq!(at(&d, &mut v, 12, Motion::Left), 1);
        assert_eq!(snap(&d, 5), 1);
        assert_eq!(word_at(&d, 15), 12..16);
    }

    #[test]
    fn rows_stay_right_after_any_edit() {
        use crate::doc::{Applied, Group};
        let mut x = 5u64;
        let mut rand = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n.max(1) as u64) as usize
        };
        let bits = ["a {\n", "}\n", "  word word word\n", "\r\n", "\n", "x", " ", "\r", "    deep\n"];
        for _ in 0..80 {
            let start: String = (0..rand(60)).map(|_| bits[rand(bits.len())]).collect();
            let (mut d, mut v) = view(&start, Some(70.0));
            for _ in 0..30 {
                let line = rand(d.text.lines());
                if rand(3) == 0
                    && let Some(f) = fold::at(&d, line)
                {
                    v.fold(&d, f);
                }
                let a = d.text.clamp(rand(d.text.len() + 1));
                let b = d.text.clamp((a + rand(12)).min(d.text.len())).max(a);
                let c = vec![Change::new(a..b, bits[rand(bits.len())])];
                let Applied::Lines(s) = d.edit(c.clone(), &[], &[], Group::Other, 0.0) else { panic!() };
                v.changed(&d, &c, Some(&s));
                assert_eq!(v.rows.len(), d.text.lines());
                let mut fresh = View::new(&d, v.layout.clone());
                fresh.folds = v.folds.clone();
                fresh.hide();
                for i in 0..d.text.lines() {
                    assert_eq!(v.rows.get(i), fresh.rows.get(i), "line {i} of {:?}, folds {:?}", d.text.text(), v.folds);
                }
                assert!(!v.is_hidden(0));
            }
        }
    }

    /// Whatever is typed into a very long line, its rows are those of a line
    /// that is broken for the first time.
    #[test]
    fn long_lines_are_broken_again_near_the_edit() {
        let mut seed = 7u32;
        let mut r = move |n: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as usize % n.max(1)
        };
        for lead in ["", "    ", "\t"] {
            let line = format!("{lead}{}", (0..3000).map(|i| format!("word{} ,\"id\":{i}{}", i % 13, if i % 7 == 0 { "\t日本 " } else { "" })).collect::<String>());
            let (mut d, mut v) = view(&format!("first\n{line}\nlast"), Some(300.0));
            for step in 0..300 {
                let n = d.text.len();
                let at = d.text.clamp(r(n));
                let to = d.text.clamp((at + [0, 0, 1, 5, 200][r(5)]).min(n)).max(at);
                let text = ["", "x", " ", "words and words ", "\n", "\n    ", "ab-cd,e", "a\nb\nc"][r(8)];
                let changes = if step % 5 == 0 && to + 50 < n {
                    let b = d.text.clamp(to + 40);
                    vec![Change::new(at..to, text), Change::new(b..b, "zz ")]
                } else {
                    vec![Change::new(at..to, text)]
                };
                let applied = d.edit(changes.clone(), &[Sel::caret(at)], &[Sel::caret(at)], crate::doc::Group::Other, 0.0);
                let crate::doc::Applied::Lines(s) = applied else { panic!() };
                v.changed(&d, &changes, Some(&s));
                let fresh = View::new(&d, v.layout.clone());
                assert_eq!(v.total_rows(), fresh.total_rows(), "step {step}");
                for l in 0..d.text.lines() {
                    let t = d.line_text(l);
                    assert_eq!(v.breaks(&d, l, &t).at, fresh.breaks(&d, l, &t).at, "step {step}, line {l}");
                }
            }
        }
    }
}
