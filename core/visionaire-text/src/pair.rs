//! Brackets and what belongs to them. Those in strings and comments are
//! only letters.

use std::ops::Range;

use crate::doc::Doc;
use crate::lex::{self, Kind};

/// How far the other bracket is looked for.
const LINES: usize = 20_000;
const BYTES: usize = 4 << 20;

pub fn other(b: u8) -> u8 {
    match b {
        b'(' => b')',
        b')' => b'(',
        b'[' => b']',
        b']' => b'[',
        b'{' => b'}',
        b'}' => b'{',
        _ => b,
    }
}

pub fn opens(b: u8) -> bool {
    matches!(b, b'(' | b'[' | b'{')
}

fn of_line(doc: &Doc, line: usize) -> Vec<(u32, u8)> {
    lex::brackets(&doc.lang, &doc.line_text(line), doc.state(line))
}

/// Goes from `at` one way, until a bracket has nothing it belongs to.
fn walk(doc: &Doc, at: usize, back: bool, want: Option<u8>) -> Option<(usize, u8)> {
    let first = doc.text.line_of(at);
    let mut depth = 0i32;
    let mut seen = 0;
    let mut line = first;
    loop {
        let start = doc.text.line_start(line);
        let all = of_line(doc, line);
        let mut look = |(k, b): (u32, u8)| {
            let p = start + k as usize;
            if (back && p >= at) || (!back && p < at) || want.is_some_and(|w| b != w && b != other(w)) {
                return None;
            }
            if opens(b) == back {
                if depth == 0 {
                    return Some((p, b));
                }
                depth -= 1;
            } else {
                depth += 1;
            }
            None
        };
        let hit = if back { all.into_iter().rev().find_map(&mut look) } else { all.into_iter().find_map(&mut look) };
        if hit.is_some() {
            return hit;
        }
        seen += doc.text.line_full(line).len();
        if seen > BYTES || line.abs_diff(first) > LINES || (back && line == 0) || (!back && line + 1 >= doc.text.lines()) {
            return None;
        }
        line = if back { line - 1 } else { line + 1 };
    }
}

/// The bracket that a closing one put in at `at` would belong to.
pub fn open_before(doc: &Doc, at: usize, close: u8) -> Option<usize> {
    walk(doc, at, true, Some(other(close))).map(|h| h.0)
}

/// The other one of a bracket at this place.
pub fn matching(doc: &Doc, at: usize) -> Option<usize> {
    let line = doc.text.line_of(at);
    let k = (at - doc.text.line_start(line)) as u32;
    let b = of_line(doc, line).into_iter().find(|x| x.0 == k)?.1;
    if opens(b) { walk(doc, at + 1, false, Some(other(b))) } else { walk(doc, at, true, Some(other(b))) }.map(|h| h.0)
}

/// The two brackets a caret touches: the one before it goes first.
pub fn touched(doc: &Doc, at: usize) -> Option<(usize, usize)> {
    for p in [at.checked_sub(1), Some(at)].into_iter().flatten() {
        if doc.text.byte_at(p).is_some_and(|b| b"()[]{}".contains(&b))
            && let Some(o) = matching(doc, p)
        {
            return Some((p.min(o), p.max(o)));
        }
    }
    None
}

/// What the nearest pair around a selection holds; the pair too, when all
/// of that is selected already.
pub fn around(doc: &Doc, r: Range<usize>) -> Option<Range<usize>> {
    let line = doc.text.line_of(r.start);
    let start = doc.text.line_start(line);
    // A string on this line is nearer than any bracket.
    for s in doc.parts(line).spans.iter().filter(|s| s.kind == Kind::String) {
        let (a, b) = (start + s.start as usize, start + s.end as usize);
        let text = doc.text.slice(a..b);
        let quote = text.chars().next().unwrap_or(' ');
        if a <= r.start && b >= r.end && b - a >= 2 && "\"'`".contains(quote) && text.ends_with(quote) && (a, b) != (r.start, r.end) {
            let inside = a + 1..b - 1;
            if r.start >= inside.start && r.end <= inside.end && (r != inside) {
                return Some(inside);
            }
            return Some(a..b);
        }
    }
    let (open, b) = walk(doc, r.start, true, None)?;
    let (close, _) = walk(doc, r.end, false, Some(b))?;
    if open + 1 == r.start && close == r.end { Some(open..close + 1) } else { Some(open + 1..close) }
}

/// What the letter at a place is a part of.
pub fn kind_at(doc: &Doc, at: usize) -> Kind {
    let at = doc.text.clamp(at);
    let line = doc.text.line_of(at);
    let k = (at - doc.text.line_start(line)) as u32;
    doc.parts(line).spans.iter().find(|s| s.start <= k && k < s.end).map_or(Kind::Plain, |s| s.kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::tests::view;

    #[test]
    fn pairs() {
        let t = "f(a, \")\", [b\n]) }";
        let (d, _) = view(t, None);
        assert_eq!(matching(&d, 1), Some(14));
        assert_eq!(matching(&d, 14), Some(1));
        assert_eq!(matching(&d, 6), None);
        assert_eq!(matching(&d, 16), None);
        assert_eq!(touched(&d, 2), Some((1, 14)));
        assert_eq!(around(&d, 3..3), Some(2..14));
        assert_eq!(around(&d, 2..14), Some(1..15));
        assert_eq!(around(&d, 6..6), Some(6..7));
        assert_eq!(around(&d, 6..7), Some(5..8));
        assert_eq!(open_before(&d, 11, b')'), Some(1));
    }
}
