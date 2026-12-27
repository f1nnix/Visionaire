//! Finding and replacing. A search reads a copy of the text, so it can run
//! beside the editor; changing the text while it does is safe.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::doc::Change;
use crate::rope::Rope;
use crate::words;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    pub text: String,
    pub regex: bool,
    /// Big and small letters differ.
    pub case: bool,
    pub word: bool,
    /// `é` is found by `e`, full-width letters by usual ones.
    pub loose: bool,
    /// `^` and `$` stand only for the ends of the whole text.
    pub one_line: bool,
    /// `.` is a line end too.
    pub dot_all: bool,
    /// The replacement is taken as it is written, `$1` and `\n` too.
    pub plain_replace: bool,
}

pub enum Finder {
    Fast(regex::Regex),
    /// Look-around and references back.
    Rich(Box<fancy_regex::Regex>),
}

/// So many places are found and shown; the rest is only counted by none.
pub const MOST: usize = 1_000_000;

impl Finder {
    pub fn new(q: &Query) -> Result<Finder, String> {
        let mut p = if q.regex { q.text.clone() } else { regex::escape(&q.text) };
        if q.loose && !q.regex {
            p = loose(&q.text);
        }
        if q.word {
            p = format!(r"\b(?:{p})\b");
        }
        // Lines may end with CR LF: `$` is before both.
        let flags = format!("(?{}{}{})", if q.case { "" } else { "i" }, if q.one_line { "" } else { "m" }, if q.dot_all { "s" } else { "" });
        let flags = if flags == "(?)" { "" } else { &flags };
        let whole = format!("{flags}{p}");
        match regex::RegexBuilder::new(&whole).crlf(true).size_limit(50 << 20).build() {
            Ok(r) => Ok(Finder::Fast(r)),
            Err(e) => match fancy_regex::RegexBuilder::new(&whole).backtrack_limit(5_000_000).build() {
                Ok(r) => Ok(Finder::Rich(Box::new(r))),
                Err(_) => Err(said(&e.to_string())),
            },
        }
    }

    /// The first place from `from` on.
    pub fn next(&self, text: &str, from: usize) -> Option<Range<usize>> {
        match self {
            Finder::Fast(r) => r.find_at(text, from).map(|m| m.range()),
            Finder::Rich(r) => r.find_from_pos(text, from).ok().flatten().map(|m| m.range()),
        }
    }

    pub fn all(&self, text: &str, within: &[Range<usize>], stop: &AtomicBool) -> Vec<Range<usize>> {
        let mut out = vec![];
        let whole = [0..text.len()];
        for r in if within.is_empty() { &whole[..] } else { within } {
            let mut at = r.start;
            while at <= r.end && out.len() < MOST {
                if out.len() % 512 == 0 && stop.load(Ordering::Relaxed) {
                    return vec![];
                }
                let Some(m) = self.next(text, at) else { break };
                if m.end > r.end {
                    break;
                }
                at = if m.is_empty() { step(text, m.end) } else { m.end };
                // An empty place right after a found one is no other place.
                if m.is_empty() && out.last().is_some_and(|l: &Range<usize>| l.end == m.start) {
                    continue;
                }
                out.push(m);
            }
        }
        out
    }

    /// What a found place becomes.
    pub fn replacement(&self, q: &Query, text: &str, at: &Range<usize>, with: &str) -> String {
        if !q.regex {
            return with.into();
        }
        if q.plain_replace {
            return with.into();
        }
        let groups = |i: usize| -> Option<String> {
            match self {
                Finder::Fast(r) => r.captures_at(text, at.start)?.get(i).map(|m| m.as_str().into()),
                Finder::Rich(r) => r.captures_from_pos(text, at.start).ok()??.get(i).map(|m| m.as_str().into()),
            }
        };
        let names = |n: &str| -> Option<usize> {
            match self {
                Finder::Fast(r) => r.capture_names().position(|x| x == Some(n)),
                Finder::Rich(r) => r.capture_names().position(|x| x == Some(n)),
            }
        };
        fill(with, groups, names)
    }

    pub fn changes(&self, q: &Query, text: &str, found: &[Range<usize>], with: &str) -> Vec<Change> {
        if !q.regex || q.plain_replace || !with.contains(['$', '\\']) {
            return found.iter().map(|r| Change::new(r.clone(), with)).collect();
        }
        found.iter().map(|r| Change::new(r.clone(), self.replacement(q, text, r, with))).collect()
    }
}

fn step(text: &str, at: usize) -> usize {
    at + text[at.min(text.len())..].chars().next().map_or(1, |c| c.len_utf8())
}

/// The part of a pattern's error that says what is wrong.
fn said(e: &str) -> String {
    let last = e.lines().last().unwrap_or(e);
    last.strip_prefix("error: ").unwrap_or(last).to_string()
}

/// Letters without their marks, with every mark allowed after each.
fn loose(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .map(|c| {
            let mut same: Vec<char> = vec![c];
            // The letters that are this one with a mark on it.
            same.extend((0xC0u32..0x250).chain(0x1E00..0x1F00).filter_map(char::from_u32).filter(|x| x.nfkd().next() == Some(c) && c.is_alphabetic()));
            if let n @ 0x21..=0x7E = c as u32 {
                same.extend(char::from_u32(n + 0xFEE0));
            }
            let set: String = same.iter().map(|c| regex::escape(&c.to_string())).collect::<Vec<_>>().join("|");
            format!(r"(?:{set})\p{{M}}*")
        })
        .collect()
}

/// `$1`, `${name}`, `\1`, `$&`, `\n`, `\u` and `\U…\E` for big letters.
fn fill(with: &str, group: impl Fn(usize) -> Option<String>, name: impl Fn(&str) -> Option<usize>) -> String {
    let mut out = String::new();
    let mut case: Option<char> = None;
    let add = |out: &mut String, s: &str, case: &mut Option<char>| match *case {
        Some('U') => out.push_str(&s.to_uppercase()),
        Some('L') => out.push_str(&s.to_lowercase()),
        Some(k @ ('u' | 'l')) if !s.is_empty() => {
            let f = s.chars().next().unwrap();
            if k == 'u' { out.extend(f.to_uppercase()) } else { out.extend(f.to_lowercase()) }
            out.push_str(&s[f.len_utf8()..]);
            *case = None;
        }
        _ => out.push_str(s),
    };
    let c: Vec<char> = with.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let next = c.get(i + 1).copied();
        match (c[i], next) {
            ('$', Some('&')) => {
                add(&mut out, &group(0).unwrap_or_default(), &mut case);
                i += 2;
            }
            ('$' | '\\', Some(d)) if d.is_ascii_digit() => {
                add(&mut out, &group(d.to_digit(10).unwrap() as usize).unwrap_or_default(), &mut case);
                i += 2;
            }
            ('$', Some('{')) => {
                let end = c[i..].iter().position(|x| *x == '}').map(|e| i + e);
                let Some(end) = end else {
                    add(&mut out, "$", &mut case);
                    i += 1;
                    continue;
                };
                let n: String = c[i + 2..end].iter().collect();
                let k = n.parse().ok().or_else(|| name(&n));
                add(&mut out, &k.and_then(&group).unwrap_or_default(), &mut case);
                i = end + 1;
            }
            ('\\', Some(k @ ('u' | 'l' | 'U' | 'L'))) => {
                case = Some(k);
                i += 2;
            }
            ('\\', Some('E')) => {
                case = None;
                i += 2;
            }
            ('\\', Some('$')) => {
                add(&mut out, "$", &mut case);
                i += 2;
            }
            ('\\', Some(x)) => {
                add(&mut out, &words::unescape(&format!("\\{x}")), &mut case);
                i += 2;
            }
            (x, _) => {
                add(&mut out, x.encode_utf8(&mut [0; 4]), &mut case);
                i += 1;
            }
        }
    }
    out
}

/// One line of a list of replacements that are made one after another.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pair {
    pub on: bool,
    pub find: String,
    pub with: String,
    pub regex: bool,
    pub case: bool,
    pub word: bool,
}

/// All of the list made at once: one change around everything that differs.
pub fn replace_list(text: &Rope, list: &[Pair], within: &[Range<usize>]) -> Result<(Vec<Change>, usize), String> {
    let stop = AtomicBool::new(false);
    let mut count = 0;
    let whole = [0..text.len()];
    let mut out = vec![];
    for r in if within.is_empty() { &whole[..] } else { within } {
        let old = text.slice(r.clone()).into_owned();
        let mut t = old.clone();
        for p in list.iter().filter(|p| p.on && !p.find.is_empty()) {
            let q = Query { text: p.find.clone(), regex: p.regex, case: p.case, word: p.word, ..Query::default() };
            let f = Finder::new(&q).map_err(|e| format!("{}: {e}", p.find))?;
            let found = f.all(&t, &[], &stop);
            count += found.len();
            let mut new = String::with_capacity(t.len());
            let mut at = 0;
            for c in f.changes(&q, &t, &found, &p.with) {
                new.push_str(&t[at..c.at.start]);
                new.push_str(&c.text);
                at = c.at.end;
            }
            new.push_str(&t[at..]);
            t = new;
        }
        if t != old {
            let c = between(&old, &t);
            out.push(Change::new(r.start + c.at.start..r.start + c.at.end, c.text));
        }
    }
    Ok((out, count))
}

/// The smallest change that makes one text of another.
pub fn between(old: &str, new: &str) -> Change {
    let mut a = old.bytes().zip(new.bytes()).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(a) || !new.is_char_boundary(a) {
        a -= 1;
    }
    let most = old.len().min(new.len()) - a;
    let mut b = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(old.len() - b) || !new.is_char_boundary(new.len() - b) {
        b -= 1;
    }
    // Never between CR and LF.
    let bytes = old.as_bytes();
    if a > 0 && bytes.get(a - 1) == Some(&b'\r') && bytes.get(a) == Some(&b'\n') {
        a -= 1;
    }
    Change::new(a..old.len() - b, &new[a..new.len() - b])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(q: Query, t: &str) -> Vec<Range<usize>> {
        Finder::new(&q).unwrap().all(t, &[], &AtomicBool::new(false))
    }
    fn q(t: &str) -> Query {
        Query { text: t.into(), ..Query::default() }
    }
    fn re(t: &str) -> Query {
        Query { regex: true, ..q(t) }
    }

    #[test]
    fn finds() {
        assert_eq!(all(q("a.b"), "A.b axb a.b"), [0..3, 8..11]);
        assert_eq!(all(Query { case: true, ..q("a") }, "Aa"), [1..2]);
        assert_eq!(all(Query { word: true, ..q("in") }, "in inner in"), [0..2, 9..11]);
        assert_eq!(all(Query { loose: true, ..q("resume") }, "résumé ｒesume"), [0..8, 9..17]);
        assert_eq!(all(re("^.*$"), "ab\r\ncd"), [0..2, 4..6]);
        assert_eq!(all(re("$"), "a\nb"), [1..1, 3..3]);
        assert_eq!(all(re("(?<=a)b"), "ab bb"), [1..2]);
        assert_eq!(all(re(r"(\w)\1"), "ab cc"), [3..5]);
        assert_eq!(all(re("x*"), "ax"), [0..0, 1..2]);
        assert!(Finder::new(&re("(a")).err().unwrap().contains("unclosed group"));
        let within = Finder::new(&q("a")).unwrap().all("a a a a", &[2..5], &AtomicBool::new(false));
        assert_eq!(within, [2..3, 4..5]);
    }

    #[test]
    fn replaces() {
        let go = |q: Query, t: &str, w: &str| {
            let f = Finder::new(&q).unwrap();
            let m = f.all(t, &[], &AtomicBool::new(false));
            let mut out = t.to_string();
            for c in f.changes(&q, t, &m, w).iter().rev() {
                out.replace_range(c.at.clone(), &c.text);
            }
            out
        };
        assert_eq!(go(q("a"), "a.a", "$1"), "$1.$1");
        assert_eq!(go(re(r"(\w+) (\w+)"), "ab cd", r"$2\t${1}!$&"), "cd\tab!ab cd");
        assert_eq!(go(re(r"(?P<x>\w+)=(\d)"), "k=1", r"${x}: \2 \$1"), "k: 1 $1");
        assert_eq!(go(re(r"(\w+)"), "abc", r"\u$1 \U$1\E $1"), "Abc ABC abc");
        assert_eq!(go(re(r"(?<=\()(a)"), "(a", "[$1]"), "([a]");
        let l = [Pair { on: true, find: "a".into(), with: "b".into(), ..Pair::default() }, Pair { on: true, find: "b+".into(), with: "c".into(), regex: true, ..Pair::default() }];
        let (c, n) = replace_list(&Rope::new("xabx"), &l, &[]).unwrap();
        assert_eq!((c, n), (vec![Change::new(1..3, "c")], 2));
        assert_eq!(between("aёb", "aюb"), Change::new(1..3, "ю"));
        assert_eq!(between("aa", "aaa"), Change::new(2..2, "a"));
    }
}
