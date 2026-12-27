//! Smaller things: counting, completing words, snippets, colours, line ends.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use unicode_segmentation::UnicodeSegmentation;

use crate::doc::{Change, Eol};
use crate::lang::Lang;
use crate::rope::{self, Rope};

// ----- counting --------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub letters: usize,
    pub words: usize,
    pub lines: usize,
}

/// What a letter is when they are counted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CountBy {
    /// 0 letters as they are seen, 1 signs of Unicode, 2 UTF-16, 3 UTF-8.
    pub unit: u8,
    pub no_breaks: bool,
    pub no_spaces: bool,
    /// Several spaces in a row are one.
    pub one_space: bool,
}

pub fn letters(s: &str) -> usize {
    if s.is_ascii() { s.len() - memchr::memmem::find_iter(s.as_bytes(), b"\r\n").count() } else { s.graphemes(true).count() }
}

pub fn words(s: &str) -> usize {
    if !s.is_ascii() {
        return s.unicode_words().count();
    }
    let mut n = 0;
    let mut inside = false;
    for b in s.bytes() {
        let w = b.is_ascii_alphanumeric() || b == b'_' || (inside && b == b'\'');
        n += (w && !inside) as usize;
        inside = w;
    }
    n
}

pub fn count(text: &Rope, within: Range<usize>, stop: &AtomicBool) -> Counts {
    let mut c = Counts::default();
    let first = text.line_of(within.start);
    text.each_line(first, |i, l| {
        if i % 1024 == 0 && stop.load(Ordering::Relaxed) {
            return false;
        }
        let full = text_line(text, i, l, &within, first);
        c.letters += letters(full.0);
        c.words += words(full.0);
        c.lines += 1;
        if full.1 {
            c.letters += 1;
            true
        } else {
            false
        }
    });
    if within.is_empty() {
        c.lines = 0;
    } else if within.end < text.len() || within.start > 0 {
        // A selection up to a line's start doesn't take that line.
        c.lines -= (c.lines > 1 && text.line_start(text.line_of(within.end)) == within.end) as usize;
    }
    c
}

/// The part of a line inside of a range, and whether its end is in it too.
fn text_line<'a>(text: &Rope, i: usize, l: &'a str, within: &Range<usize>, first: usize) -> (&'a str, bool) {
    // Only the ends of the range need places looked up.
    let whole = within.start == 0 && within.end == text.len();
    if whole {
        return (l, i + 1 < text.lines());
    }
    let start = text.line_start(i);
    let a = if i == first { within.start - start } else { 0 };
    let b = (within.end - start).min(l.len());
    (&l[a.min(b)..b], within.end > start + l.len())
}

pub fn count_by(s: &str, by: CountBy) -> usize {
    let mut t = std::borrow::Cow::Borrowed(s);
    if by.no_breaks {
        t = t.replace(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'], "").into();
    }
    if by.no_spaces {
        t = t.chars().filter(|c| !c.is_whitespace() || matches!(c, '\n' | '\r')).collect::<String>().into();
    } else if by.one_space {
        let mut last = false;
        t = t
            .chars()
            .filter(|c| {
                let s = c.is_whitespace();
                let keep = !(s && last);
                last = s;
                keep
            })
            .collect::<String>()
            .into();
    }
    match by.unit {
        0 => letters(&t),
        1 => t.chars().count(),
        2 => rope::len16(&t),
        _ => t.len(),
    }
}

// ----- line ends --------------------------------------------------------------

/// How many lines end with what: the most usual one is the file's own.
pub fn eols(text: &Rope) -> [usize; 6] {
    let mut n = [0; 6];
    for p in text.bytes(0..text.len()) {
        let mut at = 0;
        while let Some((i, end)) = rope::next_break(p, at) {
            let s = std::str::from_utf8(&p[i..end]).unwrap_or("\n");
            n[Eol::of(s).unwrap_or_default() as usize] += 1;
            at = end;
        }
    }
    n
}

pub fn eol_of(text: &Rope) -> Option<Eol> {
    let n = eols(text);
    let best = (0..6).max_by_key(|i| (n[*i], std::cmp::Reverse(*i)))?;
    (n[best] > 0).then_some(Eol::ALL[best])
}

/// Lines that end otherwise than the file does.
pub fn other_eols(text: &Rope, eol: Eol, most: usize) -> Vec<(usize, Eol)> {
    let mut out = vec![];
    if eols(text).iter().enumerate().all(|(i, n)| *n == 0 || i == eol as usize) {
        return out;
    }
    let mut at = 0;
    for p in text.bytes(0..text.len()) {
        let mut k = 0;
        while let Some((i, end)) = rope::next_break(p, k) {
            let e = Eol::of(std::str::from_utf8(&p[i..end]).unwrap_or("\n")).unwrap_or_default();
            if e != eol {
                out.push((at + i, e));
                if out.len() >= most {
                    return out;
                }
            }
            k = end;
        }
        at += p.len();
    }
    out
}

pub fn convert_eols(text: &Rope, eol: Eol) -> Vec<Change> {
    other_eols(text, eol, usize::MAX).into_iter().map(|(at, e)| Change::new(at..at + e.text().len(), eol.text())).collect()
}

pub fn with_eol(s: &str, eol: Eol) -> String {
    let b = s.as_bytes();
    let (mut out, mut at) = (String::with_capacity(s.len()), 0);
    while let Some((i, end)) = rope::next_break(b, at) {
        out.push_str(&s[at..i]);
        out.push_str(eol.text());
        at = end;
    }
    out.push_str(&s[at..]);
    out
}

// ----- completing -------------------------------------------------------------

/// Words that may come after what is typed: those near the caret first.
pub fn complete(text: &Rope, lang: &Lang, at: usize, from_text: bool, from_lang: bool) -> (Range<usize>, Vec<String>) {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let line = text.line_start(text.line_of(at));
    let near = text.slice(text.clamp(at.saturating_sub(200)).max(line)..at);
    let len: usize = near.chars().rev().take_while(|c| word(*c)).map(|c| c.len_utf8()).sum();
    let start = at - len;
    let typed = near[near.len() - len..].to_string();
    if typed.is_empty() {
        return (at..at, vec![]);
    }
    let low = typed.to_lowercase();
    let mut best: HashMap<String, usize> = HashMap::new();
    if from_text {
        let from = text.clamp(at.saturating_sub(1 << 20));
        let to = text.clamp((at + (1 << 20)).min(text.len()));
        let part = text.slice(from..to);
        for w in part.split(|c: char| !word(c)) {
            let start = from + w.as_ptr() as usize - part.as_ptr() as usize;
            let end = start + w.len();
            if w.len() > typed.len() && w.len() < 80 && w.to_lowercase().starts_with(&low) && !(start <= at && end >= at) {
                let far = end.abs_diff(at);
                best.entry(w.into()).and_modify(|d| *d = (*d).min(far)).or_insert(far);
            }
        }
    }
    let mut out: Vec<(bool, usize, String)> = best.into_iter().map(|(w, d)| (!w.starts_with(&typed), d, w)).collect();
    if from_lang {
        let own = lang.file.words.values().flatten().chain(&lang.file.complete);
        for w in own {
            if w.len() > typed.len() && w.to_lowercase().starts_with(&low) && !out.iter().any(|o| o.2 == *w) {
                out.push((!w.starts_with(&typed), usize::MAX - 1000 + w.len().min(900), w.clone()));
            }
        }
    }
    out.sort();
    out.truncate(200);
    (start..at, out.into_iter().map(|o| o.2).collect())
}

// ----- snippets ---------------------------------------------------------------

/// Fills `<<<NAME>>>` in. Gives the text and where the carets go.
pub fn snippet(form: &str, selected: &str, lead: &str, eol: Eol, more: &[(&str, String)]) -> (String, Vec<usize>) {
    let mut t = form.replace("<<<SELECTION>>>", selected);
    for (k, v) in more {
        t = t.replace(&format!("<<<{k}>>>"), v);
    }
    // Lines after the first start where this one does.
    t = with_eol(&t, Eol::Lf).replace('\n', &format!("{}{lead}", eol.text()));
    let mut out = String::new();
    let mut carets = vec![];
    for (i, p) in t.split("<<<CURSOR>>>").enumerate() {
        if i > 0 {
            carets.push(out.len());
        }
        out.push_str(p);
    }
    if carets.is_empty() {
        carets.push(out.len());
    }
    (out, carets)
}

// ----- colours ----------------------------------------------------------------

/// Red, green, blue and how solid, each from 0 to 1.
pub type Rgba = [f64; 4];

pub fn color(s: &str) -> Option<Rgba> {
    let s = s.trim().to_lowercase();
    let hex = s.strip_prefix('#').unwrap_or(&s);
    if hex.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(hex.len(), 3 | 4 | 6 | 8) {
        let v = |i: usize| -> f64 {
            let t = if hex.len() < 5 { hex[i..i + 1].repeat(2) } else { hex[i * 2..i * 2 + 2].to_string() };
            u8::from_str_radix(&t, 16).unwrap_or(0) as f64 / 255.0
        };
        return Some([v(0), v(1), v(2), if hex.len().is_multiple_of(4) { v(3) } else { 1.0 }]);
    }
    let (name, rest) = s.split_once('(')?;
    let v: Vec<&str> = rest.trim_end_matches([')', ';']).split([',', '/', ' ']).filter(|x| !x.is_empty()).collect();
    let n = |i: usize, whole: f64| -> Option<f64> {
        let t = v.get(i)?;
        Some(match t.strip_suffix('%') {
            Some(p) => p.parse::<f64>().ok()? / 100.0,
            None => t.trim_end_matches("deg").parse::<f64>().ok()? / whole,
        })
    };
    let a = if v.len() > 3 { n(3, 1.0)? } else { 1.0 };
    Some(match name.trim_end_matches('a') {
        "rgb" => [n(0, 255.0)?, n(1, 255.0)?, n(2, 255.0)?, a],
        "hsl" => {
            let (h, s, l) = (n(0, 360.0)?, n(1, 100.0)?, n(2, 100.0)?);
            let c = |k: f64| {
                let k = (k + h * 12.0).rem_euclid(12.0);
                l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
            };
            [c(0.0), c(8.0), c(4.0), a]
        }
        _ => return None,
    })
}

pub fn color_text(c: Rgba, form: &str) -> String {
    let b = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, l) = (b(c[0]), b(c[1]), b(c[2]));
    let a = (c[3] * 100.0).round() / 100.0;
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let (d, mid) = (hi - lo, (hi + lo) / 2.0);
    let hue = if d == 0.0 {
        0.0
    } else if hi == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if hi == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    } * 60.0;
    let sat = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * mid - 1.0).abs()) };
    let hsl = format!("{}, {}%, {}%", hue.round(), (sat * 100.0).round(), (mid * 100.0).round());
    match form {
        "hexa" => format!("#{r:02x}{g:02x}{l:02x}{:02x}", b(c[3])),
        "rgb" => format!("rgb({r}, {g}, {l})"),
        "rgba" => format!("rgba({r}, {g}, {l}, {a})"),
        "hsl" => format!("hsl({hsl})"),
        "hsla" => format!("hsla({hsl}, {a})"),
        _ => format!("#{r:02x}{g:02x}{l:02x}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang;

    #[test]
    fn counted() {
        let go = AtomicBool::new(false);
        let t = Rope::new("one two\r\nё three\n\nx");
        let c = count(&t, 0..t.len(), &go);
        assert_eq!(c, Counts { letters: 18, words: 5, lines: 4 });
        assert_eq!(count(&t, 4..9, &go), Counts { letters: 4, words: 1, lines: 1 });
        assert_eq!(count(&t, 4..13, &go), Counts { letters: 7, words: 3, lines: 2 });
        let by = |unit, no_breaks, no_spaces, one_space| count_by("a  b\n👩‍👧", CountBy { unit, no_breaks, no_spaces, one_space });
        assert_eq!((by(0, false, false, false), by(1, false, false, false), by(2, false, false, false)), (6, 8, 10));
        assert_eq!((by(0, true, false, false), by(0, true, true, false), by(0, true, false, true)), (5, 3, 4));
    }

    #[test]
    fn line_ends() {
        let t = Rope::new("a\r\nb\nc\r\nd\r");
        assert_eq!(eols(&t), [1, 2, 1, 0, 0, 0]);
        assert_eq!(eol_of(&t), Some(Eol::Crlf));
        assert_eq!(other_eols(&t, Eol::Crlf, 9), [(4, Eol::Lf), (9, Eol::Cr)]);
        assert_eq!(with_eol("a\r\nb\rc\n", Eol::Lf), "a\nb\nc\n");
        assert_eq!(eol_of(&Rope::new("a")), None);
    }

    #[test]
    fn completed() {
        let l = lang::get(lang::by_name("Rust").unwrap());
        let t = Rope::new("value valid vast\nva val valve");
        let (r, w) = complete(&t, &l, 19, true, false);
        assert_eq!((r, w), (17..19, ["vast", "val", "valid", "valve", "value"].map(String::from).to_vec()));
        assert!(complete(&Rope::new("stru"), &l, 4, true, true).1.contains(&"struct".into()));
        assert!(complete(&t, &l, 16, true, true).1.is_empty());
    }

    #[test]
    fn snippets_and_colours() {
        let (t, c) = snippet("if <<<CURSOR>>> {\n    <<<SELECTION>>>\n}", "x", "  ", Eol::Lf, &[]);
        assert_eq!((t.as_str(), c), ("if  {\n      x\n  }", vec![3]));
        for s in ["#ff8000", "rgb(255, 128, 0)", "hsl(30, 100%, 50%)"] {
            assert_eq!(color_text(color(s).unwrap(), "hex"), "#ff8000", "{s}");
        }
        assert_eq!(color_text(color("#ff8000").unwrap(), "hsl"), "hsl(30, 100%, 50%)");
        assert_eq!(color_text(color("#f808").unwrap(), "rgba"), "rgba(255, 136, 0, 0.53)");
        assert_eq!(color("nothing"), None);
    }
}
