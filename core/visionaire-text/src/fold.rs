//! What can be folded: a block in brackets, lines further to the right, a
//! long comment, a section under a heading, a marked region.
//!
//! Whether a line folds is asked for every line on the screen, so it looks
//! only at its neighbours. Where the fold ends is looked for when somebody
//! folds it.

use std::ops::Range;

use crate::doc::Doc;
use crate::lang::{Engine, FoldBy};
use crate::lex;

/// The line that stays, and the last one under it that is hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    pub line: usize,
    pub last: usize,
}

impl Fold {
    pub fn hidden(&self) -> Range<usize> {
        self.line + 1..self.last + 1
    }
}

pub fn blank(line: &str) -> bool {
    line.bytes().all(|b| b == b' ' || b == b'\t')
}

/// The width of the spaces a line starts with.
pub fn indent(line: &str, tab: usize) -> usize {
    let mut n = 0;
    for b in line.bytes() {
        match b {
            b' ' => n += 1,
            b'\t' => n += tab - n % tab,
            _ => break,
        }
    }
    n
}

const TAB: usize = 4;
/// How far a neighbour is looked for over empty lines.
const NEAR: usize = 200;

fn next_full(doc: &Doc, line: usize) -> Option<usize> {
    (line + 1..doc.text.lines().min(line + NEAR)).find(|&i| !blank(&doc.line_text(i)))
}

fn first_byte(s: &str) -> u8 {
    s.trim_start_matches([' ', '\t']).as_bytes().first().copied().unwrap_or(0)
}

fn closes(b: u8) -> bool {
    matches!(b, b'}' | b')' | b']')
}

/// A comment, a string or a fence that a line leaves open.
fn opens_long(doc: &Doc, line: usize) -> bool {
    if line + 1 >= doc.text.lines() {
        return false;
    }
    let (before, after) = (long_kind(doc, doc.state(line)), long_kind(doc, doc.state(line + 1)));
    after != 0 && after != before
}

fn long_kind(doc: &Doc, state: u32) -> u32 {
    if state == lex::FIRST {
        return 0;
    }
    let (mode, host) = (state & 15, state >> 24);
    match doc.lang.engine {
        Engine::Markdown if host != 0 || mode == 7 => 7 + (host << 4),
        Engine::Markup | Engine::Php | Engine::Css if mode == 1 => 1,
        Engine::Markup | Engine::Php | Engine::Css => 0,
        _ if matches!(mode, 1 | 2 | 4) => mode | (state & 0xFF0),
        _ => 0,
    }
}

fn level(line: &str) -> usize {
    let n = line.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&n) && line.as_bytes().get(n).is_none_or(|b| *b == b' ') { n } else { 0 }
}

/// A heading's depth in a file of sections; 0 for any other line.
fn section(doc: &Doc, i: usize, line: &str) -> usize {
    match doc.lang.engine {
        Engine::Markdown if doc.state(i) & 0xFF00_000F == 0 || i == 0 => level(line),
        Engine::Ini if line.trim_start().starts_with('[') && line.trim_end().ends_with(']') && !line.contains(',') => 1,
        Engine::Diff if line.starts_with("diff ") || line.starts_with("Index: ") => 1,
        Engine::Diff if line.starts_with("@@") => 2,
        _ => 0,
    }
}

/// `#region`, `// region`, `<!-- #region -->`: 1 opens, -1 closes.
fn region(line: &str) -> i32 {
    if memchr::memmem::find(line.as_bytes(), b"region").is_none() {
        return 0;
    }
    let t = line.trim_start_matches([' ', '\t', '/', '#', '-', '<', '!', '*', ';', '%', '"']);
    if t.starts_with("endregion") {
        -1
    } else if t.len() < line.len() && (t == "region" || t.starts_with("region ")) {
        1
    } else {
        0
    }
}

/// The outermost bracket a line leaves open is found by this many closed.
fn open_brackets(doc: &Doc, line: usize) -> usize {
    let mut open = 0usize;
    for (_, b) in lex::brackets(&doc.lang, &doc.line_text(line), doc.state(line)) {
        if closes(b) {
            open = open.saturating_sub(1);
        } else {
            open += 1;
        }
    }
    open
}

/// Whether a line may be folded.
pub fn can(doc: &Doc, line: usize) -> bool {
    let n = doc.text.lines();
    if line + 1 >= n {
        return false;
    }
    let text = doc.line_text(line);
    if blank(&text) {
        return false;
    }
    if text.len() < 400 && region(&text) == 1 || opens_long(doc, line) {
        return true;
    }
    match doc.lang.fold {
        FoldBy::Headings | FoldBy::Sections => {
            let own = section(doc, line, &text);
            if own > 0 {
                return next_full(doc, line).is_some_and(|i| {
                    let s = section(doc, i, &doc.line_text(i));
                    s == 0 || s > own
                });
            }
        }
        FoldBy::Brackets if open_brackets(doc, line) > 0 => {
            return next_full(doc, line).is_some_and(|i| !closes(first_byte(&doc.line_text(i))));
        }
        _ => {}
    }
    let own = indent(&text, TAB);
    let state = doc.state(line);
    if state != lex::FIRST && matches!(state & 15, 1 | 2 | 4) {
        return false;
    }
    next_full(doc, line).is_some_and(|i| indent(&doc.line_text(i), TAB) > own)
}

/// Where the fold of a line ends.
pub fn at(doc: &Doc, line: usize) -> Option<Fold> {
    if !can(doc, line) {
        return None;
    }
    let n = doc.text.lines();
    let text = doc.line_text(line);
    let mut last = line;
    if region(&text) == 1 {
        let mut depth = 0;
        doc.text.each_line(line, |i, l| {
            depth += region(l);
            last = i;
            depth > 0
        });
        return (last > line).then_some(Fold { line, last });
    }
    if opens_long(doc, line) {
        let kind = long_kind(doc, doc.state(line + 1));
        last = (line + 1..n).find(|&i| i + 1 >= n || long_kind(doc, doc.state(i + 1)) != kind).unwrap_or(n - 1);
        return Some(Fold { line, last });
    }
    let own_section = section(doc, line, &text);
    if own_section > 0 {
        let mut end = n;
        doc.text.each_line(line + 1, |i, l| {
            let s = section(doc, i, l);
            if s > 0 && s <= own_section {
                end = i;
                return false;
            }
            true
        });
        last = trim_blank(doc, line, end - 1);
        return (last > line).then_some(Fold { line, last });
    }
    if doc.lang.fold == FoldBy::Brackets {
        let mut depth = open_brackets(doc, line);
        if depth > 0 {
            let mut found = None;
            let mut state = doc.state(line + 1);
            doc.text.each_line(line + 1, |i, l| {
                let all = lex::brackets(&doc.lang, l, state);
                state = lex::advance(&doc.lang, l, state);
                for (k, (_, b)) in all.iter().enumerate() {
                    if closes(*b) {
                        depth -= 1;
                        if depth == 0 {
                            found = Some((i, stays(l, &all[k + 1..])));
                            return false;
                        }
                    } else {
                        depth += 1;
                    }
                }
                true
            });
            last = match found {
                Some((i, true)) => i - 1,
                Some((i, false)) => i,
                None => n - 1,
            };
            return (last > line).then_some(Fold { line, last });
        }
    }
    let own = indent(&text, TAB);
    doc.text.each_line(line + 1, |i, l| {
        if blank(l) {
            return true;
        }
        if indent(l, TAB) <= own {
            return false;
        }
        last = i;
        true
    });
    (last > line).then_some(Fold { line, last })
}

/// The line with the closing bracket is shown when it starts with it, or
/// when it opens another block after it.
fn stays(line: &str, rest: &[(u32, u8)]) -> bool {
    let mut open = 0;
    for (_, b) in rest {
        open += if closes(*b) { -1 } else { 1 };
    }
    closes(first_byte(line)) || open > 0
}

fn trim_blank(doc: &Doc, line: usize, mut last: usize) -> usize {
    while last > line && blank(&doc.line_text(last)) {
        last -= 1;
    }
    last
}

/// Everything that folds, with its depth from 1, by line.
pub fn all(doc: &Doc) -> Vec<(Fold, usize)> {
    let mut out: Vec<Fold> = Vec::new();
    let n = doc.text.lines();
    let by = doc.lang.fold;
    let mut brackets: Vec<usize> = Vec::new();
    let mut steps: Vec<(usize, usize)> = Vec::new();
    let mut sections: Vec<(usize, usize)> = Vec::new();
    let mut long: Option<(usize, u32)> = None;
    let mut regions: Vec<usize> = Vec::new();
    let mut full = 0; // the last line that isn't empty
    let mut state = doc.state(0);
    let mut end = |line: usize, last: usize| {
        if last > line {
            out.push(Fold { line, last });
        }
    };
    doc.text.each_line(0, |i, l| {
        let next = lex::advance(&doc.lang, l, state);
        let inside = long.is_some();
        if let Some((from, kind)) = long
            && (long_kind(doc, next) != kind || i + 1 == n)
        {
            end(from, i);
            long = None;
        }
        let empty = blank(l);
        let mut opened = false;
        match region(l) {
            1 => {
                regions.push(i);
                opened = true;
            }
            -1 => regions.pop().map_or((), |from| end(from, i)),
            _ => {}
        }
        if by == FoldBy::Brackets && !inside {
            let all = lex::brackets(&doc.lang, l, state);
            for (k, (_, b)) in all.iter().enumerate() {
                if closes(*b) {
                    if let Some(from) = brackets.pop()
                        && from < i
                        && brackets.last() != Some(&from)
                    {
                        end(from, if stays(l, &all[k + 1..]) { i - 1 } else { i });
                    }
                } else {
                    brackets.push(i);
                }
            }
            opened = brackets.last() == Some(&i);
        }
        if !inside && long_kind(doc, next) != 0 && long_kind(doc, next) != long_kind(doc, state) {
            long = Some((i, long_kind(doc, next)));
            opened = true;
        }
        if !empty && !inside {
            let own = section(doc, i, l);
            if own > 0 {
                while sections.last().is_some_and(|s| s.1 >= own) {
                    end(sections.pop().unwrap().0, full);
                }
                sections.push((i, own));
            }
            let d = indent(l, TAB);
            while steps.last().is_some_and(|s| s.1 >= d) {
                let (from, _) = steps.pop().unwrap();
                if from != usize::MAX {
                    end(from, full);
                }
            }
            // A line that already folds in another way isn't counted twice.
            steps.push((if opened || own > 0 { usize::MAX } else { i }, d));
        }
        if !empty {
            full = i;
        }
        state = next;
        true
    });
    for (from, _) in steps.into_iter().filter(|s| s.0 != usize::MAX) {
        end(from, full);
    }
    for (from, _) in sections {
        end(from, full);
    }
    out.sort_by_key(|f| (f.line, std::cmp::Reverse(f.last)));
    out.dedup_by_key(|f| f.line);
    let mut open: Vec<usize> = Vec::new();
    out.into_iter()
        .map(|f| {
            while open.last().is_some_and(|&last| last < f.line) {
                open.pop();
            }
            open.push(f.last);
            (f, open.len())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang;
    use crate::rope::Rope;

    fn folds(lang: &str, text: &str) -> Vec<(usize, usize)> {
        let d = Doc::new(Rope::new(text), lang::by_name(lang).unwrap());
        let one: Vec<_> = (0..d.text.lines()).filter_map(|i| at(&d, i)).map(|f| (f.line, f.last)).collect();
        let every: Vec<_> = all(&d).into_iter().map(|(f, _)| (f.line, f.last)).collect();
        assert_eq!(one, every, "{lang}: one by one, and all at once");
        one
    }

    #[test]
    fn blocks_in_brackets() {
        assert_eq!(folds("Rust", "fn a() {\n  x;\n  if b {\n    c;\n  } else {\n    d;\n  }\n}\n"), [(0, 6), (2, 3), (4, 5)]);
        assert_eq!(folds("Rust", "let a = [\n  1,\n  \"}\", // }\n];\nx {\n}\n"), [(0, 2)]);
        assert_eq!(folds("JavaScript", "foo(a, {\n  b,\n});\nbar(1,\n  2)\nx"), [(0, 1), (3, 4)]);
        assert_eq!(folds("C", "/* a\n b\n */\nint x;\n"), [(0, 2)]);
        assert_eq!(folds("JSON", "{\n \"a\": [\n  1\n ]\n}"), [(0, 3), (1, 2)]);
    }

    #[test]
    fn blocks_by_indentation() {
        assert_eq!(folds("Python", "def a():\n    b\n\n    if c:\n        d\n\nx = 1\n"), [(0, 4), (3, 4)]);
        assert_eq!(folds("YAML", "a:\n  b: 1\n  c:\n    - 1\nd: 2\n"), [(0, 3), (2, 3)]);
        assert_eq!(folds("Plain Text", "a\n b\n  c\nd"), [(0, 2), (1, 2)]);
    }

    #[test]
    fn sections_and_regions() {
        assert_eq!(folds("Markdown", "# A\nx\n## B\ny\n\n# C\n```js\nlet a\n```\nend\n"), [(0, 3), (2, 3), (5, 9), (6, 8)]);
        assert_eq!(folds("INI", "[a]\nx=1\n\n[b]\ny=2"), [(0, 1), (3, 4)]);
        let d = Doc::new(Rope::new("// #region a\nlet x;\n// #endregion\n"), lang::by_name("Rust").unwrap());
        assert_eq!(at(&d, 0), Some(Fold { line: 0, last: 2 }));
    }

    #[test]
    fn depths() {
        let d = Doc::new(Rope::new("a {\n  b {\n    c {\n      1\n    }\n  }\n}\nd {\n  2\n}"), lang::by_name("Rust").unwrap());
        assert_eq!(all(&d).iter().map(|f| f.1).collect::<Vec<_>>(), [1, 2, 3, 1]);
    }
}
