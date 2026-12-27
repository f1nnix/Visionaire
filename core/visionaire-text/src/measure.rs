//! How wide letters are, and where a long line is broken into rows.
//!
//! The shell knows the font. It is asked once for the widths of 256 letters
//! at a time; a line of simple letters is then measured by adding numbers.
//! Only a line with letters that change each other (Arabic, Hindi, emoji of
//! several signs) is given to the shell whole.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock};

pub trait Measure: Send + Sync {
    /// The widths of the letters `page * 256 ..`.
    fn page(&self, page: u32) -> Vec<f32>;
    /// The width of each UTF-16 unit of a line; of those that make one
    /// letter only the first has a width.
    fn shape(&self, line: &str) -> Vec<f32>;
}

/// One width for every letter and two for the East Asian ones: for tests,
/// and until the shell gives a font.
pub struct Fixed(pub f32);
impl Measure for Fixed {
    fn page(&self, page: u32) -> Vec<f32> {
        let wide = |c: u32| (0x2E80..0xD7A4).contains(&c) || (0xFF00..0xFF61).contains(&c);
        (0..256).map(|i| if wide(page * 256 + i) { self.0 * 2.0 } else { self.0 }).collect()
    }
    fn shape(&self, line: &str) -> Vec<f32> {
        let mut out = Vec::new();
        for g in unicode_segmentation::UnicodeSegmentation::graphemes(line, true) {
            let n = g.encode_utf16().count();
            out.push(if n > 1 { self.0 * 2.0 } else { self.0 });
            out.extend(std::iter::repeat_n(0.0, n - 1));
        }
        out
    }
}

/// Letters that stand for themselves whatever is next to them.
#[allow(non_contiguous_range_endpoints)]
pub fn simple(c: char) -> bool {
    let c = c as u32;
    matches!(c,
        0..=0x2FF | 0x370..0x483 | 0x48A..0x591 | 0x10A0..0x1100 | 0x1E00..0x200B | 0x2010..0x2028 | 0x202F..0x2060 | 0x2070..0x20D0
        | 0x2100..0x3000 | 0x3001..0x302A | 0x3030..0x3099 | 0x309B..0xA000 | 0xA960..0xA980 | 0xAC00..0xD7A4 | 0xE000..0xFB00 | 0xFF00..=0xFFF8)
}

pub struct Metrics {
    measure: Arc<dyn Measure>,
    pages: Vec<OnceLock<Box<[f32]>>>,
    shaped: Mutex<HashMap<Box<str>, Arc<[f32]>>>,
    /// The width of a space, and of all of ASCII if they are one.
    pub cell: f32,
    pub mono: bool,
    /// The width of a tab.
    pub tab: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Breaks {
    /// Where rows after the first one start, in bytes of the line.
    pub at: Vec<u32>,
    /// How far those rows are moved to the right.
    pub indent: f32,
}

/// A line longer than this is measured in parts.
pub const LONG: usize = 4096;

impl Metrics {
    pub fn new(measure: Arc<dyn Measure>, tab_width: usize) -> Metrics {
        let pages: Vec<OnceLock<Box<[f32]>>> = (0..256).map(|_| OnceLock::new()).collect();
        let mut m = Metrics { measure, pages, shaped: Mutex::default(), cell: 0.0, mono: false, tab: 0.0 };
        m.cell = m.width(' ');
        m.mono = (0x21..0x7F).all(|c| (m.width(c as u8 as char) - m.cell).abs() < 0.01);
        m.tab = m.cell * tab_width.max(1) as f32;
        m
    }

    /// The same font with another width of tabs.
    pub fn with_tab(&self, tab_width: usize) -> Metrics {
        Metrics::new(self.measure.clone(), tab_width)
    }

    pub fn width(&self, c: char) -> f32 {
        let c = c as u32;
        if c > 0xFFFF {
            return self.cell * 2.0;
        }
        self.pages[(c >> 8) as usize].get_or_init(|| self.measure.page(c >> 8).into())[(c & 0xFF) as usize]
    }

    fn shaped(&self, line: &str) -> Arc<[f32]> {
        let mut all = self.shaped.lock().unwrap();
        if let Some(s) = all.get(line) {
            return s.clone();
        }
        if all.len() > 4000 {
            all.clear();
        }
        let s: Arc<[f32]> = self.measure.shape(line).into();
        all.insert(line.into(), s.clone());
        s
    }

    /// Every letter of a line: where it is, itself, how wide. A tab's width
    /// depends on its place, so it is given as negative.
    pub fn each(&self, line: &str, mut f: impl FnMut(usize, char, f32) -> bool) {
        if line.is_ascii() || line.chars().all(simple) {
            for (i, c) in line.char_indices() {
                if !f(i, c, if c == '\t' { -1.0 } else { self.width(c) }) {
                    return;
                }
            }
            return;
        }
        let widths = self.shaped(line);
        let mut u = 0;
        for (i, c) in line.char_indices() {
            let w: f32 = (0..c.len_utf16()).map(|k| widths.get(u + k).copied().unwrap_or(0.0)).sum();
            u += c.len_utf16();
            if !f(i, c, if c == '\t' { -1.0 } else { w }) {
                return;
            }
        }
    }

    fn tab_from(&self, x: f32) -> f32 {
        // The same rule the text system has: the next stop after `x`.
        ((x / self.tab + 0.001).floor() + 1.0) * self.tab - x
    }

    fn even(&self, line: &str) -> bool {
        self.mono && line.is_ascii() && memchr::memchr(b'\t', line.as_bytes()).is_none()
    }

    /// The width of a row's part up to byte `to`; both are places in `line`.
    pub fn x(&self, line: &str, row: Range<usize>, to: usize) -> f32 {
        let part = &line[row.start..to.clamp(row.start, row.end)];
        if self.even(part) {
            return part.len() as f32 * self.cell;
        }
        let mut x = 0.0;
        self.each_in(line, row, |i, _, w| {
            if i >= to {
                return false;
            }
            x += if w < 0.0 { self.tab_from(x) } else { w };
            true
        });
        x
    }

    pub fn each_in(&self, line: &str, row: Range<usize>, mut f: impl FnMut(usize, char, f32) -> bool) {
        // Shaping needs the whole line; adding up doesn't, and a very long
        // line is shaped by its rows.
        let part = &line[row.clone()];
        if line.len() > LONG || (row.start > 0 && part.chars().all(simple)) {
            self.each_part(part, 0, |i, c, w| f(i + row.start, c, w));
        } else {
            self.each(line, |i, c, w| i < row.start || f(i, c, w));
        }
    }

    /// Letters from `from` on; a very long line isn't looked through to its end.
    fn each_part(&self, line: &str, from: usize, mut f: impl FnMut(usize, char, f32) -> bool) {
        if line.len() <= LONG {
            return self.each(line, |i, c, w| i < from || f(i, c, w));
        }
        let (mut at, mut goes) = (from, true);
        while at < line.len() && goes {
            let mut to = (at + LONG).min(line.len());
            while !line.is_char_boundary(to) {
                to -= 1;
            }
            self.each(&line[at..to], |i, c, w| {
                goes = f(i + at, c, w);
                goes
            });
            at = to;
        }
    }

    /// The place in a row that is nearest to `x`.
    pub fn at_x(&self, line: &str, row: Range<usize>, x: f32) -> usize {
        if x <= 0.0 {
            return row.start;
        }
        let part = &line[row.clone()];
        if self.even(part) {
            return row.start + ((x / self.cell).round() as usize).min(part.len());
        }
        let (mut at, mut sum, end) = (row.end, 0.0, row.end);
        self.each_in(line, row, |i, _, w| {
            if i >= end {
                return false;
            }
            let w = if w < 0.0 { self.tab_from(sum) } else { w };
            if w > 0.0 && x < sum + w / 2.0 {
                at = i;
                return false;
            }
            sum += w;
            true
        });
        at
    }

    /// Breaks a line into rows no wider than `width`: after a space where
    /// there is one, anywhere where there is none. Spaces at a row's end may
    /// stand out of it. `hang` more spaces move the rows after the first.
    pub fn breaks(&self, line: &str, width: f32, hang: f32) -> Breaks {
        self.breaks_again(line, width, hang, &Breaks::default(), 0, (usize::MAX, 0))
    }

    /// The same for a line that was broken before and then edited: `same`
    /// bytes at its start are as they were, and from `tail.0` on it goes on as
    /// it did from `tail.1` on. Only the rows near the edit are measured.
    pub fn breaks_again(&self, line: &str, width: f32, hang: f32, old: &Breaks, same: usize, tail: (usize, usize)) -> Breaks {
        let mut out = Breaks::default();
        if self.fits(line, width) {
            return out;
        }
        let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
        let indent = self.x(line, 0..line.len(), lead) + hang * self.cell;
        out.indent = if indent > width * 0.6 { 0.0 } else { indent };
        let slack = width + 0.01;
        let known = !old.at.is_empty() && old.indent == out.indent;
        // The row before the edited one may take a word back, and the first
        // is wider than the others, so what it gave may take several.
        let whole = if known && same > lead { old.at.partition_point(|s| *s as usize <= same) } else { 0 };
        let keep = if whole < 5 { 0 } else { whole - 2 };
        out.at.extend_from_slice(&old.at[..keep]);
        let from = out.at.last().map_or(0, |s| *s as usize);
        // Where the old rows go on from here.
        let goes_on = |start: usize| if known && start >= tail.0 { old.at.binary_search(&((start - tail.0 + tail.1) as u32)).ok() } else { None };
        let mut rest = None;
        if self.mono && line.as_bytes()[from..].iter().fold(true, |all, b| all & (0x20..0x7F).contains(b)) {
            let at = &mut out.at;
            self.by_columns(line.as_bytes(), from, lead, slack, out.indent, |start| {
                at.push(start as u32);
                rest = goes_on(start).map(|k| k + 1);
                rest.is_none()
            });
            if let Some(k) = rest {
                out.at.extend(old.at[k..].iter().map(|s| (*s as usize - tail.1 + tail.0) as u32));
            }
            return out;
        }
        let mut from = from;
        loop {
            let (mut x, mut start) = (if from == 0 { 0.0f32 } else { out.indent }, from);
            // The last place to break at, and the width up to it.
            let (mut place, mut place_x) = (0, 0.0f32);
            let mut prev = line[..from].chars().next_back().unwrap_or(' ');
            // A word taken to the next row may be too wide for it, as that one is moved in.
            let mut again = false;
            self.each_part(line, from, |i, c, w| {
                if breaks_between(prev, c) {
                    (place, place_x) = (i, x);
                }
                let space = c == ' ' || c == '\t';
                let mut own = if w < 0.0 { self.tab_from(x) } else { w };
                if !space && own > 0.0 && x + own > slack && i > start {
                    if place > start && place > lead {
                        x = out.indent + (x - place_x);
                        start = place;
                    } else {
                        x = out.indent;
                        start = i;
                    }
                    out.at.push(start as u32);
                    rest = goes_on(start).map(|k| k + 1);
                    again = x + own > slack && i > start;
                    if rest.is_some() || again {
                        from = start;
                        return false;
                    }
                    if w < 0.0 {
                        own = self.tab_from(x);
                    }
                }
                x += own;
                prev = c;
                true
            });
            if !again || rest.is_some() {
                break;
            }
        }
        if let Some(k) = rest {
            out.at.extend(old.at[k..].iter().map(|s| (*s as usize - tail.1 + tail.0) as u32));
        }
        out
    }

    /// The same where all letters are of one width: goes from row to row and
    /// looks only at their ends.
    fn by_columns(&self, line: &[u8], from: usize, lead: usize, slack: f32, indent: f32, mut row: impl FnMut(usize) -> bool) {
        let fit = |indent: f32| (((slack - indent) / self.cell) as usize).max(1);
        let mut start = from;
        // The letter that stands out.
        let mut out = start + fit(if from == 0 { 0.0 } else { indent });
        let fit = fit(indent);
        loop {
            while line.get(out) == Some(&b' ') {
                out += 1;
            }
            if out >= line.len() {
                return;
            }
            let place = (start.max(lead) + 1..=out).rev().find(|i| breaks_between(line[i - 1] as char, line[*i] as char));
            start = place.unwrap_or(out);
            if !row(start) {
                return;
            }
            out = start + fit;
        }
    }

    fn fits(&self, line: &str, width: f32) -> bool {
        if self.mono && line.len() as f32 * self.cell <= width && line.is_ascii() {
            return memchr::memchr(b'\t', line.as_bytes()).is_none() || self.x(line, 0..line.len(), line.len()) <= width;
        }
        // Wide enough even if every byte was the widest letter.
        false
    }

    pub fn rows(&self, line: &str, width: f32, hang: f32) -> u32 {
        if self.fits(line, width) { 1 } else { self.breaks(line, width, hang).at.len() as u32 + 1 }
    }
}

fn east(c: char) -> bool {
    matches!(c as u32, 0x3040..0x3100 | 0x3400..0xA000 | 0xAC00..0xD7A4 | 0x20000..0x32000)
}

fn breaks_between(a: char, b: char) -> bool {
    let space = |c| c == ' ' || c == '\t';
    if space(b) {
        return false;
    }
    if space(a) {
        return true;
    }
    if matches!(a, '-' | '/' | ',' | ';' | '|' | '&' | '?') {
        return b.is_alphanumeric() || b == '"' || b == '{' || b == '[';
    }
    // No row starts with what closes or ends.
    (east(a) || east(b)) && !matches!(b, '、' | '。' | '」' | '』' | '）' | '，' | '．' | '！' | '？' | 'ー' | ')' | ']' | '}' | ',' | '.' | '!' | '?' | ':' | ';')
        && !matches!(a, '「' | '『' | '（' | '(' | '[' | '{')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m() -> Metrics {
        Metrics::new(Arc::new(Fixed(10.0)), 4)
    }

    fn rows(line: &str, width: f32, hang: f32) -> Vec<String> {
        let b = m().breaks(line, width, hang);
        let mut at = 0;
        let mut out = vec![];
        for e in b.at.iter().map(|x| *x as usize).chain([line.len()]) {
            out.push(line[at..e].to_owned());
            at = e;
        }
        out
    }

    #[test]
    fn lines_are_broken_after_spaces() {
        assert_eq!(rows("one two three", 80.0, 0.0), ["one two ", "three"]);
        assert_eq!(rows("one two three", 70.0, 0.0), ["one two ", "three"]);
        assert_eq!(rows("abcdefghij", 40.0, 0.0), ["abcd", "efgh", "ij"]);
        assert_eq!(rows("ab cdefghij", 50.0, 0.0), ["ab ", "cdefg", "hij"]);
        assert_eq!(rows("  ab cd ef", 70.0, 0.0), ["  ab cd ", "ef"]);
        assert_eq!(m().breaks("  ab cd ef", 70.0, 1.0).indent, 30.0);
        assert_eq!(rows("日本語、の文", 50.0, 0.0), ["日本", "語、", "の文"]);
        assert_eq!(rows("привет мир", 60.0, 0.0), ["привет ", "мир"]);
        assert_eq!(rows("", 60.0, 0.0), [""]);
    }

    /// Going by columns gives what going letter by letter does, also after an edit.
    #[test]
    fn columns_and_letters_agree() {
        let (fast, mut slow) = (m(), m());
        assert!(fast.mono);
        slow.mono = false;
        let mut seed = 7u64;
        let mut dice = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        // A line in one row has no indent that matters.
        let same = |a: &Breaks, b: &Breaks| a.at == b.at && (a.at.is_empty() || a.indent == b.indent);
        for _ in 0..20_000 {
            let letters = [&b"ab  "[..], b"abc,-/;{\"[}) ", b"abcdefghijklmnop "][dice(3)];
            let mut line: String = " ".repeat(dice(6));
            line.extend((0..dice(120)).map(|_| letters[dice(letters.len())] as char));
            let (width, hang) = (dice(200) as f32 + 5.0, dice(5) as f32);
            let old = fast.breaks(&line, width, hang);
            assert!(same(&old, &slow.breaks(&line, width, hang)), "{line:?} {width} {hang}");
            let (at, new) = (dice(line.len() + 1), &"x, yz"[..dice(6)]);
            let gone = dice((line.len() - at).min(4) + 1);
            let after = format!("{}{new}{}", &line[..at], &line[at + gone..]);
            let again = fast.breaks_again(&after, width, hang, &old, at, (at + new.len(), at + gone));
            assert!(same(&slow.breaks_again(&after, width, hang, &old, at, (at + new.len(), at + gone)), &again), "{line:?} {after:?} {width} {hang}");
            assert!(same(&again, &slow.breaks(&after, width, hang)), "{line:?} {after:?} {width} {hang}");
        }
    }

    /// Breaking again after an edit gives what breaking from the start does, for any letters.
    #[test]
    fn edits_and_starts_agree() {
        let m = m();
        let mut seed = 11u64;
        let mut dice = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let all: Vec<char> = "ab ы,日本、\t(я) -".chars().collect();
        for _ in 0..20_000 {
            let line: Vec<char> = (0..dice(120)).map(|_| all[dice(all.len())]).collect();
            let (at, gone) = (dice(line.len() + 1), dice(3));
            let gone = gone.min(line.len() - at);
            let new: String = (0..dice(4)).map(|_| all[dice(all.len())]).collect();
            let text = |c: &[char]| c.iter().collect::<String>();
            let (head, cut, tail) = (text(&line[..at]), text(&line[at..at + gone]), text(&line[at + gone..]));
            let (before, after) = (format!("{head}{cut}{tail}"), format!("{head}{new}{tail}"));
            let (width, hang) = (dice(200) as f32 + 5.0, dice(5) as f32);
            let again = m.breaks_again(&after, width, hang, &m.breaks(&before, width, hang), head.len(), (head.len() + new.len(), head.len() + cut.len()));
            assert_eq!(again.at, m.breaks(&after, width, hang).at, "{before:?} {after:?} {width} {hang}");
        }
    }

    #[test]
    fn places_and_widths_agree() {
        let m = m();
        let line = "a\tb日本 👩‍👧x";
        for (i, _) in line.char_indices() {
            let x = m.x(line, 0..line.len(), i);
            let back = m.at_x(line, 0..line.len(), x);
            assert_eq!(m.x(line, 0..line.len(), back), x, "{i}");
        }
        assert_eq!(m.x(line, 0..line.len(), 2), 40.0);
        assert_eq!(m.at_x(line, 0..line.len(), 1000.0), line.len());
        assert_eq!(m.at_x("abcdef", 2..5, 14.0), 3);
        assert_eq!(m.at_x("abcdef", 2..5, 99.0), 5);
    }
}
