//! What the editing commands do. Each looks at the text and what is
//! selected, and gives the changes and what is selected after them.

use std::ops::Range;

use crate::doc::{Change, Doc, Sel, map};
use crate::fold::{blank, indent};
use crate::lang::{Engine, FoldBy, Lang};
use crate::lex::Kind;
use crate::pair;
use crate::view;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub tab: usize,
    pub spaces: bool,
}

impl Style {
    pub fn unit(&self) -> String {
        if self.spaces { " ".repeat(self.tab) } else { "\t".into() }
    }
    fn lead(&self, width: usize) -> String {
        if self.spaces { " ".repeat(width) } else { "\t".repeat(width / self.tab) + &" ".repeat(width % self.tab) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Edit {
    pub changes: Vec<Change>,
    pub sels: Vec<Sel>,
    pub main: usize,
    /// Closing brackets that came by themselves: typing one steps over it.
    pub closers: Vec<usize>,
}

pub struct On<'a> {
    pub doc: &'a Doc,
    pub sels: &'a [Sel],
    pub main: usize,
    pub style: Style,
}

/// How something typed is helped along.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Help {
    pub pairs: bool,
    pub indent: bool,
    pub quotes: Option<[String; 4]>,
    pub dashes: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Erase {
    Back,
    Forward,
    WordBack,
    WordForward,
    ToLineStart,
    ToLineEnd,
}

fn lead(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

fn opener(l: &Lang, line: &str) -> bool {
    let t = line.trim();
    let word = |o: &str| o.starts_with(|c: char| c.is_alphabetic());
    let first = t.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
    let last = t.rsplit(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
    if l.file.open.is_empty() && l.engine == Engine::None {
        return t.ends_with(['{', '[', '(']);
    }
    let ends = last == "end" || l.file.close.iter().any(|c| word(c) && last == c);
    l.file.open.iter().any(|o| if word(o) { last == o || (first == o && l.fold == FoldBy::Indent && !ends) } else { t.ends_with(o.as_str()) })
}

impl<'a> On<'a> {
    /// Replaces something at each selection. The new selection is given in
    /// the letters of the new text.
    fn each(&self, mut f: impl FnMut(usize, &Sel) -> (Range<usize>, String, (usize, usize))) -> Edit {
        let (mut changes, mut sels) = (Vec::with_capacity(self.sels.len()), Vec::with_capacity(self.sels.len()));
        let (mut moved, mut end) = (0isize, 0);
        for (i, s) in self.sels.iter().enumerate() {
            let (r, text, (a, h)) = f(i, s);
            let r = r.start.max(end)..r.end.max(r.start).max(end);
            end = r.end;
            let at = (r.start as isize + moved) as usize;
            sels.push(Sel::new(at + a, at + h));
            moved += text.len() as isize - r.len() as isize;
            if !(r.is_empty() && text.is_empty()) {
                changes.push(Change::new(r, text));
            }
        }
        Edit { changes, sels, main: self.main, closers: vec![] }
    }

    /// Changes elsewhere; what is selected stays the same words.
    fn keep(&self, changes: Vec<Change>) -> Edit {
        let sels = self
            .sels
            .iter()
            .map(|s| {
                if s.is_caret() {
                    return Sel::caret(map(&changes, s.head, true));
                }
                let r = s.range();
                s.over(map(&changes, r.start, false)..map(&changes, r.end, true))
            })
            .collect();
        Edit { changes, sels, main: self.main, closers: vec![] }
    }

    /// The lines the selections touch, apart and in order.
    pub fn lines(&self) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = vec![];
        for s in self.sels {
            let r = s.range();
            let a = self.doc.text.line_of(r.start);
            let mut b = self.doc.text.line_of(r.end);
            if b > a && r.end == self.doc.text.line_start(b) {
                b -= 1;
            }
            match out.last_mut() {
                Some(l) if l.end >= a => l.end = l.end.max(b + 1),
                _ => out.push(a..b + 1),
            }
        }
        out
    }

    /// The same, or all lines when nothing is selected.
    fn lines_or_all(&self) -> Vec<Range<usize>> {
        if self.sels.iter().all(|s| s.is_caret()) { vec![0..self.doc.text.lines()] } else { self.lines() }
    }

    // ----- typing ----------------------------------------------------------------

    /// Puts text in place of what is selected. As many lines as there are
    /// carets go one to each.
    pub fn insert(&self, text: &str) -> Edit {
        let parts: Vec<&str> = if self.sels.len() > 1 {
            let t = text.strip_suffix('\n').unwrap_or(text);
            t.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect()
        } else {
            vec![]
        };
        self.each(|i, s| {
            let t = if parts.len() == self.sels.len() { parts[i] } else { text };
            (s.range(), t.into(), (t.len(), t.len()))
        })
    }

    pub fn typed(&self, text: &str, help: &Help, closers: &[usize]) -> Edit {
        let mut it = text.chars();
        let (Some(c), None) = (it.next(), it.next()) else { return self.insert(text) };
        let close = match c {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            '"' | '\'' | '`' => c,
            _ => '\0',
        };
        if help.pairs && close != '\0' && self.sels.iter().all(|s| !s.is_caret()) {
            return self.surround(&c.to_string(), &close.to_string());
        }
        if help.pairs && self.sels.iter().all(|s| s.is_caret() && closers.contains(&s.head) && self.doc.text.char_at(s.head) == Some(c)) {
            return self.each(|_, s| (s.head..s.head, String::new(), (c.len_utf8(), c.len_utf8())));
        }
        let mut new = vec![];
        let mut e = self.each(|i, s| {
            let r = s.range();
            if let Some((back, t)) = self.nicer(c, &r, help) {
                return (r.start - back..r.end, t.clone(), (t.len(), t.len()));
            }
            if help.pairs && close != '\0' && s.is_caret() && self.may_pair(c, r.start) {
                new.push(i);
                return (r, format!("{c}{close}"), (1, 1));
            }
            if help.indent && matches!(c, '}' | ')' | ']') && s.is_caret() {
                let line = self.doc.text.line_of(r.start);
                let start = self.doc.text.line_start(line);
                if blank(&self.doc.text.slice(start..r.start))
                    && let Some(open) = pair::open_before(self.doc, start, c as u8)
                {
                    let from = self.doc.text.line_of(open);
                    let t = if from == line { String::new() } else { lead(&self.doc.line_text(from)).to_string() } + &c.to_string();
                    return (start..r.end, t.clone(), (t.len(), t.len()));
                }
            }
            (r, text.into(), (text.len(), text.len()))
        });
        e.closers = new.iter().map(|&i| e.sels[i].head).collect();
        e
    }

    /// Whether a bracket or a quote gets its other half.
    fn may_pair(&self, c: char, at: usize) -> bool {
        let next = self.doc.text.char_at(at);
        if next.is_some_and(|n| !n.is_whitespace() && !")]},;:>".contains(n)) {
            return false;
        }
        if !matches!(c, '"' | '\'' | '`') {
            return true;
        }
        let before = self.doc.text.char_before(at);
        if before.is_some_and(|b| b.is_alphanumeric() || b == c || b == '\\' || b == '_') {
            return false;
        }
        // `'a` in Rust, an apostrophe in a comment or in plain text.
        if c == '\'' && (self.doc.lang.flags.lifetimes || !self.doc.lang.file.str.iter().any(|q| q.b == "'")) {
            return false;
        }
        at == 0 || !matches!(pair::kind_at(self.doc, at - 1), Kind::Comment | Kind::String) || next.is_none()
    }

    /// Typographic quotes, dashes and dots: how many letters before the
    /// caret go too, and what comes instead.
    fn nicer(&self, c: char, r: &Range<usize>, help: &Help) -> Option<(usize, String)> {
        let before = self.doc.text.char_before(r.start);
        if let Some(q) = &help.quotes
            && (c == '"' || c == '\'')
        {
            let opens = before.is_none_or(|b| b.is_whitespace() || "([{«„“‘—–-/".contains(b));
            let k = if c == '"' { 0 } else { 2 } + if opens { 0 } else { 1 };
            return Some((0, if c == '\'' && !opens { "’".into() } else { q[k].clone() }));
        }
        if help.dashes && c == '-' && before == Some('-') {
            return Some((1, "—".into()));
        }
        if help.dashes && c == '.' && r.start >= 2 && *self.doc.text.slice(self.doc.text.clamp(r.start - 2)..r.start) == *".." {
            return Some((2, "…".into()));
        }
        None
    }

    pub fn newline(&self, auto: bool) -> Edit {
        let eol = self.doc.eol.text();
        self.each(|_, s| {
            let r = s.range();
            if !auto {
                return (r, eol.into(), (eol.len(), eol.len()));
            }
            let line = self.doc.text.line_of(r.start);
            let full = self.doc.text.line(line);
            let text = self.doc.text.slice(full.start..r.start);
            let mut out = format!("{eol}{}", lead(&text));
            let last = text.trim_end();
            let inside = !last.is_empty() && matches!(pair::kind_at(self.doc, full.start + last.len() - 1), Kind::Comment | Kind::String);
            if !inside && opener(&self.doc.lang, last) {
                out = format!("{eol}{}{}", lead(&text), self.style.unit());
                let after = self.doc.text.line(self.doc.text.line_of(r.end)).end;
                let rest = self.doc.text.slice(r.end..after);
                let open = last.bytes().last().unwrap_or(0);
                if pair::opens(open) && rest.trim_start().as_bytes().first() == Some(&pair::other(open)) {
                    let k = out.len();
                    let gap = rest.len() - rest.trim_start().len();
                    return (r.start..r.end + gap, format!("{out}{eol}{}", lead(&text)), (k, k));
                }
            }
            let n = out.len();
            (r, out, (n, n))
        })
    }

    pub fn tab(&self) -> Edit {
        self.each(|_, s| {
            let r = s.range();
            let t = if self.style.spaces {
                let line = self.doc.text.line(self.doc.text.line_of(r.start));
                let mut col = 0;
                for c in self.doc.text.slice(line.start..r.start).chars() {
                    col += if c == '\t' { self.style.tab - col % self.style.tab } else { 1 };
                }
                " ".repeat(self.style.tab - col % self.style.tab)
            } else {
                "\t".into()
            };
            let n = t.len();
            (r, t, (n, n))
        })
    }

    pub fn erase(&self, v: &view::View, what: Erase, closers: &[usize]) -> Edit {
        let t = &self.doc.text;
        self.each(|_, s| {
            let r = s.range();
            let at = r.start;
            let r = if !s.is_caret() {
                r
            } else {
                match what {
                    Erase::Back => {
                        let line = t.line(t.line_of(at));
                        let before = t.slice(line.start..at);
                        if self.style.spaces && !before.is_empty() && before.bytes().all(|b| b == b' ') {
                            let n = (before.len() - 1) % self.style.tab + 1;
                            at - n..at
                        } else if closers.contains(&at) && t.char_before(at).is_some_and(|c| "([{\"'`".contains(c)) {
                            at - 1..at + 1
                        } else {
                            // Of a letter with marks the last mark goes; a picture goes whole.
                            let whole = view::prev(self.doc, at);
                            let one = at - t.char_before(at).map_or(0, |c| c.len_utf8());
                            let mark = t.char_at(one).is_some_and(|c| matches!(c as u32, 0x300..0x370 | 0x591..0x5C8 | 0x64B..0x660 | 0x900..0xE80));
                            (if mark { one } else { whole })..at
                        }
                    }
                    Erase::Forward => at..view::next(self.doc, at),
                    Erase::WordBack => view::word_left(self.doc, at)..at,
                    Erase::WordForward => at..view::word_right(self.doc, at),
                    Erase::ToLineStart => {
                        let row = v.row_of(self.doc, at, s.up);
                        (if row.start < at { row.start } else { view::prev(self.doc, at) })..at
                    }
                    Erase::ToLineEnd => {
                        let end = t.line(t.line_of(at)).end;
                        at..if end > at { end } else { view::next(self.doc, at) }
                    }
                }
            };
            (r, String::new(), (0, 0))
        })
    }

    // ----- lines further in and out --------------------------------------------------

    pub fn shift_right(&self) -> Edit {
        let unit = self.style.unit();
        let mut c = vec![];
        let ranges = self.lines();
        let one = ranges.iter().map(|r| r.len()).sum::<usize>() == 1;
        for l in ranges.into_iter().flatten() {
            if one || !blank(&self.doc.line_text(l)) {
                let at = self.doc.text.line_start(l);
                c.push(Change::new(at..at, unit.clone()));
            }
        }
        self.keep(c)
    }

    pub fn shift_left(&self) -> Edit {
        let mut c = vec![];
        for l in self.lines().into_iter().flatten() {
            let text = self.doc.line_text(l);
            let at = self.doc.text.line_start(l);
            let n = if text.starts_with('\t') { 1 } else { text.bytes().take(self.style.tab).take_while(|b| *b == b' ').count() };
            if n > 0 {
                c.push(Change::new(at..at + n, ""));
            }
        }
        self.keep(c)
    }

    pub fn convert_indent(&self, spaces: bool) -> Edit {
        let to = Style { spaces, ..self.style };
        let mut c = vec![];
        for r in self.lines_or_all() {
            self.doc.text.each_line(r.start, |i, l| {
                let old = lead(l);
                if !old.is_empty() {
                    let new = to.lead(indent(old, self.style.tab));
                    if new != old {
                        let at = self.doc.text.line_start(i);
                        c.push(Change::new(at..at + old.len(), new));
                    }
                }
                i + 1 < r.end
            });
        }
        self.keep(c)
    }

    pub fn trim(&self, empty_too: bool, not_at_caret: bool) -> Edit {
        let mut c = vec![];
        let mut at = 0;
        let ranges = if not_at_caret { vec![0..self.doc.text.lines()] } else { self.lines_or_all() };
        for r in ranges {
            self.doc.text.each_line(r.start, |i, l| {
                let kept = l.trim_end_matches([' ', '\t']).len();
                if kept < l.len() && (empty_too || kept > 0) {
                    at = self.doc.text.line_start(i);
                    let gone = at + kept..at + l.len();
                    // What is being typed isn't pulled away from under the caret.
                    if !(not_at_caret && self.sels.iter().any(|s| s.head > gone.start && s.head <= gone.end)) {
                        c.push(Change::new(gone, ""));
                    }
                }
                i + 1 < r.end
            });
        }
        self.keep(c)
    }

    // ----- comments ----------------------------------------------------------------

    fn line_mark(&self) -> Option<&'a str> {
        let f = &self.doc.lang.file;
        f.line.first().or(f.lead.first()).map(|s| s.as_str())
    }

    fn block_marks(&self) -> Option<(&'a str, &'a str)> {
        let b = self.doc.lang.file.block.first()?;
        Some((b.get(0)?.as_str()?, b.get(1)?.as_str()?))
    }

    pub fn can_comment(&self) -> bool {
        self.line_mark().is_some() || self.block_marks().is_some()
    }

    fn full_lines(&self) -> Vec<usize> {
        let all: Vec<usize> = self.lines().into_iter().flatten().collect();
        let some: Vec<usize> = all.iter().copied().filter(|l| !blank(&self.doc.line_text(*l))).collect();
        if some.is_empty() { all } else { some }
    }

    pub fn is_commented(&self) -> bool {
        if let Some(m) = self.line_mark()
            && self.full_lines().iter().all(|l| self.doc.line_text(*l).trim_start().starts_with(m))
        {
            return true;
        }
        self.block_marks().is_some_and(|(b, e)| {
            self.lines().into_iter().all(|r| {
                let t = self.doc.text.slice(self.doc.text.line(r.start).start..self.doc.text.line(r.end - 1).end);
                let t = t.trim();
                t.len() >= b.len() + e.len() && t.starts_with(b) && t.ends_with(e)
            })
        })
    }

    pub fn toggle_comment(&self, space: bool, at_indent: bool) -> Edit {
        if self.is_commented() { self.uncomment(space) } else if self.line_mark().is_some() { self.comment_lines(space, at_indent) } else { self.comment_block(space, true) }
    }

    pub fn comment_lines(&self, space: bool, at_indent: bool) -> Edit {
        let Some(m) = self.line_mark() else { return self.comment_block(space, true) };
        let lines = self.full_lines();
        // All at the column of the line furthest to the left.
        let col = if at_indent { lines.iter().map(|l| lead(&self.doc.line_text(*l)).len()).min().unwrap_or(0) } else { 0 };
        let text = format!("{m}{}", if space { " " } else { "" });
        let c = lines.iter().map(|l| self.doc.text.line_start(*l) + col).map(|at| Change::new(at..at, text.clone())).collect();
        self.keep(c)
    }

    /// Around what is selected, or around whole lines.
    pub fn comment_block(&self, space: bool, whole: bool) -> Edit {
        let Some((b, e)) = self.block_marks() else { return if self.line_mark().is_some() { self.comment_lines(space, true) } else { self.keep(vec![]) } };
        let gap = if space { " " } else { "" };
        let places: Vec<Range<usize>> = if whole {
            let of = |r: Range<usize>| {
                let start = self.doc.text.line(r.start).start;
                start + lead(&self.doc.line_text(r.start)).len()..self.doc.text.line(r.end - 1).end
            };
            self.lines().into_iter().map(of).collect()
        } else {
            self.sels.iter().map(|s| s.range()).collect()
        };
        let mut c = vec![];
        for r in &places {
            if r.is_empty() {
                c.push(Change::new(r.clone(), format!("{b}{gap}{gap}{e}")));
            } else {
                c.push(Change::new(r.start..r.start, format!("{b}{gap}")));
                c.push(Change::new(r.end..r.end, format!("{gap}{e}")));
            }
        }
        let mut out = self.keep(c);
        for s in out.sels.iter_mut().filter(|_| places.iter().all(|p| p.is_empty())) {
            *s = Sel::caret(s.head - e.len() - gap.len());
        }
        out
    }

    pub fn uncomment(&self, space: bool) -> Edit {
        let mut c = vec![];
        if let Some(m) = self.line_mark() {
            for l in self.full_lines() {
                let text = self.doc.line_text(l);
                let k = lead(&text).len();
                if text[k..].starts_with(m) {
                    let at = self.doc.text.line_start(l) + k;
                    let gap = (space && text[k + m.len()..].starts_with(' ')) as usize;
                    c.push(Change::new(at..at + m.len() + gap, ""));
                }
            }
        }
        if c.is_empty()
            && let Some((b, e)) = self.block_marks()
        {
            for r in self.lines() {
                let whole = self.doc.text.line(r.start).start..self.doc.text.line(r.end - 1).end;
                let t = self.doc.text.slice(whole.clone());
                let (Some(x), Some(y)) = (t.find(b), t.rfind(e)) else { continue };
                if x + b.len() > y {
                    continue;
                }
                let gap = |has: bool| (space && has && y > x + b.len() + 1) as usize;
                let x_end = x + b.len() + gap(t[x + b.len()..].starts_with(' '));
                let y_start = y - gap(t[..y].ends_with(' '));
                c.push(Change::new(whole.start + x..whole.start + x_end, ""));
                c.push(Change::new(whole.start + y_start..whole.start + y + e.len(), ""));
            }
        }
        self.keep(c)
    }

    // ----- lines ---------------------------------------------------------------------

    /// The lines without their ends, and the ends.
    fn take(&self, r: Range<usize>) -> (Vec<String>, Vec<String>) {
        r.map(|i| {
            let (l, f) = (self.doc.text.line(i), self.doc.text.line_full(i));
            (self.doc.text.slice(l.clone()).into_owned(), self.doc.text.slice(l.end..f.end).into_owned())
        })
        .unzip()
    }

    fn whole(&self, r: &Range<usize>) -> Range<usize> {
        self.doc.text.line_start(r.start)..self.doc.text.line_full(r.end - 1).end
    }

    /// Puts other lines in their place; what was selected is selected again.
    fn relines(&self, f: impl Fn(Vec<String>) -> Vec<String>) -> Edit {
        let mut c = vec![];
        for r in self.lines_or_all() {
            // An empty last line is where the text ends, not a line to sort.
            let r = if r.end == self.doc.text.lines() && r.len() > 1 && self.doc.text.line(r.end - 1).is_empty() { r.start..r.end - 1 } else { r };
            let (lines, ends) = self.take(r.clone());
            let new = f(lines);
            let mut out = String::new();
            for (i, l) in new.iter().enumerate() {
                out.push_str(l);
                out.push_str(if i + 1 == new.len() { &ends[ends.len() - 1] } else { &ends[i] });
            }
            let whole = self.whole(&r);
            if self.doc.text.slice(whole.clone()) != out {
                c.push(Change::new(whole, out));
            }
        }
        let mut e = self.keep(vec![]);
        if !self.sels.iter().all(|s| s.is_caret()) {
            let mut moved = 0isize;
            let sels: Vec<Sel> = c
                .iter()
                .map(|c| {
                    let at = (c.at.start as isize + moved) as usize;
                    moved += c.text.len() as isize - c.at.len() as isize;
                    Sel::new(at, at + c.text.len())
                })
                .collect();
            if !sels.is_empty() {
                e.main = sels.len() - 1;
                e.sels = sels;
            }
        } else {
            let end = c.iter().fold(self.doc.text.len(), |n, c| n + c.text.len() - c.at.len());
            e.sels.iter_mut().for_each(|s| *s = Sel::caret(s.head.min(end)));
        }
        e.changes = c;
        e
    }

    pub fn sort(&self, down: bool) -> Edit {
        self.relines(|mut l| {
            l.sort_by(|a, b| natural(&a.to_lowercase(), &b.to_lowercase()).then_with(|| a.cmp(b)));
            if down {
                l.reverse();
            }
            l
        })
    }

    pub fn sort_by(&self, o: &SortBy) -> Result<Edit, String> {
        let re = match &o.pattern {
            Some(p) => Some(regex::RegexBuilder::new(p).case_insensitive(o.any_case).build().map_err(|e| e.to_string())?),
            None => None,
        };
        let key = |l: &str| -> Option<String> {
            let k = if let Some(re) = &re {
                let c = re.captures(l)?;
                c.get(o.group).or(c.get(0))?.as_str().to_string()
            } else if let Some((by, n)) = &o.column {
                l.split(by.as_str()).nth(n.saturating_sub(1))?.trim().to_string()
            } else {
                l.to_string()
            };
            Some(if o.any_case { k.to_lowercase() } else { k })
        };
        Ok(self.relines(|mut l| {
            let head = if o.keep_first && !l.is_empty() { Some(l.remove(0)) } else { None };
            l.sort_by_cached_key(|x| {
                let k = key(x);
                (k.is_none(), Key(k.unwrap_or_default(), o.numbers))
            });
            if o.down {
                l.reverse();
            }
            head.into_iter().chain(l).collect()
        }))
    }

    pub fn reverse(&self) -> Edit {
        self.relines(|mut l| {
            l.reverse();
            l
        })
    }

    pub fn shuffle(&self, seed: u64) -> Edit {
        self.relines(|mut l| {
            let mut x = seed | 1;
            for i in (1..l.len()).rev() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                l.swap(i, (x % (i as u64 + 1)) as usize);
            }
            l
        })
    }

    pub fn unique(&self) -> Edit {
        self.relines(|mut l| {
            let mut seen = std::collections::HashSet::new();
            l.retain(|x| seen.insert(x.clone()));
            l
        })
    }

    pub fn move_lines(&self, down: bool) -> Edit {
        let mut ranges: Vec<Range<usize>> = vec![];
        for r in self.lines() {
            match ranges.last_mut() {
                Some(l) if l.end == r.start => l.end = r.end,
                _ => ranges.push(r),
            }
        }
        let n = self.doc.text.lines();
        if ranges.iter().any(|r| if down { r.end >= n } else { r.start == 0 }) {
            return self.keep(vec![]);
        }
        let mut c = vec![];
        let mut by = vec![];
        for r in &ranges {
            let all = if down { r.start..r.end + 1 } else { r.start - 1..r.end };
            let (mut lines, ends) = self.take(all.clone());
            let len = |k: usize| lines[k].len();
            // How far the lines that are selected go, in letters.
            by.push(if down { (len(lines.len() - 1) + ends[0].len()) as isize } else { -((len(0) + ends[0].len()) as isize) });
            if down { lines.rotate_right(1) } else { lines.rotate_left(1) }
            let out: String = lines.iter().zip(&ends).flat_map(|(l, e)| [l.as_str(), e.as_str()]).collect();
            c.push(Change::new(self.whole(&all), out));
        }
        let end = self.doc.text.len() as isize;
        let sels = self
            .sels
            .iter()
            .map(|s| {
                let l = self.doc.text.line_of(s.range().start);
                let d = by[ranges.iter().position(|r| r.contains(&l)).unwrap_or(0)];
                let go = |x: usize| (x as isize + d).clamp(0, end) as usize;
                Sel::new(go(s.anchor), go(s.head))
            })
            .collect();
        Edit { changes: c, sels, main: self.main, closers: vec![] }
    }

    pub fn duplicate(&self) -> Edit {
        let mut c = vec![];
        for r in self.lines() {
            let whole = self.whole(&r);
            let text = self.doc.text.slice(whole.clone()).into_owned();
            let has_end = self.doc.text.line(r.end - 1).end < whole.end;
            // Put in before, so that the copy below is the one that is selected.
            c.push(Change::new(whole.start..whole.start, if has_end { text } else { text + self.doc.eol.text() }));
        }
        let sels = self
            .sels
            .iter()
            .map(|s| {
                let r = s.range();
                let d: usize = c.iter().filter(|c| c.at.start <= r.start).map(|c| c.text.len()).sum();
                Sel::new(s.anchor + d, s.head + d)
            })
            .collect();
        Edit { changes: c, sels, main: self.main, closers: vec![] }
    }

    pub fn delete_lines(&self) -> Edit {
        let mut c: Vec<Change> = vec![];
        for r in self.lines() {
            let mut w = self.whole(&r);
            // With the last line goes the end of the one before it.
            if r.end == self.doc.text.lines() && r.start > 0 {
                w.start = self.doc.text.line(r.start - 1).end;
            }
            match c.last_mut() {
                Some(l) if l.at.end >= w.start => l.at.end = w.end,
                _ => c.push(Change::new(w, "")),
            }
        }
        let mut e = self.keep(c);
        e.sels.iter_mut().for_each(|s| *s = Sel::caret(s.head));
        e
    }

    pub fn join_lines(&self) -> Edit {
        let mut c = vec![];
        for r in self.lines() {
            let last = if r.len() == 1 { (r.end + 1).min(self.doc.text.lines()) } else { r.end };
            let mut any = false;
            for i in r.start..last.saturating_sub(1) {
                let (a, b) = (self.doc.text.line(i), self.doc.text.line(i + 1));
                let (x, y) = (self.doc.text.slice(a.clone()), self.doc.text.slice(b.clone()));
                let start = a.start + x.trim_end().len();
                let end = b.start + (y.len() - y.trim_start().len());
                let start = start.max(c.last().map_or(0, |c: &Change| c.at.end));
                any |= !x.trim().is_empty();
                c.push(Change::new(start..end, if !any || y.trim().is_empty() { "" } else { " " }));
            }
        }
        self.keep(c)
    }

    // ----- what is selected ---------------------------------------------------------

    pub fn surround(&self, open: &str, close: &str) -> Edit {
        self.each(|_, s| {
            let r = s.range();
            let t = format!("{open}{}{close}", self.doc.text.slice(r.clone()));
            let (a, b) = (open.len(), open.len() + r.len());
            (r, t, if s.head < s.anchor { (b, a) } else { (a, b) })
        })
    }

    /// Puts what `f` makes of it in place of what is selected, or of the
    /// word at the caret.
    pub fn transform(&self, f: impl Fn(&str) -> String) -> Edit {
        self.each(|_, s| {
            let r = if s.is_caret() { view::word_at(self.doc, s.head) } else { s.range() };
            let old = self.doc.text.slice(r.clone());
            let new = f(&old);
            let n = new.len();
            if new == old {
                let at = s.over(r.clone());
                return (r.start..r.start, String::new(), if s.is_caret() { (s.head - r.start, s.head - r.start) } else { (at.anchor - r.start, at.head - r.start) });
            }
            (r, new, if s.is_caret() { (n, n) } else { (0, n) })
        })
    }
}

/// How lines are sorted when not by all of them.
#[derive(Clone, Debug, Default)]
pub struct SortBy {
    /// What stands between columns, and which one, from 1.
    pub column: Option<(String, usize)>,
    pub pattern: Option<String>,
    pub group: usize,
    pub any_case: bool,
    pub numbers: bool,
    pub keep_first: bool,
    pub down: bool,
}

#[derive(PartialEq, Eq)]
struct Key(String, bool);
impl PartialOrd for Key {
    fn partial_cmp(&self, o: &Key) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Key {
    fn cmp(&self, o: &Key) -> std::cmp::Ordering {
        if self.1 { natural(&self.0, &o.0) } else { self.0.cmp(&o.0) }
    }
}

/// `a2` before `a10`.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    let (mut a, mut b) = (a, b);
    loop {
        let digits = |s: &str| s.bytes().take_while(|c| c.is_ascii_digit()).count();
        let (x, y) = (digits(a), digits(b));
        if x > 0 && y > 0 {
            let (m, n) = (a[..x].trim_start_matches('0'), b[..y].trim_start_matches('0'));
            let o = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
            if o != Equal {
                return o;
            }
            (a, b) = (&a[x..], &b[y..]);
            continue;
        }
        let (mut i, mut j) = (a.chars(), b.chars());
        match (i.next(), j.next()) {
            (Some(c), Some(d)) if c == d => (a, b) = (i.as_str(), j.as_str()),
            (c, d) => return c.cmp(&d),
        }
    }
}

/// How a file is indented, when it says so itself.
pub fn detect(doc: &Doc) -> Option<Style> {
    let (mut tabs, mut spaces) = (0, 0);
    let mut steps = [0usize; 17];
    let mut last = 0usize;
    doc.text.each_line(0, |i, l| {
        if blank(l) {
            return i < 3000;
        }
        if l.starts_with('\t') {
            tabs += 1;
            last = 0;
        } else {
            let n = l.bytes().take_while(|b| *b == b' ').count();
            // ` * ` of a long comment is no step.
            if !(n % 2 == 1 && l[n..].starts_with('*')) {
                spaces += (n >= 2) as usize;
                let d = n.abs_diff(last);
                if (2..=16).contains(&d) && n > last {
                    steps[d] += 1;
                }
                last = n;
            }
        }
        i < 3000
    });
    if tabs + spaces < 2 {
        return None;
    }
    if tabs > spaces {
        return Some(Style { tab: 0, spaces: false });
    }
    let best = [4, 2, 8, 3, 6].into_iter().max_by_key(|k| (steps[*k], std::cmp::Reverse(*k)))?;
    (steps[best] > 0).then_some(Style { tab: best, spaces: true })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::lang;
    use crate::rope::Rope;

    /// `|` is a caret, `[…]` in `‹›` what is selected.
    pub fn marked(s: &str) -> (String, Vec<Sel>) {
        let (mut t, mut sels, mut from) = (String::new(), vec![], None);
        for c in s.chars() {
            match c {
                '|' => sels.push(Sel::caret(t.len())),
                '‹' => from = Some(t.len()),
                '›' => sels.push(Sel::new(from.take().unwrap(), t.len())),
                c => t.push(c),
            }
        }
        (t, sels)
    }

    pub fn shown(t: &str, sels: &[Sel]) -> String {
        let mut out = t.to_string();
        for s in sels.iter().rev() {
            if s.is_caret() {
                out.insert(s.head, '|');
            } else {
                out.insert(s.range().end, '›');
                out.insert(s.range().start, '‹');
            }
        }
        out
    }

    fn run(lang: &str, s: &str, f: impl Fn(&On) -> Edit) -> String {
        let (t, sels) = marked(s);
        let mut d = Doc::new(Rope::new(&t), lang::by_name(lang).unwrap());
        let e = f(&On { doc: &d, sels: &sels, main: 0, style: Style { tab: 4, spaces: true } });
        d.edit(e.changes, &sels, &e.sels, crate::doc::Group::Other, 0.0);
        let out = shown(&d.text.text(), &e.sels);
        d.undo();
        assert_eq!(d.text.text(), t);
        out
    }

    fn help() -> Help {
        Help { pairs: true, indent: true, ..Help::default() }
    }

    #[test]
    fn typing() {
        let rs = |s, c: &str| run("Rust", s, |o| o.typed(c, &help(), &[]));
        assert_eq!(rs("a| b|", "x"), "ax| bx|");
        assert_eq!(rs("f|", "("), "f(|)");
        assert_eq!(rs("|f", "("), "(|f");
        assert_eq!(rs("‹ab› c", "["), "[‹ab›] c");
        assert_eq!(rs("a = |", "\""), "a = \"|\"");
        assert_eq!(rs("&|", "'"), "&'|");
        assert_eq!(rs("a {\n    if x {\n        y\n        |\n}", "}"), "a {\n    if x {\n        y\n    }|\n}");
        assert_eq!(run("Rust", "f(|)", |o| o.typed(")", &help(), &[2])), "f()|");
        assert_eq!(run("Rust", "f(|)", |o| o.erase(&crate::view::tests::view("", None).1, Erase::Back, &[2])), "f|");
        let q = Help { quotes: Some(["“".into(), "”".into(), "‘".into(), "’".into()]), dashes: true, ..Help::default() };
        assert_eq!(run("Markdown", "a |", |o| o.typed("\"", &q, &[])), "a “|");
        assert_eq!(run("Markdown", "don|", |o| o.typed("'", &q, &[])), "don’|");
        assert_eq!(run("Markdown", "a -|", |o| o.typed("-", &q, &[])), "a —|");
        assert_eq!(run("Markdown", "a..|", |o| o.typed(".", &q, &[])), "a…|");
        assert_eq!(run("Rust", "a|\nb|", |o| o.insert("1\n2\n")), "a1|\nb2|");
        assert_eq!(run("Rust", "a|\nb|", |o| o.insert("1\n2\n3")), "a1\n2\n3|\nb1\n2\n3|");
    }

    #[test]
    fn new_lines() {
        let nl = |l, s| run(l, s, |o| o.newline(true));
        assert_eq!(nl("Rust", "    a|b"), "    a\n    |b");
        assert_eq!(nl("Rust", "  f {|"), "  f {\n      |");
        assert_eq!(nl("Rust", "  f {|}"), "  f {\n      |\n  }");
        assert_eq!(nl("Rust", "  // f {|"), "  // f {\n  |");
        assert_eq!(nl("Python", "def a():|"), "def a():\n    |");
        assert_eq!(nl("Ruby", "def a|"), "def a\n    |");
        assert_eq!(nl("Ruby", "if a then b end|"), "if a then b end\n|");
        assert_eq!(nl("Rust", "  | a"), "  \n  | a");
    }

    #[test]
    fn indentation() {
        assert_eq!(run("Rust", "‹a\n\n  b›\nc", |o| o.shift_right()), "‹    a\n\n      b›\nc");
        assert_eq!(run("Rust", "|a", |o| o.shift_right()), "    |a");
        assert_eq!(run("Rust", "‹      a\n\tb\n c›", |o| o.shift_left()), "‹  a\nb\nc›");
        assert_eq!(run("Rust", "a|", |o| o.tab()), "a   |");
        assert_eq!(run("Rust", "|\ta\n      b", |o| o.convert_indent(true)), "|    a\n      b");
        assert_eq!(run("Rust", "|    a\n      b", |o| o.convert_indent(false)), "|\ta\n\t  b");
        let e = |s| run("Rust", s, |o| o.erase(&crate::view::tests::view("", None).1, Erase::Back, &[]));
        assert_eq!(e("      |a"), "    |a");
        assert_eq!(e("    |a"), "|a");
        assert_eq!(e("b   |a"), "b  |a");
        assert_eq!(e("👩‍👧|a"), "|a");
        assert_eq!(e("e\u{301}|a"), "e|a");
        assert_eq!(e("a\r\n|b"), "a|b");
        assert_eq!(run("Rust", "a  \n  \nb |", |o| o.trim(true, false)), "a\n\nb|");
        assert_eq!(run("Rust", "a  \n  \nb |", |o| o.trim(false, true)), "a\n  \nb |");
    }

    #[test]
    fn comments() {
        let t = |l, s| run(l, s, |o| o.toggle_comment(true, true));
        assert_eq!(t("Rust", "‹  a\n\n    b›"), "‹  // a\n\n  //   b›");
        assert_eq!(t("Rust", "‹  // a\n\n  //   b›"), "‹  a\n\n    b›");
        assert_eq!(t("CSS", "  a {|}"), "  /* a {|} */");
        assert_eq!(t("CSS", "  /* a {|} */"), "  a {|}");
        assert_eq!(run("Rust", "a ‹b› c", |o| o.comment_block(true, false)), "a ‹/* b */› c");
        assert_eq!(run("Rust", "a |", |o| o.comment_block(true, false)), "a /* | */");
        assert_eq!(t("Plain Text", "a|"), "a|");
    }

    #[test]
    fn lines() {
        assert_eq!(run("Rust", "a\nb|\nc", |o| o.move_lines(false)), "b|\na\nc");
        assert_eq!(run("Rust", "a\nb|\nc", |o| o.move_lines(true)), "a\nc\nb|");
        assert_eq!(run("Rust", "a|\nb", |o| o.move_lines(false)), "a|\nb");
        assert_eq!(run("Rust", "‹a\nbb›\nccc\n", |o| o.move_lines(true)), "ccc\n‹a\nbb›\n");
        assert_eq!(run("Rust", "a10|\nB\na2\n", |o| o.sort(false)), "a2\n|a10\nB\n");
        assert_eq!(run("Rust", "‹b\na\nb›\nc", |o| o.unique()), "‹b\na\n›c");
        assert_eq!(run("Rust", "a\nb|\n", |o| o.duplicate()), "a\nb\nb|\n");
        assert_eq!(run("Rust", "a\nb|", |o| o.duplicate()), "a\nb\nb|");
        assert_eq!(run("Rust", "a\nb|\nc", |o| o.delete_lines()), "a\n|c");
        assert_eq!(run("Rust", "a\nb|", |o| o.delete_lines()), "a|");
        assert_eq!(run("Rust", "a|\n   b\nc", |o| o.join_lines()), "a| b\nc");
        assert_eq!(run("Rust", "‹a\n   b\n\nc›", |o| o.join_lines()), "‹a b c›");
        let by = SortBy { column: Some((",".into(), 2)), numbers: true, keep_first: true, ..SortBy::default() };
        assert_eq!(run("Rust", "|n,v\na,10\nb,9", |o| o.sort_by(&by).unwrap()), "|n,v\nb,9\na,10");
    }

    #[test]
    fn transforms() {
        assert_eq!(run("Rust", "a ‹bc› d", |o| o.transform(|s| s.to_uppercase())), "a ‹BC› d");
        assert_eq!(run("Rust", "a b|c d", |o| o.transform(|s| s.to_uppercase())), "a BC| d");
    }

    #[test]
    fn detected() {
        let d = |s: &str| detect(&Doc::new(Rope::new(s), lang::plain()));
        assert_eq!(d("a\n  b\n    c\n  d\n"), Some(Style { tab: 2, spaces: true }));
        assert_eq!(d("a\n    b\n        c\n"), Some(Style { tab: 4, spaces: true }));
        assert_eq!(d("a\n\tb\n\tc\n"), Some(Style { tab: 0, spaces: false }));
        assert_eq!(d("a\nb\n"), None);
    }
}
