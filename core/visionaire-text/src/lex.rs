//! Reads one line at a time and says what its parts are.
//!
//! What a line leaves open (a comment, a string, a script inside a page) is
//! one number, the state the next line starts with. The states of all lines
//! are kept; the parts are found again whenever a line is drawn, which costs
//! less than keeping them. After an edit the lines below are read until one
//! starts with the state it had before.
//!
//! A state: 4 bits of mode, 8 bits `a`, 12 bits `b`, and in the top 8 bits
//! the language this one lies in: a script in a page, a fence in Markdown.

use crate::lang::{self, BRACKET, DIGIT, Engine, Lang, LangId, OPENER, Opener, START, WORD, WS};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Kind {
    #[default]
    Plain = 0,
    Comment,
    String,
    Number,
    Keyword,
    Type,
    Function,
    Property,
    Value,
    Attribute,
    Variable,
    Sign,
    Heading,
    Strong,
    Emphasis,
    Code,
    Link,
    Tag,
    Inserted,
    Deleted,
    Meta,
    Invalid,
}

impl Kind {
    pub fn named(s: &str) -> Option<Kind> {
        Some(match s {
            "comment" => Kind::Comment,
            "string" => Kind::String,
            "number" => Kind::Number,
            "keyword" => Kind::Keyword,
            "type" => Kind::Type,
            "function" => Kind::Function,
            "property" => Kind::Property,
            "value" => Kind::Value,
            "attribute" => Kind::Attribute,
            "variable" => Kind::Variable,
            "sign" => Kind::Sign,
            "heading" => Kind::Heading,
            "tag" => Kind::Tag,
            "link" => Kind::Link,
            "invalid" => Kind::Invalid,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub kind: Kind,
}

/// The first line of a file starts with this: a `#!` or Markdown's
/// properties are only there.
pub const FIRST: u32 = 15;
/// Longer lines are shown without colours: nobody reads them, and every
/// letter typed would read them all.
pub const LONGEST: usize = 60_000;

mod mode {
    pub const NORMAL: u32 = 0;
    pub const COMMENT: u32 = 1;
    pub const STRING: u32 = 2;
    /// Code inside a string: `a` the string, `b` how deep in brackets.
    pub const INTERP: u32 = 3;
    pub const HEREDOC: u32 = 4;
    /// Inside a tag; `a` the open quote, `b` what comes after the tag.
    pub const TAG: u32 = 5;
    pub const FENCE: u32 = 7;
    pub const CDATA: u32 = 8;
    /// YAML's text by indentation, `b` the indentation of its key.
    pub const SCALAR: u32 = 9;
    /// CSS: `b` how deep in blocks, `a` inside a value.
    pub const BLOCK: u32 = 10;
}

#[derive(Clone, Copy)]
struct St {
    mode: u32,
    a: u32,
    b: u32,
}

impl St {
    const NONE: St = St { mode: 0, a: 0, b: 0 };
    fn read(v: u32) -> St {
        let m = v & 15;
        St { mode: if m == FIRST { 0 } else { m }, a: v >> 4 & 0xFF, b: v >> 12 & 0xFFF }
    }
    fn pack(self) -> u32 {
        self.mode | (self.a & 0xFF) << 4 | self.b.min(0xFFF) << 12
    }
    fn new(mode: u32, a: usize, b: usize) -> St {
        St { mode, a: a as u32, b: b as u32 }
    }
}

const HOST: u32 = 24;
const JS: u32 = 1;
const CSS: u32 = 2;
const PHP: u32 = 3;

pub trait Sink {
    /// Words are looked up only when somebody wants to know what they are.
    const WANTS: bool;
    fn span(&mut self, start: usize, end: usize, kind: Kind);
    fn bracket(&mut self, at: usize, b: u8);
}

/// Only the state at the end of the line matters.
pub struct Skip;
impl Sink for Skip {
    const WANTS: bool = false;
    fn span(&mut self, _: usize, _: usize, _: Kind) {}
    fn bracket(&mut self, _: usize, _: u8) {}
}

#[derive(Default)]
pub struct Parts {
    pub spans: Vec<Span>,
    /// Those in the code, not in strings and comments.
    pub brackets: Vec<(u32, u8)>,
}

impl Sink for Parts {
    const WANTS: bool = true;
    fn span(&mut self, start: usize, end: usize, kind: Kind) {
        if start >= end || kind == Kind::Plain {
            return;
        }
        if let Some(l) = self.spans.last_mut()
            && l.kind == kind
            && l.end as usize == start
        {
            l.end = end as u32;
            return;
        }
        self.spans.push(Span { start: start as u32, end: end as u32, kind });
    }
    fn bracket(&mut self, at: usize, b: u8) {
        self.brackets.push((at as u32, b));
    }
}

/// Only the brackets, for folding and for finding the pair of one.
#[derive(Default)]
pub struct Brackets(pub Vec<(u32, u8)>);
impl Sink for Brackets {
    const WANTS: bool = false;
    fn span(&mut self, _: usize, _: usize, _: Kind) {}
    fn bracket(&mut self, at: usize, b: u8) {
        self.0.push((at as u32, b));
    }
}

/// The state after the line.
pub fn advance(l: &Lang, line: &str, state: u32) -> u32 {
    read(l, line.as_bytes(), state, &mut Skip)
}

/// In a text of no language every bracket is one.
fn all_brackets(line: &str) -> Vec<(u32, u8)> {
    line.bytes().enumerate().filter(|(_, b)| b"()[]{}".contains(b)).map(|(i, b)| (i as u32, b)).collect()
}

pub fn brackets(l: &Lang, line: &str, state: u32) -> Vec<(u32, u8)> {
    if l.engine == Engine::None {
        return all_brackets(line);
    }
    let mut b = Brackets::default();
    read(l, line.as_bytes(), state, &mut b);
    b.0
}

/// The parts of a line, a person's patterns included.
pub fn parts(l: &Lang, line: &str, state: u32) -> Parts {
    let mut p = Parts::default();
    read(l, line.as_bytes(), state, &mut p);
    if l.engine == Engine::None && line.len() < 100_000 {
        p.brackets = all_brackets(line);
    }
    if line.len() <= 4_000 {
        for (kind, re) in l.rules() {
            for m in re.find_iter(line).flatten().take(200) {
                overlay(&mut p.spans, m.start() as u32, m.end() as u32, *kind);
            }
        }
    }
    p
}

/// Puts a part over what is there, but never inside a comment or a string.
fn overlay(spans: &mut Vec<Span>, start: u32, end: u32, kind: Kind) {
    if start >= end || spans.iter().any(|s| matches!(s.kind, Kind::Comment | Kind::String) && s.start < end && s.end > start) {
        return;
    }
    let mut out = Vec::with_capacity(spans.len() + 2);
    for s in spans.iter() {
        if s.end <= start || s.start >= end {
            out.push(*s);
            continue;
        }
        if s.start < start {
            out.push(Span { end: start, ..*s });
        }
        if s.end > end {
            out.push(Span { start: end, ..*s });
        }
    }
    out.push(Span { start, end, kind });
    out.sort_by_key(|s| s.start);
    *spans = out;
}

pub fn read<S: Sink>(l: &Lang, b: &[u8], state: u32, out: &mut S) -> u32 {
    if b.len() > LONGEST {
        return if state == FIRST { 0 } else { state };
    }
    let first = state == FIRST;
    if first && b.starts_with(b"#!") {
        out.span(0, b.len(), Kind::Comment);
        return 0;
    }
    match l.engine {
        Engine::None => 0,
        Engine::Code => code(l, b, 0, St::read(state), out).pack(),
        Engine::Make => make(l, b, St::read(state), out),
        Engine::Markup => markup(l, b, state, out),
        Engine::Php => markup(l, b, state, out),
        Engine::Css => css(l, b, 0, b.len(), St::read(state), out).pack(),
        Engine::Json => json(l, b, St::read(state), out),
        Engine::Yaml => yaml(l, b, 0, St::read(state), out).pack(),
        Engine::Ini => ini(l, b, St::read(state), out),
        Engine::Markdown => markdown(l, b, state, first, out),
        Engine::Tex => tex(l, b, St::read(state), out),
        Engine::Diff => diff(b, out),
        Engine::Csv => csv(b, out),
    }
}

// ----- pieces -----------------------------------------------------------------

fn at(b: &[u8], i: usize, w: &[u8]) -> bool {
    b.len() - i.min(b.len()) >= w.len() && &b[i..i + w.len()] == w
}

fn at_ci(b: &[u8], i: usize, w: &[u8]) -> bool {
    b.len() - i.min(b.len()) >= w.len() && b[i..i + w.len()].eq_ignore_ascii_case(w)
}

fn find(b: &[u8], from: usize, w: &[u8]) -> Option<usize> {
    memchr::memmem::find(&b[from.min(b.len())..], w).map(|i| i + from)
}

fn find_ci(b: &[u8], from: usize, w: &[u8]) -> Option<usize> {
    (from..b.len().saturating_sub(w.len() - 1)).find(|&i| at_ci(b, i, w))
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    i
}

fn number_end(b: &[u8], mut i: usize) -> usize {
    let hex = at_ci(b, i, b"0x");
    while i < b.len() {
        let c = b[i];
        let more = c.is_ascii_alphanumeric()
            || c == b'_'
            || (c == b'.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit()) && b.get(i.wrapping_sub(1)) != Some(&b'.'))
            || (!hex && (c == b'-' || c == b'+') && matches!(b.get(i.wrapping_sub(1)), Some(b'e' | b'E')) && b.get(i + 1).is_some_and(|d| d.is_ascii_digit()));
        if !more {
            break;
        }
        i += 1;
    }
    // `1.` is a number too, but not in `1..2` or `1.max(2)`.
    if i < b.len() && b[i] == b'.' && !b.get(i + 1).is_some_and(|c| *c == b'.' || c.is_ascii_alphabetic() || *c == b'_') {
        i += 1;
    }
    i
}

/// Past a backslash and the letter after it, however many bytes it has.
fn escaped(b: &[u8], i: usize) -> usize {
    let mut e = i + 2;
    while e < b.len() && b[e] & 0xC0 == 0x80 {
        e += 1;
    }
    e
}

fn hash12(b: &[u8]) -> u32 {
    b.iter().fold(7u32, |h, &c| h.wrapping_mul(31).wrapping_add(c as u32)) % 4093 + 1
}

enum StrEnd {
    Closed(usize),
    Open,
    Inside(usize),
}

/// From inside string `q` on; `hashes` for Rust's raw ones.
fn string<S: Sink>(l: &Lang, b: &[u8], from: usize, mut i: usize, q: usize, hashes: usize, interp: bool, out: &mut S) -> StrEnd {
    let quote = &l.file.str[q];
    let n = b.len();
    let mut start = from;
    let raw_end: Vec<u8>;
    let end: &[u8] = if quote.raw {
        raw_end = std::iter::once(b'"').chain(std::iter::repeat_n(b'#', hashes)).collect();
        &raw_end
    } else {
        quote.e.as_bytes()
    };
    let esc = quote.esc.as_bytes().first().copied();
    let open = if interp { quote.interp.first().map(|s| s.as_bytes()) } else { None };
    let vars = l.flags.sigils && quote.b != "'";
    while i < n {
        if let Some(o) = open
            && at(b, i, o)
        {
            out.span(start, i, Kind::String);
            out.span(i, i + o.len(), Kind::Sign);
            return StrEnd::Inside(i + o.len());
        }
        let c = b[i];
        if Some(c) == esc && end != [c] {
            i = escaped(b, i);
            continue;
        }
        if at(b, i, end) {
            out.span(start, i + end.len(), Kind::String);
            return StrEnd::Closed(i + end.len());
        }
        if vars && c == b'$' {
            let e = variable_end(b, i);
            if e > i + 1 {
                out.span(start, i, Kind::String);
                out.span(i, e, Kind::Variable);
                (i, start) = (e, e);
                continue;
            }
        }
        i += 1;
    }
    out.span(start.min(n), n, Kind::String);
    // A line that ends with the escape goes on in the next one.
    let goes_on = esc.is_some() && i > n;
    if quote.multi || quote.raw || goes_on { StrEnd::Open } else { StrEnd::Closed(n) }
}

/// `$name`, `${…}`, `$1`, `$(` not included.
fn variable_end(b: &[u8], i: usize) -> usize {
    match b.get(i + 1) {
        Some(b'{') => find(b, i, b"}").map_or(b.len(), |e| e + 1),
        Some(c) if c.is_ascii_alphabetic() || *c == b'_' => {
            let mut e = i + 1;
            while e < b.len() && (b[e].is_ascii_alphanumeric() || b[e] == b'_') {
                e += 1;
            }
            e
        }
        Some(c) if c.is_ascii_digit() || b"?@#*!$-".contains(c) => i + 2,
        _ => i + 1,
    }
}

// ----- code ---------------------------------------------------------------------

fn code<S: Sink>(l: &Lang, b: &[u8], from: usize, st: St, out: &mut S) -> St {
    let n = b.len();
    let f = &l.flags;
    let mut i = from;
    // Which string the code is inside of, and how many brackets are open in it.
    let mut interp: Option<(usize, usize)> = None;
    let mut heredoc: Option<St> = None;

    macro_rules! into_string {
        ($start:expr, $body:expr, $q:expr, $hashes:expr) => {
            match string(l, b, $start, $body, $q, $hashes, interp.is_none(), out) {
                StrEnd::Closed(e) => i = e,
                StrEnd::Open => return St::new(mode::STRING, $q, $hashes),
                StrEnd::Inside(e) => {
                    interp = Some(($q, 1));
                    i = e;
                }
            }
        };
    }
    macro_rules! into_comment {
        ($start:expr, $body:expr, $k:expr, $depth:expr) => {{
            let c = &l.blocks[$k];
            let (mut j, mut depth) = ($body, $depth);
            loop {
                if j >= n {
                    out.span($start, n, Kind::Comment);
                    return St::new(mode::COMMENT, $k, depth);
                }
                if at(b, j, &c.e) {
                    j += c.e.len();
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                } else if c.nested && at(b, j, &c.b) {
                    j += c.b.len();
                    depth += 1;
                } else {
                    j += 1;
                }
            }
            out.span($start, j, Kind::Comment);
            i = j;
        }};
    }

    match st.mode {
        mode::COMMENT if (st.a as usize) < l.blocks.len() => into_comment!(i, i, st.a as usize, (st.b as usize).max(1)),
        mode::STRING if (st.a as usize) < l.file.str.len() => into_string!(i, i, st.a as usize, st.b as usize),
        mode::INTERP if (st.a as usize) < l.file.str.len() => interp = Some((st.a as usize, (st.b as usize).max(1))),
        mode::HEREDOC => {
            let word = b[from..].trim_ascii();
            let word = word.strip_suffix(b";").unwrap_or(word);
            let closed = !word.is_empty() && hash12(word) == st.b;
            out.span(from, n, if closed { Kind::Keyword } else { Kind::String });
            return if closed { St::NONE } else { st };
        }
        _ => {}
    }

    let first = skip_ws(b, from);
    let mut prev = 0u8; // the last sign or letter that wasn't a space
    let mut after_word = false; // the last word can't stand before a value
    let mut command = f.shell;
    let mut declares = false; // after `fn` comes a name
    while i < n {
        let c = b[i];
        let class = l.class[c as usize];
        if class & WS != 0 {
            i += 1;
            continue;
        }
        if class & OPENER != 0 {
            let (o, count) = l.first[c as usize];
            let mut took = false;
            for (text, opener) in &l.openers[o as usize..(o + count) as usize] {
                if !at(b, i, text) {
                    continue;
                }
                match *opener {
                    Opener::Line { lead } => {
                        if lead && i != first || f.hashspace && c == b'#' && i > 0 && l.class[b[i - 1] as usize] & WS == 0 && !b";&|(".contains(&b[i - 1]) {
                            continue;
                        }
                        out.span(i, n, Kind::Comment);
                        return end_of_line(heredoc, interp);
                    }
                    Opener::Block(k) => {
                        // Ruby's `=begin` is a comment only at the start of a line.
                        if text[0] == b'=' && i != 0 {
                            continue;
                        }
                        into_comment!(i, i + text.len(), k as usize, 1);
                    }
                    Opener::Quote(q) => {
                        let quote = &l.file.str[q as usize];
                        if quote.raw || (quote.b.len() > 1 && quote.b.as_bytes()[0].is_ascii_alphabetic() && i > 0 && l.class[b[i - 1] as usize] & WORD != 0) {
                            continue;
                        }
                        if quote.char && !is_char(b, i) {
                            continue;
                        }
                        into_string!(i, i + text.len(), q as usize, 0);
                        prev = b'"';
                    }
                }
                took = true;
                break;
            }
            if took {
                after_word = true;
                command = false;
                continue;
            }
        }
        if class & DIGIT != 0 || (c == b'.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit()) && prev != b'.' && !after_word) {
            let e = number_end(b, i).max(i + 1);
            out.span(i, e, Kind::Number);
            i = e;
            (prev, after_word, command) = (b'0', true, false);
            continue;
        }
        if class & START != 0 {
            let s = i;
            while i < n && l.class[b[i] as usize] & WORD != 0 {
                i += 1;
            }
            let word = &b[s..i];
            // A string with letters before it.
            if i < n && word.len() <= 3 && (b[i] == b'"' || b[i] == b'\'' || b[i] == b'#')
                && let Some((q, body, hashes)) = prefixed(l, b, word, i)
            {
                into_string!(s, body, q, hashes);
                (prev, after_word, command) = (b'"', true, false);
                continue;
            }
            let known = l.word(word);
            // After `return` comes a value, after a name a sign.
            after_word = known != Some(Kind::Keyword) || prev == b'.' && f.props;
            if S::WANTS {
                let mut kind = word_kind(l, b, s, i, prev, command, known);
                if declares && kind != Kind::Keyword {
                    kind = Kind::Function;
                }
                declares = kind == Kind::Keyword && matches!(word, b"fn" | b"func" | b"fun" | b"def" | b"function" | b"sub" | b"proc");
                if f.macros && b.get(i) == Some(&b'!') && b.get(i + 1) != Some(&b'=') {
                    i += 1;
                    kind = Kind::Function;
                }
                out.span(s, i, kind);
                command = f.shell && kind == Kind::Keyword && !matches!(word, b"in" | b"for" | b"case" | b"select" | b"function");
            } else {
                if f.macros && b.get(i) == Some(&b'!') && b.get(i + 1) != Some(&b'=') {
                    i += 1;
                }
                command = false;
            }
            prev = b'a';
            continue;
        }
        if class & BRACKET != 0 {
            if let Some((q, depth)) = interp {
                let close = l.file.str[q].interp.get(1).map_or(b'}', |s| s.as_bytes()[0]);
                let open = if close == b')' { b'(' } else { b'{' };
                if c == open {
                    interp = Some((q, depth + 1));
                } else if c == close {
                    if depth <= 1 {
                        out.span(i, i + 1, Kind::Sign);
                        interp = None;
                        into_string!(i + 1, i + 1, q, 0);
                        (prev, after_word) = (b'"', true);
                        continue;
                    }
                    interp = Some((q, depth - 1));
                }
            }
            out.span(i, i + 1, Kind::Sign);
            out.bracket(i, c);
            i += 1;
            declares = false;
            after_word = matches!(c, b')' | b']' | b'}');
            command = matches!(c, b'(' | b'{');
            prev = c;
            continue;
        }
        // Signs that begin something.
        let next = b.get(i + 1).copied().unwrap_or(0);
        let named = next.is_ascii_alphabetic() || next == b'_';
        match c {
            b'@' if f.attrs && named => {
                let mut e = i + 1;
                while e < n && (l.class[b[e] as usize] & WORD != 0 || b[e] == b'.') {
                    e += 1;
                }
                out.span(i, e, Kind::Attribute);
                i = e;
                (prev, after_word) = (b'a', false);
                continue;
            }
            b'@' if f.sigils && f.calls && named => {
                let mut e = i + 1;
                while e < n && l.class[b[e] as usize] & WORD != 0 {
                    e += 1;
                }
                out.span(i, e, Kind::Variable);
                i = e;
                (prev, after_word) = (b'a', true);
                continue;
            }
            b'$' if f.sigils => {
                let e = variable_end(b, i);
                if e > i + 1 {
                    out.span(i, e, Kind::Variable);
                    i = e;
                    (prev, after_word, command) = (b'a', true, false);
                    continue;
                }
            }
            b'#' if f.attrs && (next == b'[' || (next == b'!' && b.get(i + 2) == Some(&b'['))) => {
                let mut depth = 0;
                let s = i;
                while i < n {
                    match b[i] {
                        b'[' => depth += 1,
                        b']' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                    if depth == 0 && b[i - 1] == b']' {
                        break;
                    }
                }
                out.span(s, i, Kind::Attribute);
                continue;
            }
            b'#' if f.directives => {
                let mut e = skip_ws(b, i + 1);
                let s = e;
                while e < n && b[e].is_ascii_alphabetic() {
                    e += 1;
                }
                if e > s {
                    out.span(i, e, Kind::Keyword);
                    if matches!(&b[s..e], b"include" | b"import" | b"include_next") {
                        let p = skip_ws(b, e);
                        if b.get(p) == Some(&b'<') {
                            let end = find(b, p, b">").map_or(n, |x| x + 1);
                            out.span(p, end, Kind::String);
                            e = end;
                        }
                    }
                    i = e;
                    continue;
                }
            }
            b':' if f.symbols && named && prev != b':' && !(i > 0 && l.class[b[i - 1] as usize] & WORD != 0) => {
                let mut e = i + 1;
                while e < n && (l.class[b[e] as usize] & WORD != 0 || b[e] == b'?' || b[e] == b'!') {
                    e += 1;
                }
                out.span(i, e, Kind::Value);
                i = e;
                (prev, after_word) = (b'a', true);
                continue;
            }
            b'\'' if f.lifetimes && named => {
                let mut e = i + 1;
                while e < n && l.class[b[e] as usize] & WORD != 0 {
                    e += 1;
                }
                out.span(i, e, Kind::Attribute);
                i = e;
                continue;
            }
            b'/' if f.regex && !after_word => {
                if let Some(e) = regex_end(b, i) {
                    out.span(i, e, Kind::String);
                    i = e;
                    (prev, after_word) = (b'"', true);
                    continue;
                }
            }
            b'<' if f.heredoc && next == b'<' && heredoc.is_none() => {
                if let Some((e, st)) = heredoc_start(b, i) {
                    heredoc = Some(st);
                    out.span(i, e, Kind::Keyword);
                    i = e;
                    continue;
                }
            }
            b'-' if f.shell && !command && i > 0 && l.class[b[i - 1] as usize] & WS != 0 => {
                let mut e = i;
                while e < n && (b[e] == b'-' || l.class[b[e] as usize] & WORD != 0) {
                    e += 1;
                }
                if e > i + 1 {
                    out.span(i, e, Kind::Attribute);
                    i = e;
                    continue;
                }
            }
            _ => {}
        }
        out.span(i, i + 1, Kind::Sign);
        if f.shell {
            command = matches!(c, b'|' | b'&' | b';' | b'`') || (command && c == b'!');
        }
        i += 1;
        after_word = false;
        prev = c;
    }
    end_of_line(heredoc, interp)
}

fn end_of_line(heredoc: Option<St>, interp: Option<(usize, usize)>) -> St {
    match (heredoc, interp) {
        (Some(h), _) => h,
        (_, Some((q, depth))) => St::new(mode::INTERP, q, depth),
        _ => St::NONE,
    }
}

fn is_char(b: &[u8], i: usize) -> bool {
    if b.get(i + 1) == Some(&b'\\') {
        return b[i + 2..(i + 14).min(b.len()).max(i + 2)].contains(&b'\'');
    }
    let mut e = i + 2;
    while e < b.len() && b[e] & 0xC0 == 0x80 {
        e += 1;
    }
    b.get(e) == Some(&b'\'') && b.get(i + 1) != Some(&b'\'')
}

fn prefixed(l: &Lang, b: &[u8], word: &[u8], i: usize) -> Option<(usize, usize, usize)> {
    for (q, quote) in l.file.str.iter().enumerate() {
        if quote.raw {
            if word == b"r" || word == b"br" || word == b"cr" {
                let hashes = b[i..].iter().take_while(|&&c| c == b'#').count();
                if hashes > 0 && b.get(i + hashes) == Some(&b'"') {
                    return Some((q, i + hashes + 1, hashes));
                }
            }
            continue;
        }
        if quote.pre.iter().any(|p| p.as_bytes() == word) && at(b, i, quote.b.as_bytes()) {
            return Some((q, i + quote.b.len(), 0));
        }
        // `r"` written as the start itself.
        let own = quote.b.as_bytes();
        if own.len() == word.len() + 1 && own.starts_with(word) && at(b, i, &own[word.len()..]) {
            return Some((q, i + 1, 0));
        }
        if own.len() > word.len() + 1 && own.starts_with(word) && at(b, i, &own[word.len()..]) {
            return Some((q, i + own.len() - word.len(), 0));
        }
    }
    None
}

fn word_kind(l: &Lang, b: &[u8], s: usize, e: usize, prev: u8, command: bool, known: Option<Kind>) -> Kind {
    let f = &l.flags;
    let word = &b[s..e];
    let member = prev == b'.' && f.props;
    if let Some(k) = known
        && !(member && k != Kind::Function)
        && !(f.shell && k == Kind::Function && !command)
    {
        return k;
    }
    let next = b.get(skip_ws(b, e)).copied().unwrap_or(0);
    if f.shell {
        return if b.get(e) == Some(&b'=') || at(b, e, b"+=") {
            Kind::Variable
        } else if command {
            Kind::Function
        } else {
            Kind::Plain
        };
    }
    if f.calls && next == b'(' {
        return Kind::Function;
    }
    let up = word[0].is_ascii_uppercase();
    if f.caps && up && (word.len() == 1 || word.iter().any(|c| c.is_ascii_lowercase())) {
        return Kind::Type;
    }
    if member {
        return Kind::Property;
    }
    if up && word.len() > 1 && word.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_') {
        return Kind::Value;
    }
    Kind::Plain
}

fn regex_end(b: &[u8], i: usize) -> Option<usize> {
    let (mut e, mut class) = (i + 1, false);
    if matches!(b.get(e), None | Some(b'/' | b'*' | b' ' | b'=')) {
        return None;
    }
    while e < b.len() {
        match b[e] {
            b'\\' => e = escaped(b, e) - 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => {
                e += 1;
                while e < b.len() && b[e].is_ascii_alphabetic() {
                    e += 1;
                }
                return Some(e);
            }
            _ => {}
        }
        e += 1;
    }
    None
}

fn heredoc_start(b: &[u8], i: usize) -> Option<(usize, St)> {
    let mut e = i + 2;
    if b.get(e) == Some(&b'<') {
        e += 1;
    }
    while matches!(b.get(e), Some(b'-' | b'~')) {
        e += 1;
    }
    if e == i + 2 {
        e = skip_ws(b, e);
    }
    let quote = b.get(e).copied().filter(|c| matches!(c, b'"' | b'\''));
    e += usize::from(quote.is_some());
    let s = e;
    while e < b.len() && (b[e].is_ascii_alphanumeric() || b[e] == b'_') {
        e += 1;
    }
    if e == s || b[s].is_ascii_digit() || (quote.is_none() && !b[s].is_ascii_uppercase() && b[s] != b'_') {
        return None;
    }
    let word = hash12(&b[s..e]);
    e += usize::from(quote.is_some() && b.get(e) == quote.as_ref());
    Some((e, St::new(mode::HEREDOC, 0, word as usize)))
}

// ----- Makefile -------------------------------------------------------------------

fn make<S: Sink>(l: &Lang, b: &[u8], st: St, out: &mut S) -> u32 {
    if st.mode == mode::NORMAL && b.first() != Some(&b'\t') {
        let s = skip_ws(b, 0);
        let mut e = s;
        while e < b.len() && !matches!(b[e], b':' | b'=' | b'#') {
            e += 1;
        }
        let word_end = b[s..e].iter().position(|c| *c == b' ').map_or(e, |x| s + x);
        if e < b.len() && b[e] != b'#' && l.word(&b[s..word_end]).is_none() {
            let set = b[e] == b'=' || at(b, e, b":=") || at(b, e, b"::=");
            let name = s + b[s..e].trim_ascii_end().len() - usize::from(set && e > s && b"?+!".contains(&b[e - 1]));
            out.span(s, name, if set { Kind::Property } else { Kind::Function });
            return code(l, b, e, St::NONE, out).pack();
        }
    }
    code(l, b, 0, st, out).pack()
}

// ----- HTML, XML, PHP ----------------------------------------------------------------

fn embedded(host: u32) -> std::sync::Arc<Lang> {
    static LANGS: [std::sync::OnceLock<std::sync::Arc<Lang>>; 4] = [const { std::sync::OnceLock::new() }; 4];
    LANGS[host as usize].get_or_init(|| lang::get(lang::by_name(["Plain Text", "JavaScript", "CSS", "PHP"][host as usize]).unwrap_or_else(lang::plain))).clone()
}

fn markup<S: Sink>(l: &Lang, b: &[u8], state: u32, out: &mut S) -> u32 {
    let n = b.len();
    let mut i = 0;
    let mut host = state >> HOST;
    let mut st = St::read(state & 0xFF_FFFF);
    loop {
        if host != 0 {
            let inner = embedded(host);
            let end = match host {
                PHP => find(b, i, b"?>"),
                JS => find_ci(b, i, b"</script"),
                _ => find_ci(b, i, b"</style"),
            };
            let to = end.unwrap_or(n);
            st = if host == CSS { css(&inner, b, i, to, st, out) } else { code(&inner, &b[..to], i, st, out) };
            let Some(e) = end else { return host << HOST | st.pack() };
            (host, st, i) = (0, St::NONE, e);
            if at(b, e, b"?>") {
                out.span(e, e + 2, Kind::Meta);
                i = e + 2;
            }
        }
        match st.mode {
            mode::COMMENT => {
                let Some(e) = find(b, i, b"-->") else {
                    out.span(i, n, Kind::Comment);
                    return st.pack();
                };
                out.span(i, e + 3, Kind::Comment);
                (i, st) = (e + 3, St::NONE);
            }
            mode::CDATA => {
                let Some(e) = find(b, i, b"]]>") else {
                    out.span(i, n, Kind::String);
                    return st.pack();
                };
                out.span(i, e, Kind::String);
                out.span(e, e + 3, Kind::Meta);
                (i, st) = (e + 3, St::NONE);
            }
            mode::TAG => {
                i = tag(b, i, &mut st, out);
                if st.mode == mode::TAG {
                    return st.pack();
                }
                host = st.b;
                st = St::NONE;
                continue;
            }
            _ => {}
        }
        // Text up to the next tag.
        while i < n && b[i] != b'<' {
            if b[i] == b'&'
                && let Some(e) = b[i..n.min(i + 12)].iter().position(|c| *c == b';')
            {
                out.span(i, i + e + 1, Kind::Value);
                i += e + 1;
                continue;
            }
            i += 1;
        }
        if i >= n {
            return 0;
        }
        if at(b, i, b"<!--") {
            out.span(i, i + 4, Kind::Comment);
            (i, st) = (i + 4, St::new(mode::COMMENT, 0, 0));
        } else if at(b, i, b"<![CDATA[") {
            out.span(i, i + 9, Kind::Meta);
            (i, st) = (i + 9, St::new(mode::CDATA, 0, 0));
        } else if at(b, i, b"<?") && (l.engine == Engine::Php || at_ci(b, i, b"<?php") || at(b, i, b"<?=")) {
            let e = if at_ci(b, i, b"<?php") { i + 5 } else if at(b, i, b"<?=") { i + 3 } else { i + 2 };
            out.span(i, e, Kind::Meta);
            (i, host) = (e, PHP);
        } else {
            let mut e = i + 1;
            if matches!(b.get(e), Some(b'/' | b'!' | b'?')) {
                e += 1;
            }
            let s = e;
            while e < n && (b[e].is_ascii_alphanumeric() || matches!(b[e], b':' | b'-' | b'_' | b'.') || b[e] >= 0x80) {
                e += 1;
            }
            if e == s {
                i += 1;
                continue;
            }
            out.span(i, s, Kind::Sign);
            out.span(s, e, Kind::Tag);
            let inner = if s != i + 1 || !l.flags.html && l.engine != Engine::Php {
                0
            } else if b[s..e].eq_ignore_ascii_case(b"script") {
                JS
            } else if b[s..e].eq_ignore_ascii_case(b"style") {
                CSS
            } else {
                0
            };
            (i, st) = (e, St::new(mode::TAG, 0, inner as usize));
        }
    }
}

/// The attributes of a tag up to its `>`.
fn tag<S: Sink>(b: &[u8], mut i: usize, st: &mut St, out: &mut S) -> usize {
    let n = b.len();
    if st.a != 0 {
        let q = st.a as u8;
        let Some(e) = memchr::memchr(q, &b[i..]) else {
            out.span(i, n, Kind::String);
            return n;
        };
        out.span(i, i + e + 1, Kind::String);
        i += e + 1;
        st.a = 0;
    }
    while i < n {
        match b[i] {
            b'>' => {
                let closed = i > 0 && b[i - 1] == b'/';
                out.span(i, i + 1, Kind::Sign);
                st.mode = mode::NORMAL;
                if closed {
                    st.b = 0;
                }
                return i + 1;
            }
            q @ (b'"' | b'\'') => {
                let Some(e) = memchr::memchr(q, &b[i + 1..]) else {
                    out.span(i, n, Kind::String);
                    st.a = q as u32;
                    return n;
                };
                out.span(i, i + e + 2, Kind::String);
                i += e + 2;
            }
            c if c.is_ascii_alphanumeric() || c >= 0x80 || matches!(c, b'_' | b':' | b'@' | b'-' | b'.' | b'#' | b'*') => {
                let s = i;
                while i < n && !matches!(b[i], b' ' | b'\t' | b'=' | b'>' | b'/' | b'"' | b'\'') {
                    i += 1;
                }
                let value = s > 0 && b[s - 1] == b'=';
                out.span(s, i, if value { Kind::String } else { Kind::Property });
                i = i.max(s + 1);
            }
            b' ' | b'\t' => i += 1,
            _ => {
                out.span(i, i + 1, Kind::Sign);
                i += 1;
            }
        }
    }
    n
}

// ----- CSS ------------------------------------------------------------------------------

fn css<S: Sink>(l: &Lang, all: &[u8], from: usize, to: usize, st: St, out: &mut S) -> St {
    let b = &all[..to];
    let n = to;
    let mut i = from;
    let (mut depth, mut value) = if st.mode == mode::BLOCK || st.mode == mode::COMMENT { (st.b as usize, st.a & 1 == 1) } else { (0, false) };
    let back = |depth: usize, value: bool| if depth == 0 && !value { St::NONE } else { St::new(mode::BLOCK, value as usize, depth) };
    if st.mode == mode::COMMENT {
        let Some(e) = find(b, i, b"*/") else {
            out.span(i, n, Kind::Comment);
            return st;
        };
        out.span(i, e + 2, Kind::Comment);
        i = e + 2;
    }
    while i < n {
        let c = b[i];
        if at(b, i, b"/*") {
            let Some(e) = find(b, i + 2, b"*/") else {
                out.span(i, n, Kind::Comment);
                return St::new(mode::COMMENT, value as usize, depth);
            };
            out.span(i, e + 2, Kind::Comment);
            i = e + 2;
            continue;
        }
        if at(b, i, b"//") && !l.file.line.is_empty() {
            out.span(i, n, Kind::Comment);
            break;
        }
        match c {
            b' ' | b'\t' => i += 1,
            b'"' | b'\'' => {
                let s = i;
                i += 1;
                while i < n && b[i] != c {
                    i = if b[i] == b'\\' { escaped(b, i) } else { i + 1 };
                }
                i = (i + 1).min(n);
                out.span(s, i, Kind::String);
            }
            b'{' | b'}' | b'(' | b')' | b'[' | b']' => {
                out.span(i, i + 1, Kind::Sign);
                out.bracket(i, c);
                if c == b'{' {
                    depth += 1;
                    value = false;
                } else if c == b'}' {
                    depth = depth.saturating_sub(1);
                    value = false;
                }
                i += 1;
            }
            b';' => {
                out.span(i, i + 1, Kind::Sign);
                value = false;
                i += 1;
            }
            b'@' | b'$' => {
                let mut e = i + 1;
                while e < n && (b[e].is_ascii_alphanumeric() || b[e] == b'-' || b[e] == b'_') {
                    e += 1;
                }
                out.span(i, e, if c == b'@' { Kind::Keyword } else { Kind::Variable });
                i = e;
            }
            b':' if depth > 0 && !value && !selector(b, i) => {
                out.span(i, i + 1, Kind::Sign);
                value = true;
                i += 1;
            }
            b'#' if value => {
                let mut e = i + 1;
                while e < n && b[e].is_ascii_alphanumeric() {
                    e += 1;
                }
                out.span(i, e, Kind::Number);
                i = e;
            }
            b'0'..=b'9' => {
                let mut e = number_end(b, i).max(i + 1);
                if b.get(e) == Some(&b'%') {
                    e += 1;
                }
                out.span(i, e, Kind::Number);
                i = e;
            }
            b'.' | b'#' | b'&' | b'*' if !value => {
                let mut e = i + 1;
                while e < n && (b[e].is_ascii_alphanumeric() || b[e] == b'-' || b[e] == b'_' || b[e] >= 0x80) {
                    e += 1;
                }
                out.span(i, e, Kind::Type);
                i = e;
            }
            c if c.is_ascii_alphabetic() || c == b'-' || c == b'_' || c >= 0x80 || c == b'!' => {
                let s = i;
                i += 1;
                while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'-' || b[i] == b'_' || b[i] >= 0x80) {
                    i += 1;
                }
                let kind = if b.get(i) == Some(&b'(') {
                    Kind::Function
                } else if value {
                    if c == b'!' { Kind::Keyword } else if at(b, s, b"--") { Kind::Variable } else { Kind::Value }
                } else if depth > 0 && b.get(skip_ws(b, i)) == Some(&b':') && !selector(b, i) {
                    if at(b, s, b"--") { Kind::Variable } else { Kind::Property }
                } else {
                    Kind::Tag
                };
                out.span(s, i, kind);
            }
            _ => {
                out.span(i, i + 1, Kind::Sign);
                i += 1;
            }
        }
    }
    back(depth, value)
}

/// `a:hover {` inside a block: a colon that isn't followed by a value.
fn selector(b: &[u8], i: usize) -> bool {
    match b[i..].iter().position(|c| matches!(c, b'{' | b';' | b'}')) {
        Some(p) => b[i + p] == b'{' && !(i + p > 0 && b[i + p - 1] == b'#'),
        None => false,
    }
}

// ----- data ------------------------------------------------------------------------------

fn json<S: Sink>(l: &Lang, b: &[u8], st: St, out: &mut S) -> u32 {
    let n = b.len();
    let mut i = 0;
    if st.mode == mode::COMMENT {
        let Some(e) = find(b, 0, b"*/") else {
            out.span(0, n, Kind::Comment);
            return st.pack();
        };
        out.span(0, e + 2, Kind::Comment);
        i = e + 2;
    }
    while i < n {
        let c = b[i];
        match c {
            b' ' | b'\t' => i += 1,
            b'"' | b'\'' => {
                let s = i;
                i += 1;
                while i < n && b[i] != c {
                    i = if b[i] == b'\\' { escaped(b, i) } else { i + 1 };
                }
                i = (i + 1).min(n);
                let key = b.get(skip_ws(b, i)) == Some(&b':');
                out.span(s, i, if key { Kind::Property } else { Kind::String });
            }
            b'{' | b'}' | b'[' | b']' => {
                out.span(i, i + 1, Kind::Sign);
                out.bracket(i, c);
                i += 1;
            }
            b'/' if at(b, i, b"//") => {
                out.span(i, n, Kind::Comment);
                return 0;
            }
            b'/' if at(b, i, b"/*") => {
                let Some(e) = find(b, i + 2, b"*/") else {
                    out.span(i, n, Kind::Comment);
                    return St::new(mode::COMMENT, 0, 1).pack();
                };
                out.span(i, e + 2, Kind::Comment);
                i = e + 2;
            }
            b'-' | b'+' | b'.' | b'0'..=b'9' => {
                let e = number_end(b, i + usize::from(!c.is_ascii_digit())).max(i + 1);
                out.span(i, e, Kind::Number);
                i = e;
            }
            c if l.class[c as usize] & START != 0 => {
                let s = i;
                while i < n && l.class[b[i] as usize] & WORD != 0 {
                    i += 1;
                }
                let kind = if b.get(skip_ws(b, i)) == Some(&b':') {
                    Kind::Property
                } else if matches!(&b[s..i], b"true" | b"false" | b"null" | b"NaN" | b"Infinity") {
                    Kind::Value
                } else {
                    Kind::Invalid
                };
                out.span(s, i, kind);
            }
            _ => {
                out.span(i, i + 1, Kind::Sign);
                i += 1;
            }
        }
    }
    0
}

/// A plain value: a number, a date, true or false.
fn scalar_kind(v: &[u8]) -> Kind {
    let low = v.to_ascii_lowercase();
    if matches!(low.as_slice(), b"true" | b"false" | b"null" | b"~" | b"yes" | b"no" | b"on" | b"off" | b"none" | b"inf" | b"nan") {
        return Kind::Value;
    }
    let d = v.strip_prefix(b"-").or(v.strip_prefix(b"+")).unwrap_or(v);
    if d.first().is_some_and(|c| c.is_ascii_digit()) && d.iter().all(|c| c.is_ascii_hexdigit() || b"xXoO._-+:TZe".contains(c)) {
        return Kind::Number;
    }
    Kind::Plain
}

fn yaml<S: Sink>(l: &Lang, b: &[u8], from: usize, st: St, out: &mut S) -> St {
    let n = b.len();
    let mut i = skip_ws(b, from);
    let indent = i - from;
    match st.mode {
        mode::SCALAR if i >= n || indent > st.b as usize || (st.b == 0xFFF && i < n) => {
            out.span(from, n, Kind::String);
            return st;
        }
        mode::STRING => match quoted(b, from, from, st.a as u8, out) {
            Some(e) => i = e,
            None => return st,
        },
        _ => {}
    }
    if from == 0 && indent == 0 && (at(b, 0, b"---") || at(b, 0, b"...")) {
        out.span(0, 3, Kind::Meta);
        i = 3;
    }
    let mut key_at = indent;
    while b.get(i) == Some(&b'-') && matches!(b.get(i + 1), None | Some(b' ')) {
        out.span(i, i + 1, Kind::Sign);
        i = skip_ws(b, i + 1);
        key_at = i - from;
    }
    // `key:` and then a space or nothing.
    if i < n && !matches!(b[i], b'#' | b'{' | b'[' | b'|' | b'>') {
        let mut e = i;
        if matches!(b[i], b'"' | b'\'') {
            e = memchr::memchr(b[i], &b[i + 1..]).map_or(n, |x| i + x + 2);
        }
        while e < n && !(b[e] == b':' && matches!(b.get(e + 1), None | Some(b' ' | b'\t'))) {
            if b[e] == b'#' && e > 0 && b[e - 1] == b' ' {
                e = n;
                break;
            }
            e += 1;
        }
        if e < n {
            out.span(i, e, Kind::Property);
            out.span(e, e + 1, Kind::Sign);
            i = skip_ws(b, e + 1);
        }
    }
    while i < n {
        let c = b[i];
        match c {
            b' ' | b'\t' => i += 1,
            b'#' if i == from || matches!(b[i - 1], b' ' | b'\t') => {
                out.span(i, n, Kind::Comment);
                return St::NONE;
            }
            b'"' | b'\'' => match quoted(b, i, i + 1, c, out) {
                Some(e) => i = e,
                None => return St::new(mode::STRING, c as usize, 0),
            },
            b'{' | b'}' | b'[' | b']' => {
                out.span(i, i + 1, Kind::Sign);
                out.bracket(i, c);
                i += 1;
            }
            b',' => {
                out.span(i, i + 1, Kind::Sign);
                i += 1;
            }
            b'|' | b'>' if b[i + 1..].iter().all(|c| matches!(c, b'-' | b'+' | b' ' | b'0'..=b'9')) => {
                out.span(i, n, Kind::Keyword);
                return St::new(mode::SCALAR, 0, key_at);
            }
            _ => {
                let s = i;
                let sign = matches!(c, b'&' | b'*' | b'!');
                while i < n && !(matches!(b[i], b',' | b'}' | b']') && matches!(b.get(i + 1), None | Some(b' ' | b',' | b'}' | b']'))) {
                    if b[i] == b'#' && b[i - 1] == b' ' || sign && b[i] == b' ' || b[i] == b':' && b.get(i + 1) == Some(&b' ') {
                        break;
                    }
                    i += 1;
                }
                let e = s + b[s..i].trim_ascii_end().len();
                let kind = if sign {
                    Kind::Attribute
                } else if b.get(i) == Some(&b':') {
                    Kind::Property
                } else {
                    match scalar_kind(&b[s..e]) {
                        Kind::Plain => Kind::String,
                        k => k,
                    }
                };
                out.span(s, e, kind);
                if b.get(i) == Some(&b':') {
                    out.span(i, i + 1, Kind::Sign);
                    i += 1;
                }
                i = i.max(s + 1);
            }
        }
    }
    let _ = l;
    St::NONE
}

fn quoted<S: Sink>(b: &[u8], s: usize, mut i: usize, q: u8, out: &mut S) -> Option<usize> {
    while i < b.len() {
        if b[i] == b'\\' && q == b'"' {
            i = escaped(b, i);
            continue;
        }
        if b[i] == q {
            out.span(s, i + 1, Kind::String);
            return Some(i + 1);
        }
        i += 1;
    }
    out.span(s, b.len(), Kind::String);
    None
}

fn ini<S: Sink>(l: &Lang, b: &[u8], st: St, out: &mut S) -> u32 {
    let n = b.len();
    let mut i = skip_ws(b, 0);
    if st.mode == mode::NORMAL && i < n {
        if l.file.line.iter().any(|c| at(b, i, c.as_bytes())) {
            out.span(i, n, Kind::Comment);
            return 0;
        }
        if b[i] == b'[' {
            let close = memchr::memrchr(b']', b).map_or(n, |e| e + 1);
            if b.get(skip_ws(b, close)).is_none_or(|c| matches!(c, b'#' | b';')) && !b[i..close].contains(&b',') {
                out.span(i, close, Kind::Heading);
                out.span(skip_ws(b, close), n, Kind::Comment);
                return 0;
            }
        }
        let quote = matches!(b[i], b'"' | b'\'');
        let from = if quote { memchr::memchr(b[i], &b[i + 1..]).map_or(n, |e| i + e + 2) } else { i };
        let colon = l.name() == "Properties";
        if let Some(e) = b[from.min(n)..].iter().position(|c| *c == b'=' || colon && *c == b':') {
            let e = from + e;
            out.span(i, i + b[i..e].trim_ascii_end().len(), Kind::Property);
            out.span(e, e + 1, Kind::Sign);
            i = skip_ws(b, e + 1);
        }
        if l.name() != "TOML" {
            let v = b[i..].trim_ascii_end();
            let kind = scalar_kind(v);
            if kind != Kind::Plain {
                out.span(i, i + v.len(), kind);
                return 0;
            }
            if !matches!(v.first(), Some(b'"' | b'\'')) {
                out.span(i, i + v.len(), Kind::String);
                return 0;
            }
        }
    }
    code(l, b, if st.mode == mode::NORMAL { i } else { 0 }, st, &mut Data { out, b }).pack()
}

/// In a value there are no names, only `true` and `false`.
struct Data<'a, S: Sink> {
    out: &'a mut S,
    b: &'a [u8],
}
impl<S: Sink> Sink for Data<'_, S> {
    const WANTS: bool = S::WANTS;
    fn span(&mut self, s: usize, e: usize, kind: Kind) {
        let word = kind == Kind::Plain && matches!(&self.b[s..e], b"true" | b"false" | b"inf" | b"nan");
        let key = kind == Kind::Plain && self.b.get(skip_ws(self.b, e)) == Some(&b'=');
        self.out.span(s, e, if word { Kind::Value } else if key { Kind::Property } else { kind });
    }
    fn bracket(&mut self, at: usize, b: u8) {
        self.out.bracket(at, b);
    }
}

fn diff<S: Sink>(b: &[u8], out: &mut S) -> u32 {
    let kind = if b.starts_with(b"+++") || b.starts_with(b"---") || b.starts_with(b"diff ") || b.starts_with(b"index ") {
        Kind::Heading
    } else {
        match b.first() {
            Some(b'+' | b'>') => Kind::Inserted,
            Some(b'-' | b'<') => Kind::Deleted,
            Some(b'@') => Kind::Meta,
            Some(b'#') => Kind::Comment,
            _ => Kind::Plain,
        }
    };
    out.span(0, b.len(), kind);
    0
}

/// Every column has its colour, so the eye finds it again below.
fn csv<S: Sink>(b: &[u8], out: &mut S) -> u32 {
    const COLUMNS: [Kind; 6] = [Kind::Plain, Kind::Function, Kind::String, Kind::Keyword, Kind::Number, Kind::Type];
    let sep = b"\t;,|".iter().copied().find(|s| b.contains(s)).unwrap_or(b',');
    let (mut s, mut col, mut quote) = (0, 0, false);
    for (i, &c) in b.iter().enumerate() {
        if c == b'"' {
            quote = !quote;
        } else if c == sep && !quote {
            out.span(s, i, COLUMNS[col % 6]);
            out.span(i, i + 1, Kind::Sign);
            s = i + 1;
            col += 1;
        }
    }
    out.span(s, b.len(), COLUMNS[col % 6]);
    0
}

// ----- text ------------------------------------------------------------------------------

fn tex<S: Sink>(l: &Lang, b: &[u8], st: St, out: &mut S) -> u32 {
    let n = b.len();
    let mut i = 0;
    let mut math = st.mode == mode::STRING;
    if st.mode == mode::COMMENT {
        out.span(0, n, Kind::Comment);
        return if find(b, 0, b"\\end{comment}").is_some() { 0 } else { st.pack() };
    }
    let mut from = 0;
    while i < n {
        match b[i] {
            b'\\' => {
                if math {
                    out.span(from, i, Kind::String);
                }
                let s = i;
                i += 1;
                while i < n && (b[i].is_ascii_alphabetic() || b[i] == b'@') {
                    i += 1;
                }
                if i == s + 1 {
                    i = escaped(b, s).min(n);
                }
                let env = matches!(&b[s..i], b"\\begin" | b"\\end");
                let part = matches!(&b[s..i], b"\\part" | b"\\chapter" | b"\\section" | b"\\subsection" | b"\\subsubsection" | b"\\paragraph" | b"\\title");
                if env && at(b, i, b"{comment}") && b[s + 1] == b'b' {
                    out.span(s, n, Kind::Comment);
                    return St::new(mode::COMMENT, 0, 1).pack();
                }
                out.span(s, i, if env || part { Kind::Keyword } else { Kind::Function });
                if (env || part) && b.get(i) == Some(&b'{') {
                    let e = find(b, i, b"}").unwrap_or(n);
                    out.span(i, i + 1, Kind::Sign);
                    out.bracket(i, b'{');
                    out.span(i + 1, e, if env { Kind::Type } else { Kind::Heading });
                    i = e;
                }
                from = i;
            }
            b'%' => {
                if math {
                    out.span(from, i, Kind::String);
                }
                out.span(i, n, Kind::Comment);
                return if math { st.pack() } else { 0 };
            }
            b'$' => {
                let two = usize::from(b.get(i + 1) == Some(&b'$'));
                if math {
                    out.span(from, i + 1 + two, Kind::String);
                } else {
                    out.span(i, i + 1 + two, Kind::String);
                }
                i += 1 + two;
                from = i;
                math = !math;
            }
            c @ (b'{' | b'}' | b'[' | b']') => {
                if math {
                    out.span(from, i, Kind::String);
                }
                out.span(i, i + 1, Kind::Sign);
                out.bracket(i, c);
                i += 1;
                from = i;
            }
            _ => i += 1,
        }
    }
    let _ = l;
    if math {
        out.span(from, n, Kind::String);
        return St::new(mode::STRING, 0, 0).pack();
    }
    0
}

const YAML_HOST: u32 = 0x7F;

fn markdown<S: Sink>(l: &Lang, b: &[u8], state: u32, first: bool, out: &mut S) -> u32 {
    let n = b.len();
    let host = state >> HOST;
    let st = St::read(state & 0xFF_FFFF);
    if first && b == b"---" {
        out.span(0, n, Kind::Meta);
        return YAML_HOST << HOST;
    }
    if host == YAML_HOST {
        if b == b"---" || b == b"..." {
            out.span(0, n, Kind::Meta);
            return 0;
        }
        return YAML_HOST << HOST | yaml(l, b, 0, st, out).pack();
    }
    let s = skip_ws(b, 0);
    let rest = &b[s..];
    // A fence; a language in it is read by its own rules.
    if host != 0 || st.mode == mode::FENCE {
        let q = if state & 0x8000_0000 != 0 { b'~' } else { b'`' };
        if rest.len() >= 3 && rest.trim_ascii_end().iter().all(|c| *c == q) {
            out.span(s, n, Kind::Code);
            return 0;
        }
        let inner = host & 0x7F;
        if inner == 0 {
            out.span(0, n, Kind::Code);
            return state;
        }
        let lang = lang::get(LangId(inner as u16 - 1));
        if matches!(lang.engine, Engine::Markdown) {
            return state;
        }
        // What the inner language is in itself has no room here.
        return host << HOST | (read(&lang, b, state & 0xFF_FFFF, out) & 0xFF_FFFF);
    }
    if st.mode == mode::COMMENT {
        let Some(e) = find(b, 0, b"-->") else {
            out.span(0, n, Kind::Comment);
            return st.pack();
        };
        out.span(0, e + 3, Kind::Comment);
        inline(b, e + 3, out);
        return 0;
    }
    if (rest.starts_with(b"```") && !rest[3..].contains(&b'`')) || rest.starts_with(b"~~~") {
        out.span(0, n, Kind::Code);
        let tilde = if rest[0] == b'~' { 0x8000_0000 } else { 0 };
        let hint = std::str::from_utf8(&rest[3..]).unwrap_or("").trim_start_matches(['`', '~']);
        let inner = lang::by_hint(hint).filter(|id| id.0 < 126).map_or(0, |id| id.0 as u32 + 1);
        return tilde | inner << HOST | if inner == 0 { mode::FENCE } else { 0 };
    }
    if rest.starts_with(b"<!--") && find(rest, 0, b"-->").is_none() {
        out.span(s, n, Kind::Comment);
        return St::new(mode::COMMENT, 0, 1).pack();
    }
    let hashes = rest.iter().take_while(|c| **c == b'#').count();
    if (1..=6).contains(&hashes) && matches!(rest.get(hashes), None | Some(b' ' | b'\t')) {
        out.span(s, n, Kind::Heading);
        return 0;
    }
    let mut i = s;
    while b.get(i) == Some(&b'>') {
        out.span(i, i + 1, Kind::Keyword);
        i = skip_ws(b, i + 1);
    }
    // A rule, or the line under a heading.
    if b.len() - i >= 3 && b[i..].iter().all(|c| matches!(c, b'-' | b'*' | b'_' | b'=' | b' ')) {
        out.span(i, n, Kind::Sign);
        return 0;
    }
    let mark = match b.get(i) {
        Some(b'-' | b'*' | b'+') if b.get(i + 1) == Some(&b' ') => 1,
        Some(c) if c.is_ascii_digit() => {
            let d = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            if d <= 9 && matches!(b.get(i + d), Some(b'.' | b')')) && b.get(i + d + 1) == Some(&b' ') { d + 1 } else { 0 }
        }
        _ => 0,
    };
    if mark > 0 {
        out.span(i, i + mark, Kind::Keyword);
        i = skip_ws(b, i + mark);
        if at(b, i, b"[ ]") || at(b, i, b"[x]") || at(b, i, b"[X]") {
            out.span(i, i + 3, Kind::Value);
            i += 3;
        }
    }
    inline(b, i, out);
    0
}

fn inline<S: Sink>(b: &[u8], mut i: usize, out: &mut S) {
    if !S::WANTS {
        return;
    }
    let n = b.len();
    while i < n {
        match b[i] {
            b'\\' => i = escaped(b, i),
            b'`' => {
                let k = b[i..].iter().take_while(|c| **c == b'`').count();
                match find(b, i + k, &b[i..i + k]) {
                    Some(e) => {
                        out.span(i, e + k, Kind::Code);
                        i = e + k;
                    }
                    None => i += k,
                }
            }
            c @ (b'*' | b'_' | b'~') => {
                let k = b[i..].iter().take_while(|x| **x == c).count();
                let open = b.get(i + k).is_some_and(|x| !x.is_ascii_whitespace()) && (c != b'_' || i == 0 || !b[i - 1].is_ascii_alphanumeric());
                let want = if c == b'~' { 2 } else { k.min(3) };
                let end = if open && k <= 3 && (c != b'~' || k == 2) { find(b, i + k, &b[i..i + want]).filter(|e| *e > i + k && !b[e - 1].is_ascii_whitespace()) } else { None };
                match end {
                    Some(e) => {
                        out.span(i, e + want, if c == b'~' { Kind::Comment } else if k == 1 { Kind::Emphasis } else { Kind::Strong });
                        i = e + want;
                    }
                    None => i += k,
                }
            }
            b'!' if b.get(i + 1) == Some(&b'[') => i += 1,
            b'[' => {
                let Some(e) = find(b, i, b"]") else {
                    i += 1;
                    continue;
                };
                let end = match b.get(e + 1) {
                    Some(b'(') => find(b, e, b")").map(|x| x + 1),
                    Some(b'[') => find(b, e + 1, b"]").map(|x| x + 1),
                    Some(b':') => Some(e + 1),
                    _ if at(b, i, b"[[") => find(b, i, b"]]").map(|x| x + 2),
                    _ => None,
                };
                match end {
                    Some(x) => {
                        out.span(i, x, Kind::Link);
                        i = x;
                    }
                    None => i += 1,
                }
            }
            b'<' => match b[i..].iter().position(|c| *c == b'>') {
                Some(e) if at(b, i, b"<!--") => {
                    out.span(i, i + e + 1, Kind::Comment);
                    i += e + 1;
                }
                Some(e) if b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'/') => {
                    let link = b[i..i + e].contains(&b':') && !b[i..i + e].contains(&b' ');
                    out.span(i, i + e + 1, if link { Kind::Link } else { Kind::Tag });
                    i += e + 1;
                }
                _ => i += 1,
            },
            b'h' if (at(b, i, b"http://") || at(b, i, b"https://")) && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) => {
                let s = i;
                while i < n && !matches!(b[i], b' ' | b'\t' | b')' | b'>' | b'"') {
                    i += 1;
                }
                out.span(s, i, Kind::Link);
            }
            _ => i += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parts of a text as `kind:text`, a line after another.
    pub fn show(lang: &str, text: &str) -> Vec<String> {
        let l = lang::get(lang::by_name(lang).unwrap());
        let mut st = FIRST;
        let mut out = vec![];
        for line in text.lines() {
            let p = parts(&l, line, st);
            let mut last = 0;
            for s in &p.spans {
                assert!(s.start >= last && s.end as usize <= line.len(), "{lang}: {line:?} {:?}", p.spans);
                last = s.end;
                if s.kind != Kind::Sign {
                    out.push(format!("{:?}:{}", s.kind, &line[s.start as usize..s.end as usize]));
                }
            }
            let next = advance(&l, line, st);
            let mut again = Parts::default();
            assert_eq!(next, read(&l, line.as_bytes(), st, &mut again), "{lang}: {line:?} is read in two ways");
            st = next;
        }
        out
    }

    fn has(lang: &str, text: &str, want: &[&str]) {
        let got = show(lang, text);
        let mut it = got.iter();
        for w in want {
            assert!(it.any(|g| g == w), "{lang}: no {w} in {got:#?}");
        }
    }

    #[test]
    fn rust() {
        has(
            "Rust",
            "#[derive(Debug)]\npub fn go<'a>(x: &'a str) -> Vec<u8> { // yes\n  let c = '\\n'; let r = r#\"a \"q\" b\n still\"#; println!(\"{}\", x.len(), x.field);\n}\n/* a /* b */ c\n d */ let y = 1..2;",
            &["Attribute:#[derive(Debug)]", "Keyword:pub", "Keyword:fn", "Function:go", "Attribute:'a", "Type:Vec", "Comment:// yes", "Keyword:let", "String:'\\n'", "String:r#\"a \"q\" b", "String: still\"#", "Function:println!", "String:\"{}\"", "Function:len", "Property:field", "Comment:/* a /* b */ c", "Comment: d */", "Keyword:let", "Number:1", "Number:2"],
        );
    }

    #[test]
    fn javascript_templates_and_patterns() {
        has("JavaScript", "const a = `x ${b + `in`} y\nz ${ {a: 1}.a } end`; let r = /a[/]b/gi, q = 4 / 2;", &["Keyword:const", "String:`x ", "String:`in`", "String: y", "String:z ", "Number:1", "String: end`", "Keyword:let", "String:/a[/]b/gi", "Number:4", "Number:2"]);
    }

    #[test]
    fn python_and_shell() {
        has("Python", "#!/usr/bin/python\nclass A(B):\n    \"\"\"doc\n    more\"\"\"\n    @property\n    def run(self): return f\"x{1}\" # c", &["Comment:#!/usr/bin/python", "Keyword:class", "String:\"\"\"doc", "String:    more\"\"\"", "Attribute:@property", "Keyword:def", "Function:run", "Variable:self", "Keyword:return", "String:f\"x{1}\"", "Comment:# c"]);
        has("Shell Script", "FOO=1 git commit -m \"a $FOO ${B:-c}\" # note\ncat <<EOF | grep x\nif text\nEOF\necho a#b", &["Variable:FOO", "Attribute:-m", "String:\"a ", "Variable:$FOO", "Variable:${B:-c}", "Comment:# note", "Function:cat", "Keyword:<<EOF", "Function:grep", "String:if text", "Keyword:EOF", "Function:echo"]);
    }

    #[test]
    fn pages_with_scripts_and_styles() {
        has(
            "HTML",
            "<!-- a\nb --><div class=\"x\"\n id=y>t &amp; u</div>\n<style>\na:hover { color: #fff; }\n</style><script>\nlet a = 1; // x </b>\n</script><p>",
            &["Comment:<!-- a", "Comment:b -->", "Tag:div", "Property:class", "String:\"x\"", "Property:id", "String:y", "Value:&amp;", "Tag:div", "Tag:style", "Tag:a", "Property:color", "Number:#fff", "Tag:style", "Tag:script", "Keyword:let", "Comment:// x </b>", "Tag:script", "Tag:p"],
        );
        has("PHP", "<h1><?php echo $a; ?></h1>\n<?php\nfunction b() {}", &["Tag:h1", "Meta:<?php", "Keyword:echo", "Variable:$a", "Meta:?>", "Tag:h1", "Meta:<?php", "Keyword:function", "Function:b"]);
    }

    #[test]
    fn data() {
        has("JSON", "{\"a\": \"b\", \"c\": [1, true, -2.5e3]}", &["Property:\"a\"", "String:\"b\"", "Property:\"c\"", "Number:1", "Value:true", "Number:-2.5e3"]);
        has("YAML", "a: 1 # c\nlist:\n  - name: \"x\"\n    text: |\n      free: text\n\n      more\n    on: yes\nurl: http://x.y", &["Property:a", "Number:1", "Comment:# c", "Property:list", "Property:name", "String:\"x\"", "Property:text", "Keyword:|", "String:      free: text", "String:      more", "Property:on", "Value:yes", "Property:url", "String:http://x.y"]);
        has("TOML", "[a.b]\nx = \"y\" # c\nz = [1, true]", &["Heading:[a.b]", "Property:x", "String:\"y\"", "Comment:# c", "Property:z", "Number:1", "Value:true"]);
        has("Diff", "--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new", &["Heading:--- a", "Meta:@@ -1 +1 @@", "Deleted:-old", "Inserted:+new"]);
        has("CSS", ".a > b { margin: 0 auto !important; }\n@media print {\n --x: 1px;\n}", &["Type:.a", "Tag:b", "Property:margin", "Number:0", "Value:auto", "Keyword:!important", "Keyword:@media", "Variable:--x", "Number:1px"]);
    }

    #[test]
    fn markdown_with_fences() {
        has(
            "Markdown",
            "---\ntitle: x\n---\n# Head\n- [ ] do **it** and `code` [a](b)\n```rust\nlet x = 1;\n```\n> *q*\n~~~\nplain\n~~~\nend _a_",
            &["Meta:---", "Property:title", "Heading:# Head", "Keyword:-", "Value:[ ]", "Strong:**it**", "Code:`code`", "Link:[a](b)", "Code:```rust", "Keyword:let", "Code:```", "Keyword:>", "Emphasis:*q*", "Code:plain", "Emphasis:_a_"],
        );
    }

    #[test]
    fn nothing_breaks_on_any_text() {
        let mut x = 99u64;
        let mut rand = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n as u64) as usize
        };
        let bits = ["\"", "'", "`", "${", "}", "{", "/*", "*/", "//", "#", "<", ">", "</script>", "<script>", "<?php", "?>", "\\", "r#\"", "\"\"\"", "привет", "日", "👩‍👧", " ", "\t", "a", "Bc", "1.", "..", "e+", "@", "$", ":", "-", "|", "[", "]", "(", ")", "<<EOF", "EOF", "```js", "~~~", "---", "=", "%", "!", "\\begin{x}", "_", "*", "&amp;", ";", ","];
        for l in lang::all() {
            for _ in 0..60 {
                let mut text = String::new();
                for _ in 0..40 {
                    text.push_str(bits[rand(bits.len())]);
                    if rand(8) == 0 {
                        text.push('\n');
                    }
                }
                show(&l.name, &text);
            }
        }
    }
}
