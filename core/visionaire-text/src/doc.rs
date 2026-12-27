//! An open text: what is in it, how it is coloured, what can be undone.

use std::borrow::Cow;
use std::ops::{Deref, Range};
use std::sync::{Arc, Mutex};

use crate::lang::{self, Lang, LangId};
use crate::lex;
use crate::linevec::LineVec;
use crate::measure::LONG;
use crate::rope::Rope;

/// Replaces a range by a text. Of several, all ranges are places in the text
/// before any of them, in order and apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub at: Range<usize>,
    pub text: Box<str>,
}

impl Change {
    pub fn new(at: Range<usize>, text: impl Into<Box<str>>) -> Change {
        Change { at, text: text.into() }
    }
}

/// Lines from `line` on: `old` of them became `new`. A list of them is used
/// one by one; the last lines come first, so earlier numbers stay right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Splice {
    pub line: usize,
    pub old: usize,
    pub new: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Eol {
    #[default]
    Lf,
    Crlf,
    Cr,
    Nel,
    Ls,
    Ps,
}

impl Eol {
    pub const ALL: [Eol; 6] = [Eol::Lf, Eol::Crlf, Eol::Cr, Eol::Nel, Eol::Ls, Eol::Ps];
    pub fn text(self) -> &'static str {
        ["\n", "\r\n", "\r", "\u{85}", "\u{2028}", "\u{2029}"][self as usize]
    }
    pub fn name(self) -> &'static str {
        ["LF", "CRLF", "CR", "NEL", "LS", "PS"][self as usize]
    }
    pub fn of(s: &str) -> Option<Eol> {
        Eol::ALL.into_iter().find(|e| e.text() == s)
    }
    pub fn named(s: &str) -> Option<Eol> {
        Eol::ALL.into_iter().find(|e| e.name().eq_ignore_ascii_case(s))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
    /// Where the caret wants to be when it goes up and down.
    pub goal: Option<f32>,
    /// At a place where a row is broken: the end of the row above.
    pub up: bool,
}

impl Sel {
    pub fn new(anchor: usize, head: usize) -> Sel {
        Sel { anchor, head, goal: None, up: false }
    }
    pub fn caret(at: usize) -> Sel {
        Sel::new(at, at)
    }
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }
    /// The same direction over another range.
    pub fn over(&self, r: Range<usize>) -> Sel {
        if self.head < self.anchor { Sel::new(r.end, r.start) } else { Sel::new(r.start, r.end) }
    }
}

/// What an edit was, to know which ones are undone together.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Type,
    Delete,
    /// Text that is still being composed with an input method.
    Compose,
    Other,
}

#[derive(Clone, Debug)]
struct Step {
    /// Batches in the order they were made: what to do, what undoes it.
    batches: Vec<(Vec<Change>, Vec<Change>)>,
    before: Vec<Sel>,
    after: Vec<Sel>,
    group: Group,
    time: f64,
}

/// What a step back or forth gives: the selection, and the edits it was made of.
pub type Stepped = (Vec<Sel>, Vec<(Vec<Change>, Applied)>);
/// A long line that was read: of which revision, where, and what.
type Kept = (u64, Range<usize>, Arc<String>);

pub struct Doc {
    pub text: Rope,
    pub lang: Arc<Lang>,
    pub eol: Eol,
    /// One more with every edit.
    pub revision: u64,
    states: LineVec,
    /// Lines whose states are still to be read: from, and at least up to.
    dirty: Option<(usize, usize)>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// How many steps there were when the file was saved.
    saved: Option<usize>,
    closed: bool,
    /// Very long lines that were asked for: revision, place, text.
    long: Mutex<Vec<Kept>>,
}

/// The text of a line, without a copy where there needs to be none.
pub enum Line<'a> {
    Part(Cow<'a, str>),
    Kept(Arc<String>),
}

impl Deref for Line<'_> {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Line::Part(s) => s,
            Line::Kept(s) => s,
        }
    }
}

impl Line<'_> {
    pub fn into_owned(self) -> String {
        self.to_string()
    }
}

/// Letters read at once while the user waits, and in one turn of the rest.
const NOW: usize = 256 * 1024;

pub enum Applied {
    Lines(Vec<Splice>),
    /// So many places that everything is counted again.
    All,
}

impl Doc {
    pub fn new(text: Rope, lang: LangId) -> Doc {
        let lines = text.lines();
        let mut d = Doc {
            text,
            lang: lang::get(lang),
            eol: Eol::Lf,
            revision: 0,
            states: LineVec::filled(lines, 0),
            dirty: Some((0, lines)),
            undo: vec![],
            redo: vec![],
            saved: Some(0),
            closed: true,
            long: Mutex::default(),
        };
        d.states.set(0, lex::FIRST);
        d.lex(NOW);
        d
    }

    pub fn set_lang(&mut self, id: LangId) {
        self.lang = lang::get(id);
        self.relex();
    }

    pub fn relex(&mut self) {
        let n = self.text.lines();
        self.states = LineVec::filled(n, 0);
        self.states.set(0, lex::FIRST);
        self.dirty = Some((0, n));
        self.lex(NOW);
    }

    pub fn state(&self, line: usize) -> u32 {
        self.states.get(line)
    }

    /// The first line whose colours aren't sure yet.
    pub fn lexed_to(&self) -> usize {
        self.dirty.map_or(usize::MAX, |d| d.0)
    }

    /// Reads up to `budget` bytes more; true while there is something left.
    /// Gives the lines whose state changed.
    pub fn lex(&mut self, budget: usize) -> Option<Range<usize>> {
        let (from, until) = self.dirty?;
        let mut state = self.states.get(from);
        let mut fresh: Vec<u32> = Vec::new();
        let (mut used, mut done) = (0, true);
        let lang = &self.lang;
        let states = &self.states;
        let total = self.text.lines();
        self.text.each_line(from, |i, line| {
            if used > budget {
                done = false;
                return false;
            }
            used += line.len() + 8;
            if i + 1 >= total {
                return false;
            }
            state = lex::advance(lang, line, state);
            if i + 1 >= until && states.get(i + 1) == state {
                return false;
            }
            fresh.push(state);
            true
        });
        let n = fresh.len();
        let mut it = fresh.into_iter();
        self.states.update(from + 1..from + 1 + n, |_, _| it.next().unwrap());
        self.dirty = if done { None } else { Some((from + n, until.max(from + n))) };
        Some(from..from + n + 1)
    }

    pub fn is_lexing(&self) -> bool {
        self.dirty.is_some()
    }

    fn mark_dirty(&mut self, from: usize, until: usize) {
        self.dirty = Some(match self.dirty {
            Some((a, b)) => (a.min(from), b.max(until)),
            None => (from, until),
        });
    }

    /// Makes the changes and gives what undoes them.
    fn apply(&mut self, changes: &[Change]) -> (Vec<Change>, Applied) {
        self.revision += 1;
        if changes.len() > 1000 {
            return self.apply_many(changes);
        }
        let mut back = Vec::with_capacity(changes.len());
        let mut splices = Vec::with_capacity(changes.len());
        for c in changes.iter().rev() {
            let r = c.at.clone();
            let old_text = self.text.slice(r.clone()).into_owned();
            let before = self.text.lines();
            let mut first = self.text.line_of(r.start);
            // Next to a CR a LF makes one line end of two.
            if r.start > 0 && self.text.byte_at(r.start - 1) == Some(b'\r') && first > 0 {
                first -= 1;
            }
            let last = self.text.line_of(r.end);
            self.text.replace(r.clone(), &c.text);
            let old = last + 1 - first;
            let new = (old + self.text.lines()).saturating_sub(before).max(1);
            let state = self.states.get(first);
            self.states.splice(first..first + old, std::iter::once(state).chain(std::iter::repeat_n(0, new - 1)));
            if let Some((a, b)) = &mut self.dirty {
                for x in [a, b] {
                    if *x >= first + old {
                        *x = *x + new - old;
                    } else if *x > first {
                        *x = first;
                    }
                }
            }
            splices.push(Splice { line: first, old, new });
            back.push((r.start, c.text.len(), old_text));
        }
        // Undone in the text as it is after all of them.
        back.reverse();
        let mut moved = 0isize;
        let back = back
            .into_iter()
            .map(|(start, new_len, old)| {
                let s = (start as isize + moved) as usize;
                moved += new_len as isize - old.len() as isize;
                Change::new(s..s + new_len, old)
            })
            .collect();
        // From the last to the first again, now in lines of the new text.
        let mut shift = 0isize;
        for s in splices.iter().rev() {
            let line = (s.line as isize + shift).max(0) as usize;
            self.mark_dirty(line, line + s.new);
            shift += s.new as isize - s.old as isize;
        }
        self.lex(NOW);
        (back, Applied::Lines(splices))
    }

    fn apply_many(&mut self, changes: &[Change]) -> (Vec<Change>, Applied) {
        let old = self.text.text();
        let grown: usize = changes.iter().map(|c| c.text.len()).sum();
        let mut new = String::with_capacity(old.len() + grown);
        let mut back = Vec::with_capacity(changes.len());
        let mut at = 0;
        for c in changes {
            new.push_str(&old[at..c.at.start]);
            back.push(Change::new(new.len()..new.len() + c.text.len(), &old[c.at.clone()]));
            new.push_str(&c.text);
            at = c.at.end;
        }
        new.push_str(&old[at..]);
        self.text = Rope::new(&new);
        self.relex();
        (back, Applied::All)
    }

    /// An edit the user made. `before` and `after` are what was and will be
    /// selected.
    pub fn edit(&mut self, changes: Vec<Change>, before: &[Sel], after: &[Sel], group: Group, time: f64) -> Applied {
        let (back, applied) = self.apply(&changes);
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None;
        }
        let same = !self.closed
            && self.saved != Some(self.undo.len())
            && self.undo.last().is_some_and(|s| {
                s.group == group
                    && group != Group::Other
                    && (group == Group::Compose || (time - s.time < 1.5 && s.after.len() == before.len() && s.after.iter().zip(before).all(|(a, b)| a.range() == b.range())))
            });
        if same {
            let s = self.undo.last_mut().unwrap();
            if !join(&mut s.batches, &changes, &back) {
                s.batches.push((changes, back));
            }
            s.after = after.to_vec();
            s.time = time;
        } else {
            self.undo.push(Step { batches: vec![(changes, back)], before: before.to_vec(), after: after.to_vec(), group, time });
        }
        self.closed = false;
        applied
    }

    /// What is typed next is undone apart from what was typed before.
    pub fn close_group(&mut self) {
        self.closed = true;
    }

    /// Takes the last step back out of the history, as if it never was: for
    /// text an input method gave up.
    pub fn undo(&mut self) -> Option<Stepped> {
        let s = self.undo.pop()?;
        let mut done = vec![];
        for (_, back) in s.batches.iter().rev() {
            let applied = self.apply(back).1;
            done.push((back.clone(), applied));
        }
        let sels = s.before.clone();
        self.redo.push(s);
        self.closed = true;
        Some((sels, done))
    }

    pub fn redo(&mut self) -> Option<Stepped> {
        let s = self.redo.pop()?;
        let mut done = vec![];
        for (go, _) in &s.batches {
            let applied = self.apply(go).1;
            done.push((go.clone(), applied));
        }
        let sels = s.after.clone();
        self.undo.push(s);
        self.closed = true;
        Some((sels, done))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn is_changed(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    /// The text is now what is on the disk.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
        self.closed = true;
    }

    /// The text isn't what is on the disk, whatever is undone.
    pub fn mark_changed(&mut self) {
        self.saved = None;
    }

    pub fn line_text(&self, n: usize) -> Line<'_> {
        self.line_at(self.text.line(n))
    }

    /// The same for the place a line is known to have.
    pub fn line_at(&self, r: Range<usize>) -> Line<'_> {
        if r.len() < LONG {
            return Line::Part(self.text.slice(r));
        }
        let mut long = self.long.lock().unwrap();
        if let Some(l) = long.iter().find(|l| l.0 == self.revision && l.1 == r) {
            return Line::Kept(l.2.clone());
        }
        let text = Arc::new(self.text.slice(r.clone()).into_owned());
        let now = self.revision;
        long.retain(|l| l.0 == now);
        if long.len() >= 6 {
            long.remove(0);
        }
        long.push((now, r, text.clone()));
        Line::Kept(text)
    }

    pub fn parts(&self, line: usize) -> lex::Parts {
        lex::parts(&self.lang, &self.line_text(line), self.state(line))
    }
}

/// Letters typed one after another at one place become one change.
fn join(batches: &mut [(Vec<Change>, Vec<Change>)], go: &[Change], back: &[Change]) -> bool {
    let Some((last_go, last_back)) = batches.last_mut() else { return false };
    if last_go.len() != 1 || go.len() != 1 || !go[0].at.is_empty() || last_go[0].text.is_empty() {
        return false;
    }
    let end = last_go[0].at.start + last_go[0].text.len();
    if go[0].at.start != end {
        return false;
    }
    last_go[0].text = format!("{}{}", last_go[0].text, go[0].text).into();
    last_back[0].at.end = back[0].at.end;
    true
}

/// Where a place is after the changes. `after`: text put in right there
/// comes before it.
pub fn map(changes: &[Change], at: usize, after: bool) -> usize {
    // Everything before the first change that ends past `at` moved whole.
    let mut shift = 0isize;
    for c in changes {
        if c.at.end < at || (c.at.end == at && (after || !c.at.is_empty())) {
            shift += c.text.len() as isize - c.at.len() as isize;
            if c.at.end == at && !after && !c.at.is_empty() {
                // It stood at the end of what was replaced, and stays there.
                break;
            }
        } else if c.at.start < at {
            // Inside of what was replaced.
            let inside = if after { c.text.len() } else { (at - c.at.start).min(c.text.len()) };
            return (c.at.start as isize + shift) as usize + inside;
        } else {
            break;
        }
    }
    (at as isize + shift) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(s: &str) -> Doc {
        Doc::new(Rope::new(s), lang::by_name("Rust").unwrap())
    }

    fn check(d: &Doc) {
        let fresh = Doc::new(Rope::new(&d.text.text()), d.lang.id);
        assert_eq!(d.states.len(), d.text.lines());
        for i in 0..d.text.lines() {
            assert_eq!(d.state(i), fresh.state(i), "line {i} of {:?}", d.text.text());
        }
    }

    #[test]
    fn states_follow_any_edit() {
        let mut x = 7u64;
        let mut rand = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n.max(1) as u64) as usize
        };
        let bits = ["/*", "*/", "\n", "\r", "\r\n", "\"", "a ", "// ", "let x = 1;\n", "r#\"", "\"#"];
        for _ in 0..60 {
            let start: String = (0..rand(80)).map(|_| bits[rand(bits.len())]).collect();
            let mut d = doc(&start);
            let mut texts = vec![d.text.text()];
            for _ in 0..25 {
                let mut places: Vec<usize> = (0..2 * (1 + rand(3))).map(|_| rand(d.text.len() + 1)).collect();
                places.sort();
                places.dedup();
                let changes: Vec<Change> = places
                    .chunks(2)
                    .filter(|c| c.len() == 2)
                    .map(|c| Change::new(c[0]..c[1].min(c[0] + 6), bits[rand(bits.len())]))
                    .collect();
                if changes.is_empty() {
                    continue;
                }
                d.edit(changes, &[], &[], Group::Other, 0.0);
                check(&d);
                texts.push(d.text.text());
            }
            for t in texts.iter().rev().skip(1) {
                d.undo().unwrap();
                assert_eq!(d.text.text(), *t);
                check(&d);
            }
            assert!(!d.is_changed());
            for t in texts.iter().skip(1) {
                d.redo().unwrap();
                assert_eq!(d.text.text(), *t);
            }
        }
    }

    #[test]
    fn letters_typed_are_undone_together() {
        let mut d = doc("");
        for (i, c) in ["a", "b", "c"].iter().enumerate() {
            d.edit(vec![Change::new(i..i, *c)], &[Sel::caret(i)], &[Sel::caret(i + 1)], Group::Type, i as f64 * 0.1);
        }
        d.edit(vec![Change::new(3..3, "d")], &[Sel::caret(3)], &[Sel::caret(4)], Group::Type, 9.0);
        d.undo();
        assert_eq!(d.text.text(), "abc");
        assert_eq!(d.undo().unwrap().0, [Sel::caret(0)]);
        assert_eq!(d.text.text(), "");
        d.redo();
        assert_eq!(d.text.text(), "abc");
        assert!(d.undo().is_some() && d.undo().is_none());
    }

    #[test]
    fn very_many_changes_at_once() {
        let mut d = doc(&"a b\n".repeat(3000));
        let changes = (0..3000).map(|i| Change::new(i * 4..i * 4 + 1, "xyz")).collect();
        d.edit(changes, &[], &[], Group::Other, 0.0);
        assert_eq!(d.text.text(), "xyz b\n".repeat(3000));
        d.undo();
        assert_eq!(d.text.text(), "a b\n".repeat(3000));
    }

    #[test]
    fn places_move_with_the_text() {
        let c = [Change::new(2..4, "xyz"), Change::new(6..6, "!")];
        let to = |at| (map(&c, at, false), map(&c, at, true));
        assert_eq!([to(0), to(2), to(3), to(4), to(5), to(6), to(7)], [(0, 0), (2, 2), (3, 5), (5, 5), (6, 6), (7, 8), (9, 9)]);
    }
}
