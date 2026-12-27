//! What is on the screen, as one run of numbers the shell draws from.
//!
//! All numbers are 32 bits, little-endian. The head: rows here, rows in all,
//! the first row, lines, the widest row (float), the caret's row and its
//! place (float), the number of splices (all ones: everything is new) and
//! then a line, old and new for each. After it the rows, one after another:
//! line, sub, flags, indent (float), hash (two), and how many there are of
//! letters (UTF-16), pieces, marks, carets, guides, signs. Then the pieces
//! (x, start, length, kind | plain << 8), the marks (from, to, kind), the
//! carets, the guides (x each), the signs (x, kind), and the letters.

use std::hash::Hasher;
use std::ops::Range;

use crate::doc::Doc;
use crate::fold::{self, blank, indent};
use crate::lang::Fx;
use crate::lex::Kind;
use crate::measure::{LONG, simple};
use crate::pair;
use crate::view::{Shift, View};

pub const FIRST: u32 = 1;
pub const FOLDED: u32 = 2;
pub const FOLDS: u32 = 4;
pub const LAST: u32 = 8;
pub const CURRENT: u32 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Mark {
    Selected = 0,
    Found,
    Now,
    Same,
    Pair,
    Composed,
    Link,
    Bad,
}

/// What a frame shows besides the text.
#[derive(Clone, Default)]
pub struct Look<'a> {
    pub first: u64,
    pub count: usize,
    /// The part of long rows that is seen.
    pub clip: Option<(f32, f32)>,
    pub signs: bool,
    pub guides: bool,
    pub links: bool,
    pub same: bool,
    pub pairs: bool,
    /// Whether a part is coloured at all.
    pub plain: bool,
    pub found: &'a [Range<usize>],
    pub now: Option<Range<usize>>,
    /// Letters to be marked as wrong.
    pub bad: &'a [Range<usize>],
    pub tab: usize,
}

struct Out(Vec<u8>);
impl Out {
    fn u(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f(&mut self, v: f32) {
        self.u(v.to_bits());
    }
}

fn word_like(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// The word that is selected, when it is one whole word.
fn chosen_word(doc: &Doc, v: &View) -> Option<String> {
    let r = v.main_sel().range();
    if r.is_empty() || r.len() > 200 || v.sels.len() > 1 {
        return None;
    }
    let s = doc.text.slice(r.clone());
    (s.chars().all(|c| word_like(Some(c))) && !word_like(doc.text.char_before(r.start)) && !word_like(doc.text.char_at(r.end))).then(|| s.into_owned())
}

/// Addresses in a line.
pub fn links(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    for i in memchr::memmem::find_iter(text.as_bytes(), b"://") {
        let start = i - text[..i].bytes().rev().take_while(|b| b.is_ascii_alphanumeric()).count();
        if !matches!(&text[start..i], "http" | "https" | "ftp" | "file" | "ssh" | "git") {
            continue;
        }
        let mut depth = 0i32;
        let mut end = text.len();
        for (k, c) in text[i + 3..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' if depth == 0 => {
                    end = i + 3 + k;
                    break;
                }
                ')' => depth -= 1,
                c if c.is_whitespace() || "<>\"'`{}|\\^[]".contains(c) => {
                    end = i + 3 + k;
                    break;
                }
                _ => {}
            }
        }
        while end > i + 3 && text[..end].ends_with(['.', ',', ';', ':', '!', '?', '*']) {
            end -= 1;
        }
        if end > i + 3 && out.last().is_none_or(|l| l.end <= start) {
            out.push(start..end);
        }
    }
    out
}

/// `run` is the empty lines looked at last, and what they have: all of them the same.
fn guides(doc: &Doc, line: usize, text: &str, tab: usize, run: &mut (Range<usize>, usize)) -> usize {
    let level = |t: &str| indent(t, tab).div_ceil(tab);
    if !blank(text) {
        return level(text);
    }
    if run.0.contains(&line) {
        return run.1;
    }
    let near = |i: usize| Some(doc.line_text(i)).filter(|t| !blank(t)).map(|t| (i, level(&t)));
    let first = line.saturating_sub(100);
    let last = (line + 100).min(doc.text.lines());
    let (above, up) = (first..line).rev().find_map(near).unwrap_or((first, 0));
    let (below, down) = (line + 1..last).find_map(near).unwrap_or((last, 0));
    *run = (above.min(line)..below, if up > down { (down + 1).min(up) } else { down.min(up + 1) });
    run.1
}

pub fn frame(doc: &Doc, v: &mut View, look: &Look) -> Vec<u8> {
    let mut o = Out(Vec::with_capacity(look.count * 400 + 64));
    let main = v.main_sel();
    let row = v.row_of(doc, main.head, main.up);
    let caret_x = v.x_of(doc, &row, main.head);
    let (caret_row, caret_line) = (row.row, row.line);
    let shift = v.take_shift();
    o.u(0);
    for n in [v.total_rows() as u32, look.first as u32, doc.text.lines() as u32] {
        o.u(n);
    }
    o.f(v.widest);
    o.u(caret_row as u32);
    o.f(caret_x);
    match &shift {
        Shift::All => o.u(u32::MAX),
        Shift::Lines(l) => {
            o.u(l.len() as u32);
            for s in l {
                for n in [s.line, s.old, s.new] {
                    o.u(n as u32);
                }
            }
        }
    }
    let word = if look.same { chosen_word(doc, v) } else { None };
    let two = if look.pairs && v.sels.len() == 1 && main.is_caret() { pair::touched(doc, main.head) } else { None };
    let v = &*v;
    let m = &v.layout.metrics;
    let (mut rows, mut done) = (0u32, 0usize);
    // Parts of the line whose rows are being written.
    let mut parts = (usize::MAX, crate::lex::Parts::default());
    let mut addresses = vec![];
    let mut levels = 0;
    let mut ascii = false;
    let mut run = (0..0, 0);
    v.each_row(doc, look.first, |r, text| {
        if done >= look.count {
            return false;
        }
        done += 1;
        rows += 1;
        let s = r.line_start;
        if parts.0 != r.line {
            // Colours of a very long line are not worth the wait.
            parts = (r.line, if look.plain { Default::default() } else { doc.parts(r.line) });
            // Once for a line: it may be of megabytes, and all rows of it.
            ascii = text.is_ascii();
            addresses = if look.links { links(text) } else { vec![] };
            levels = if look.guides { guides(doc, r.line, text, look.tab, &mut run) } else { 0 };
        }
        let (a, b) = (r.start - s, r.end - s);
        let mut flags = 0;
        if v.is_folded(r.line) {
            flags |= FOLDED;
        }
        if r.sub == 0 {
            flags |= FIRST;
            if flags & FOLDED > 0 || fold::can(doc, r.line) {
                flags |= FOLDS;
            }
        }
        if r.is_last {
            flags |= LAST;
            let end = doc.text.trim_break(doc.text.line_full(r.line));
            let full = doc.text.line_full(r.line);
            if end < full.end {
                let e = crate::doc::Eol::of(&doc.text.slice(end..full.end)).map_or(1, |e| e as u32 + 1);
                flags |= e << 8;
            }
        }
        if r.line == caret_line {
            flags |= CURRENT;
        }

        // The part of the row that is seen, a bit more to each side.
        let (mut from, mut to) = (a, b);
        let mut from_x = r.indent;
        if let Some((x0, x1)) = look.clip
            && b - a > 256
        {
            let step = 1024.0;
            let (x0, x1) = (((x0 / step).floor() * step - 64.0).max(0.0), (x1 / step).ceil() * step + 64.0);
            from = m.at_x(text, a..b, x0 - r.indent);
            from_x = r.indent + m.x(text, a..b, from);
            to = m.at_x(text, a..b, x1 - r.indent);
        }

        // Pieces of one colour, with no tabs in them.
        let mut pieces: Vec<(f32, u32, u32, u32)> = vec![];
        let mut signs: Vec<(f32, u32)> = vec![];
        let mut utf16: Vec<u16> = Vec::with_capacity(to - from);
        let mut x = from_x;
        let mut span = parts.1.spans.partition_point(|p| p.end as usize <= from);
        let spans = &parts.1.spans;
        let mut open: Option<(f32, u32, u32, bool)> = None;
        let mut put = |c: char, i: usize, w: f32, x: &mut f32| {
            while span < spans.len() && spans[span].end as usize <= i {
                span += 1;
            }
            let kind = if span < spans.len() && spans[span].start as usize <= i { spans[span].kind } else { Kind::Plain } as u32;
            let start = utf16.len() as u32;
            utf16.extend_from_slice(c.encode_utf16(&mut [0; 2]));
            let w = if w < 0.0 { ((((*x - r.indent) / m.tab + 0.001).floor() + 1.0) * m.tab) - (*x - r.indent) } else { w };
            let gap = matches!(c, '\t' | ' ');
            if look.signs {
                let k = match c {
                    ' ' => 1,
                    '\t' => 2,
                    '\u{3000}' => 3,
                    '\u{A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}' => 4,
                    c if c.is_control() || matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF) => 5,
                    _ => 0,
                };
                if k > 0 {
                    signs.push((*x, k));
                }
            }
            // A space needs no drawing, only the tab breaks a piece.
            if c == '\t' || (gap && open.is_none()) {
                if let Some((px, ps, pk, plain)) = open.take() {
                    pieces.push((px, ps, start - ps, pk | (plain as u32) << 8));
                }
            } else {
                let plain = c.is_ascii();
                let whole = simple(c);
                match &mut open {
                    Some((_, _, k, p)) if (*k == kind || gap) && (*p == plain || (!plain && !whole)) => *p &= plain,
                    _ => {
                        if let Some((px, ps, pk, pp)) = open.take() {
                            pieces.push((px, ps, start - ps, pk | (pp as u32) << 8));
                        }
                        if !gap {
                            open = Some((*x, start, kind, plain));
                        }
                    }
                }
            }
            *x += w;
        };
        if from == 0 && to == text.len() || !ascii {
            // A very long line is measured by its rows, here as in `x`.
            m.each_in(text, if text.len() > LONG { a..b } else { 0..text.len() }, |i, c, w| {
                if i >= to {
                    return false;
                }
                if i >= from {
                    put(c, i, w, &mut x);
                }
                true
            });
        } else {
            m.each(&text[from..to], |i, c, w| {
                put(c, i + from, w, &mut x);
                true
            });
        }
        if let Some((px, ps, pk, plain)) = open.take() {
            pieces.push((px, ps, utf16.len() as u32 - ps, pk | (plain as u32) << 8));
        }
        let end_x = x;

        // Marks: places in the text to places in the row.
        let mut marks: Vec<(f32, f32, u32)> = vec![];
        let at = |p: usize| r.indent + m.x(text, a..b, p - s);
        let mut mark = |g: Range<usize>, k: Mark, tail: bool| {
            let (p, q) = (g.start.max(r.start), g.end.min(r.end));
            if p > q || (p == q && !tail) {
                return;
            }
            let (x0, mut x1) = (at(p), if q == r.end && to == b { end_x } else { at(q) });
            if tail {
                x1 += m.cell;
            }
            marks.push((x0, x1, k as u32));
        };
        let near = |list: &[Range<usize>]| {
            let i = list.partition_point(|g| g.end < r.start);
            let j = i + list[i..].partition_point(|g| g.start <= r.end);
            i..j
        };
        for g in &look.found[near(look.found)] {
            if look.now.as_ref() != Some(g) {
                mark(g.clone(), Mark::Found, false);
            }
        }
        if let Some(n) = &look.now {
            mark(n.clone(), Mark::Now, false);
        }
        for g in &look.bad[near(look.bad)] {
            mark(g.clone(), Mark::Bad, false);
        }
        if let Some(w) = &word {
            for i in memchr::memmem::find_iter(&text.as_bytes()[a..b], w.as_bytes()).take(500) {
                let g = a + i..a + i + w.len();
                if !word_like(text[..g.start].chars().next_back()) && !word_like(text[g.end..].chars().next()) && g.start + s != main.range().start {
                    mark(g.start + s..g.end + s, Mark::Same, false);
                }
            }
        }
        if let Some((p, q)) = two {
            mark(p..p + 1, Mark::Pair, false);
            mark(q..q + 1, Mark::Pair, false);
        }
        for g in &addresses {
            mark(g.start + s..g.end + s, Mark::Link, false);
        }
        if let Some(g) = &v.marked {
            mark(g.clone(), Mark::Composed, false);
        }
        let mut carets: Vec<f32> = vec![];
        let i = v.sels.partition_point(|g| g.range().end < r.start);
        for g in v.sels[i..].iter().take_while(|g| g.range().start <= r.end) {
            let q = g.range();
            if !q.is_empty() {
                // The end of the line is selected with it when more follows.
                mark(q.clone(), Mark::Selected, r.is_last && q.end > r.end && q.start <= r.end);
            }
            let mine = g.head >= r.start && (g.head < r.end || (g.head == r.end && (r.is_last || g.up))) && !(g.head == r.start && g.up && r.sub > 0);
            if mine {
                carets.push(at(g.head));
            }
        }

        let mut h = Fx::default();
        for c in &utf16 {
            h.write(&c.to_le_bytes());
        }
        for p in &pieces {
            for n in [p.0.to_bits(), p.1, p.2, p.3] {
                h.write(&n.to_le_bytes());
            }
        }
        for g in &signs {
            h.write(&(g.0.to_bits() ^ g.1).to_le_bytes());
        }
        h.write(&(flags & !(CURRENT | FOLDS)).to_le_bytes());
        let hash = h.finish();
        o.u(r.line as u32);
        o.u(r.sub as u32);
        o.u(flags);
        o.f(r.indent);
        o.u(hash as u32);
        o.u((hash >> 32) as u32);
        for n in [utf16.len(), pieces.len(), marks.len(), carets.len(), levels, signs.len()] {
            o.u(n as u32);
        }
        for p in pieces {
            o.f(p.0);
            o.u(p.1);
            o.u(p.2);
            o.u(p.3);
        }
        for k in marks {
            o.f(k.0);
            o.f(k.1);
            o.u(k.2);
        }
        carets.iter().for_each(|c| o.f(*c));
        (0..levels).for_each(|k| o.f(k as f32 * m.tab));
        for g in signs {
            o.f(g.0);
            o.u(g.1);
        }
        utf16.iter().for_each(|c| o.0.extend_from_slice(&c.to_le_bytes()));
        if utf16.len() % 2 == 1 {
            o.0.extend_from_slice(&[0, 0]);
        }
        // Where the text of the row ends, for the sign of a fold and of a line end.
        o.f(end_x);
        true
    });
    o.0[..4].copy_from_slice(&rows.to_le_bytes());
    o.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Sel;
    use crate::view::tests::view;

    /// Reads a frame back, the way the shell does.
    fn read(b: &[u8]) -> Vec<String> {
        let u = |i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        let f = |i: usize| f32::from_bits(u(i));
        let mut i = 8 + if u(7) == u32::MAX { 0 } else { u(7) as usize * 3 };
        let mut out = vec![];
        for _ in 0..u(0) {
            let mut s = format!("{}.{} {}", u(i), u(i + 1), u(i + 2));
            let n: Vec<usize> = (6..12).map(|k| u(i + k) as usize).collect();
            i += 12;
            let t = i + n[1] * 4 + n[2] * 3 + n[3] + n[4] + n[5] * 2;
            let text: Vec<u16> = b[t * 4..t * 4 + n[0] * 2].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            for _ in 0..n[1] {
                let (a, l) = (u(i + 1) as usize, u(i + 2) as usize);
                s += &format!(" {}@{}:{}{}", String::from_utf16_lossy(&text[a..a + l]), f(i), u(i + 3) & 255, if u(i + 3) >> 8 == 1 { "" } else { "~" });
                i += 4;
            }
            for _ in 0..n[2] {
                s += &format!(" [{}-{} {}]", f(i), f(i + 1), u(i + 2));
                i += 3;
            }
            for _ in 0..n[3] {
                s += &format!(" |{}", f(i));
                i += 1;
            }
            for _ in 0..n[4] {
                s += &format!(" !{}", f(i));
                i += 1;
            }
            for _ in 0..n[5] {
                s += &format!(" ·{}{}", f(i), u(i + 1));
                i += 2;
            }
            i += n[0].div_ceil(2) + 1;
            out.push(s);
        }
        assert_eq!(i * 4, b.len());
        out
    }

    #[test]
    fn rows() {
        let (d, mut v) = view("fn a(x) {\n\tb ё\n}", None);
        v.sels = vec![Sel::caret(9)];
        let look = Look { count: 10, tab: 4, guides: true, pairs: true, ..Look::default() };
        let b = frame(&d, &mut v, &look);
        let k = |k: Kind| k as u32;
        assert_eq!(
            read(&b),
            [
                format!("0.0 {} fn @0:{} a@30:{} (@40:{s} x@50:0 ) {{@60:{s} [80-90 4] |90", FIRST | LAST | FOLDS | CURRENT | 256, k(Kind::Keyword), k(Kind::Function), s = k(Kind::Sign)),
                format!("1.0 {} b @40:0 ё@60:0~ !0", FIRST | LAST | 256),
                format!("2.0 {} }}@0:{} [0-10 4]", FIRST | LAST, k(Kind::Sign)),
            ]
        );
    }

    /// What stands in a row of a very long line is where the caret would be, whatever its letters.
    #[test]
    fn long_line_of_any_letters() {
        for word in ["ab ", "аб ", "a\u{301}b\t"] {
            let (d, mut v) = view(&word.repeat(4000), Some(200.0));
            let all = v.total_rows();
            assert!(all > 100, "{all}");
            for first in [0, all / 2, all - 3] {
                let b = frame(&d, &mut v, &Look { first, count: 3, tab: 4, ..Look::default() });
                let rows = read(&b);
                assert_eq!(rows.len(), 3);
                for (k, s) in rows.iter().enumerate() {
                    let row = v.row_at(&d, first + k as u64);
                    let line = d.text.slice(row.start..row.end);
                    // `letters@x:kind letters@x:kind |caret`
                    let parts: Vec<&str> = s.splitn(3, ' ').nth(2).unwrap().split('@').collect();
                    let shown = parts[0].to_string() + &parts[1..parts.len() - 1].iter().map(|p| p.split_once(' ').unwrap().1).collect::<String>();
                    assert_eq!(shown.replace(' ', ""), line.replace([' ', '\t'], ""), "{word:?} {first} {s}");
                    let start = parts[1].split(':').next().unwrap().parse::<f32>().unwrap();
                    assert_eq!(start, v.x_of(&d, &row, row.start), "{word:?} {first} {s}");
                }
            }
        }
    }

    #[test]
    fn marks() {
        let (d, mut v) = view("one two one\nones", Some(80.0));
        v.sels = vec![Sel::new(0, 3)];
        let found = [4..7, 12..13];
        let b = frame(&d, &mut v, &Look { count: 10, same: true, tab: 4, found: &found, now: Some(12..13), ..Look::default() });
        let r = read(&b);
        assert!(r[0].ends_with("[40-70 1] [0-30 0] |30"), "{r:?}");
        assert!(r[1].ends_with("[0-30 3]"), "{r:?}");
        assert!(r[2].ends_with("[0-10 2]"), "{r:?}");
        v.sels = vec![Sel::new(9, 13)];
        let b = frame(&d, &mut v, &Look { count: 10, tab: 4, ..Look::default() });
        assert!(read(&b)[1].ends_with("[10-40 0]"), "{:?}", read(&b));
        assert_eq!(links("see (https://a.b/c_(d)). http://x!"), [5..22, 25..33]);
    }

    #[test]
    fn empty_lines_have_the_guides_of_what_is_around() {
        let (d, _) = view("a {\n\n\tb {\n\n\n\t\tc\n\n\t}\n}\n\n", None);
        let mut run = (0..0, 0);
        let all: Vec<usize> = (0..d.text.lines()).map(|i| guides(&d, i, &d.line_text(i), 4, &mut run)).collect();
        let alone: Vec<usize> = (0..d.text.lines()).map(|i| guides(&d, i, &d.line_text(i), 4, &mut (0..0, 0))).collect();
        assert_eq!(all, alone);
        assert_eq!(all, [0, 1, 1, 2, 2, 2, 2, 1, 0, 0, 0]);
    }

    #[test]
    fn long_rows_are_cut() {
        let (d, mut v) = view(&"abcdefghi ".repeat(100_000), None);
        let t = std::time::Instant::now();
        let b = frame(&d, &mut v, &Look { count: 10, tab: 4, clip: Some((500_000.0, 501_000.0)), ..Look::default() });
        assert!(b.len() < 40_000, "{}", b.len());
        assert!(t.elapsed().as_millis() < 100, "{:?}", t.elapsed());
        assert!(read(&b)[0].contains("@499"));
    }
}
