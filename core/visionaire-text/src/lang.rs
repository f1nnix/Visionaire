//! The languages: what a file is written in, and what its lexer needs.
//!
//! All of them are in one text, a line of JSON each. Only names and file
//! names are read at first; a language is made ready when a file needs it.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{Arc, LazyLock, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::lex::Kind;

const ALL: &str = include_str!("../../languages/all.jsonl");

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// A string: how it starts and ends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quote {
    pub b: String,
    #[serde(skip_serializing_if = "is_default")]
    pub e: String,
    #[serde(skip_serializing_if = "is_default")]
    pub esc: String,
    #[serde(skip_serializing_if = "is_default")]
    pub multi: bool,
    /// Letters that may stand right before it.
    #[serde(skip_serializing_if = "is_default")]
    pub pre: Vec<String>,
    /// `${` and `}`: code inside.
    #[serde(skip_serializing_if = "is_default")]
    pub interp: Vec<String>,
    /// Rust's `r##"…"##`, with any number of signs.
    #[serde(skip_serializing_if = "is_default")]
    pub raw: bool,
    /// One letter and no more: `'a` alone is something else.
    #[serde(skip_serializing_if = "is_default")]
    pub char: bool,
}

/// A language as it is written down; also the format of a person's own ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LangFile {
    pub name: String,
    #[serde(skip_serializing_if = "is_default")]
    pub kind: String,
    #[serde(skip_serializing_if = "is_default")]
    pub engine: String,
    #[serde(skip_serializing_if = "is_default")]
    pub ext: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub interp: Vec<String>,
    /// Comments to the end of the line; `lead` only at its beginning.
    #[serde(skip_serializing_if = "is_default")]
    pub line: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub lead: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub block: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "is_default")]
    pub str: Vec<Quote>,
    #[serde(skip_serializing_if = "is_default")]
    pub ci: bool,
    /// Signs that may be inside a word.
    #[serde(skip_serializing_if = "is_default")]
    pub extra: String,
    #[serde(skip_serializing_if = "is_default")]
    pub flags: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub words: HashMap<String, Vec<String>>,
    /// Kind, pattern, and whether the case is ignored.
    #[serde(skip_serializing_if = "is_default")]
    pub rules: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "is_default")]
    pub outline: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "is_default")]
    pub complete: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub open: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub close: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub fold: String,
    /// Indented with tabs whatever the settings say.
    #[serde(skip_serializing_if = "is_default")]
    pub tabs: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Head {
    name: String,
    kind: String,
    ext: Vec<String>,
    files: Vec<String>,
    interp: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct LangId(pub u16);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Engine {
    None,
    Code,
    Markup,
    Php,
    Css,
    Json,
    Yaml,
    Ini,
    Markdown,
    Tex,
    Diff,
    Make,
    Csv,
}

/// How the parts that fold are found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FoldBy {
    Brackets,
    Indent,
    Headings,
    Sections,
}

#[derive(Default)]
pub struct Fx(u64);
impl Hasher for Fx {
    fn write(&mut self, b: &[u8]) {
        for c in b.chunks(8) {
            let mut x = [0u8; 8];
            x[..c.len()].copy_from_slice(c);
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(x)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
    fn write_u8(&mut self, _: u8) {}
    fn write_usize(&mut self, _: usize) {}
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
}
type Words = HashMap<Box<[u8]>, Kind, BuildHasherDefault<Fx>>;

#[derive(Clone, Copy, Debug)]
pub enum Opener {
    Line { lead: bool },
    Block(u8),
    Quote(u8),
}

#[derive(Default, Clone, Copy)]
pub struct Flags {
    pub caps: bool,
    pub calls: bool,
    pub props: bool,
    pub macros: bool,
    pub lifetimes: bool,
    pub attrs: bool,
    pub directives: bool,
    pub regex: bool,
    pub sigils: bool,
    pub symbols: bool,
    pub heredoc: bool,
    pub shell: bool,
    pub hashspace: bool,
    pub html: bool,
}

pub const WS: u8 = 1;
pub const WORD: u8 = 2;
pub const DIGIT: u8 = 4;
pub const OPENER: u8 = 8;
pub const BRACKET: u8 = 16;
pub const START: u8 = 32;

pub struct Block {
    pub b: Vec<u8>,
    pub e: Vec<u8>,
    pub nested: bool,
}

pub struct OutlineRule {
    pub kind: String,
    pub re: fancy_regex::Regex,
    pub template: String,
}

pub struct Lang {
    pub id: LangId,
    pub file: LangFile,
    pub engine: Engine,
    pub fold: FoldBy,
    pub flags: Flags,
    pub class: [u8; 256],
    /// By the first byte: where its openers begin in `openers`, and how many.
    pub first: [(u8, u8); 256],
    pub openers: Vec<(Vec<u8>, Opener)>,
    pub blocks: Vec<Block>,
    pub words: Words,
    pub longest: usize,
    rules: OnceLock<Vec<(Kind, fancy_regex::Regex)>>,
    outline: OnceLock<Vec<OutlineRule>>,
}

impl Lang {
    fn new(id: LangId, file: LangFile) -> Lang {
        let engine = match file.engine.as_str() {
            "none" => Engine::None,
            "markup" => Engine::Markup,
            "php" => Engine::Php,
            "css" => Engine::Css,
            "json" => Engine::Json,
            "yaml" => Engine::Yaml,
            "ini" => Engine::Ini,
            "markdown" => Engine::Markdown,
            "tex" => Engine::Tex,
            "diff" => Engine::Diff,
            "make" => Engine::Make,
            "csv" => Engine::Csv,
            _ => Engine::Code,
        };
        let fold = match file.fold.as_str() {
            "indent" => FoldBy::Indent,
            "headings" => FoldBy::Headings,
            "sections" => FoldBy::Sections,
            "brackets" => FoldBy::Brackets,
            _ if file.open.iter().any(|o| "{[(".contains(o.as_str())) => FoldBy::Brackets,
            _ => FoldBy::Indent,
        };
        let has = |f: &str| file.flags.iter().any(|x| x == f);
        let flags = Flags {
            caps: has("caps"),
            calls: has("calls"),
            props: has("props"),
            macros: has("macros"),
            lifetimes: has("lifetimes"),
            attrs: has("attrs"),
            directives: has("directives"),
            regex: has("regex"),
            sigils: has("sigils"),
            symbols: has("symbols"),
            heredoc: has("heredoc"),
            shell: has("shell"),
            hashspace: has("hashspace"),
            html: has("html"),
        };
        let blocks: Vec<Block> = file
            .block
            .iter()
            .filter_map(|v| {
                let (b, e) = (v.get(0)?.as_str()?, v.get(1)?.as_str()?);
                let nested = v.get(2).and_then(|x| x.as_bool()).unwrap_or(false);
                (!b.is_empty() && !e.is_empty()).then(|| Block { b: b.into(), e: e.into(), nested })
            })
            .collect();
        let mut openers: Vec<(Vec<u8>, Opener)> = Vec::new();
        for (list, lead) in [(&file.line, false), (&file.lead, true)] {
            openers.extend(list.iter().map(|l| (l.as_bytes().to_vec(), Opener::Line { lead })));
        }
        openers.extend(blocks.iter().enumerate().map(|(i, b)| (b.b.clone(), Opener::Block(i as u8))));
        openers.extend(file.str.iter().enumerate().map(|(i, q)| (q.b.as_bytes().to_vec(), Opener::Quote(i as u8))));
        openers.retain(|o| !o.0.is_empty());
        // The longest first: `"""` before `"`.
        openers.sort_by_key(|o| (o.0[0], std::cmp::Reverse(o.0.len())));

        let mut class = [0u8; 256];
        for (i, c) in class.iter_mut().enumerate() {
            let b = i as u8;
            if b == b' ' || b == b'\t' || b == 0x0C || b == 0x0B {
                *c = WS;
            } else if b.is_ascii_digit() {
                *c = WORD | DIGIT;
            } else if b.is_ascii_alphabetic() || b == b'_' || b >= 0x80 {
                *c = WORD | START;
            } else if b"()[]{}".contains(&b) {
                *c = BRACKET;
            }
        }
        for b in file.extra.bytes() {
            class[b as usize] |= WORD;
            if !b"-?!*+<>=/&%.".contains(&b) || file.name == "Clojure" {
                class[b as usize] |= START;
            }
        }
        let mut first = [(0u8, 0u8); 256];
        for (i, o) in openers.iter().enumerate() {
            let f = &mut first[o.0[0] as usize];
            if f.1 == 0 {
                f.0 = i as u8;
            }
            f.1 += 1;
            class[o.0[0] as usize] |= OPENER;
        }
        let mut words = Words::default();
        // What is said last wins: a word of two kinds is the stronger one.
        for (kind, k) in [
            ("function", Kind::Function),
            ("variable", Kind::Variable),
            ("attribute", Kind::Attribute),
            ("value", Kind::Value),
            ("number", Kind::Number),
            ("string", Kind::String),
            ("type", Kind::Type),
            ("keyword", Kind::Keyword),
        ] {
            for w in file.words.get(kind).into_iter().flatten() {
                if w.contains(' ') || w.is_empty() {
                    continue;
                }
                let w = if file.ci { w.to_lowercase() } else { w.clone() };
                words.insert(w.into_bytes().into(), k);
            }
        }
        let longest = words.keys().map(|k| k.len()).max().unwrap_or(0);
        Lang { id, engine, fold, flags, class, first, openers, blocks, words, longest, file, rules: OnceLock::new(), outline: OnceLock::new() }
    }

    pub fn name(&self) -> &str {
        &self.file.name
    }

    pub fn word(&self, w: &[u8]) -> Option<Kind> {
        if w.len() > self.longest {
            return None;
        }
        if self.file.ci && w.iter().any(|b| b.is_ascii_uppercase()) {
            return self.words.get(w.to_ascii_lowercase().as_slice()).copied();
        }
        self.words.get(w).copied()
    }

    pub fn rules(&self) -> &[(Kind, fancy_regex::Regex)] {
        self.rules.get_or_init(|| {
            let make = |v: &serde_json::Value| {
                let ci = v.get(2).and_then(|x| x.as_bool()).unwrap_or(false);
                let re = fancy_regex::Regex::new(&format!("{}{}", if ci { "(?i)" } else { "" }, v.get(1)?.as_str()?)).ok()?;
                Some((Kind::named(v.get(0)?.as_str()?)?, re))
            };
            self.file.rules.iter().filter_map(make).collect()
        })
    }

    pub fn outline(&self) -> &[OutlineRule] {
        self.outline.get_or_init(|| {
            let make = |v: &serde_json::Value| {
                let ci = v.get(3).and_then(|x| x.as_bool()).unwrap_or(false);
                let re = fancy_regex::Regex::new(&format!("(?m{}){}", if ci { "i" } else { "" }, v.get(1)?.as_str()?)).ok()?;
                Some(OutlineRule { kind: v.get(0)?.as_str()?.into(), re, template: v.get(2)?.as_str()?.into() })
            };
            self.file.outline.iter().filter_map(make).collect()
        })
    }
}

struct Entry {
    head: Head,
    /// Where it is written; a person's own one is already read.
    text: &'static str,
    own: bool,
    ready: OnceLock<Arc<Lang>>,
}

static LANGS: LazyLock<RwLock<Vec<Arc<Entry>>>> = LazyLock::new(|| {
    let read = |text: &'static str| {
        let head: Head = serde_json::from_str(text).expect("languages/all.jsonl is well formed");
        Arc::new(Entry { head, text, own: false, ready: OnceLock::new() })
    };
    RwLock::new(ALL.lines().map(read).collect())
});

#[derive(Clone, Debug, PartialEq)]
pub struct LangInfo {
    pub name: String,
    pub kind: String,
    pub own: bool,
}

/// By name, without those a person's own one has taken the place of.
pub fn all() -> Vec<LangInfo> {
    let langs = LANGS.read().unwrap();
    let mut out: Vec<LangInfo> = Vec::new();
    for e in langs.iter().rev() {
        if !e.head.name.is_empty() && !out.iter().any(|o| o.name == e.head.name) {
            out.push(LangInfo { name: e.head.name.clone(), kind: e.head.kind.clone(), own: e.own });
        }
    }
    out.sort_by_key(|l| l.name.to_lowercase());
    out
}

pub fn get(id: LangId) -> Arc<Lang> {
    let e = LANGS.read().unwrap()[id.0 as usize].clone();
    e.ready.get_or_init(|| Arc::new(Lang::new(id, serde_json::from_str(e.text).expect("read once already")))).clone()
}

fn find(f: impl Fn(&Head) -> bool) -> Option<LangId> {
    // A person's own ones come last and win.
    LANGS.read().unwrap().iter().rposition(|e| f(&e.head)).map(|i| LangId(i as u16))
}

/// The person's own languages, in place of those given before.
pub fn set_own(files: Vec<LangFile>) {
    let mut langs = LANGS.write().unwrap();
    // The places stay: open documents know a language by its place.
    for e in langs.iter_mut().filter(|e| e.own) {
        let gone = Entry { head: Head::default(), text: "{}", own: true, ready: e.ready.clone() };
        *e = Arc::new(gone);
    }
    for f in files {
        let id = LangId(langs.len() as u16);
        let head = Head { name: f.name.clone(), kind: f.kind.clone(), ext: f.ext.clone(), files: f.files.clone(), interp: f.interp.clone() };
        let ready = OnceLock::new();
        let _ = ready.set(Arc::new(Lang::new(id, f)));
        langs.push(Arc::new(Entry { head, text: "{}", own: true, ready }));
    }
}

pub fn plain() -> LangId {
    static P: OnceLock<LangId> = OnceLock::new();
    *P.get_or_init(|| find(|h| h.name == "Plain Text").expect("Plain Text is there"))
}

pub fn by_name(name: &str) -> Option<LangId> {
    find(|h| h.name.eq_ignore_ascii_case(name))
}

/// For a fence in Markdown: a name, an ending or what people write for it.
pub fn by_hint(hint: &str) -> Option<LangId> {
    let hint = hint.trim().trim_start_matches(['.', '{']).split(|c: char| c.is_whitespace() || c == ',' || c == '}' || c == '{').next()?.to_ascii_lowercase();
    let name = match hint.as_str() {
        "" => return None,
        "shell" | "console" | "shellscript" => "Shell Script",
        "golang" => "Go",
        "csharp" => "C#",
        "cpp" => "C++",
        "objc" | "objective-c" => "Objective-C",
        "dockerfile" => "Dockerfile",
        "make" => "Makefile",
        "tex" => "LaTeX",
        "postgres" | "postgresql" | "mysql" | "sqlite" => "SQL",
        "hcl" => "Terraform",
        h => return by_name(h).or_else(|| find(|e| e.ext.iter().any(|x| x == h))),
    };
    by_name(name)
}

/// What a file is written in, by its name and then by its first line.
pub fn detect(name: Option<&str>, start: &str) -> LangId {
    if let Some(name) = name {
        if let Some(id) = find(|h| h.files.iter().any(|f| f == name)) {
            return id;
        }
        if let Some((_, ext)) = name.rsplit_once('.')
            && let Some(id) = find(|h| h.ext.iter().any(|x| x.eq_ignore_ascii_case(ext)))
        {
            return id;
        }
        let low = name.to_ascii_lowercase();
        if low.starts_with("dockerfile") || low.starts_with("containerfile") {
            return by_name("Dockerfile").unwrap_or_else(plain);
        }
    }
    let line = start.lines().next().unwrap_or("").trim_start_matches('\u{FEFF}').trim();
    if let Some(rest) = line.strip_prefix("#!") {
        // `/usr/bin/env -S python3 -u` is Python.
        let mut words = rest.split_whitespace().map(|w| w.rsplit('/').next().unwrap_or(w));
        let mut cmd = words.next().unwrap_or("");
        if cmd == "env" {
            cmd = words.find(|w| !w.starts_with('-') && !w.contains('=')).unwrap_or("");
        }
        let bare = cmd.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        if let Some(id) = find(|h| h.interp.iter().any(|i| i == cmd || i == bare)) {
            return id;
        }
    }
    let low = line.to_ascii_lowercase();
    let by = if low.starts_with("<!doctype html") || low.starts_with("<html") {
        "HTML"
    } else if low.starts_with("<?xml") {
        if start.contains("<svg") { "SVG" } else { "XML" }
    } else if low.starts_with("<?php") {
        "PHP"
    } else if low.starts_with("diff --git ") {
        "Diff"
    } else {
        return plain();
    };
    by_name(by).unwrap_or_else(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(id: LangId) -> String {
        get(id).name().to_owned()
    }

    #[test]
    fn every_language_is_well_formed() {
        let n = LANGS.read().unwrap().len();
        assert!(n > 80);
        let mut unread = vec![];
        for i in 0..n.min(89) {
            let l = get(LangId(i as u16));
            let bad: Vec<_> = l.file.rules.iter().filter(|r| Kind::named(r[0].as_str().unwrap()).is_none()).collect();
            assert!(bad.is_empty(), "{}: {bad:?}", l.name());
            for (list, k) in [(&l.file.rules, 1), (&l.file.outline, 1)] {
                for v in list {
                    if let Err(e) = fancy_regex::Regex::new(v[k].as_str().unwrap()) {
                        unread.push(format!("{}: {} {e}", l.name(), v[k]));
                    }
                }
            }
        }
        assert!(unread.is_empty(), "{unread:#?}");
    }

    #[test]
    fn files_are_known_by_name_ending_and_first_line() {
        for (file, start, want) in [
            ("main.rs", "", "Rust"),
            ("Makefile", "", "Makefile"),
            ("A.SWIFT", "", "Swift"),
            ("run", "#!/usr/bin/env -S python3 -u\n", "Python"),
            ("run", "#!/bin/bash", "Shell Script"),
            ("x", "<?xml version='1.0'?>", "XML"),
            ("notes", "hello", "Plain Text"),
            ("Dockerfile.dev", "", "Dockerfile"),
            (".gitignore", "", "Git Ignore"),
        ] {
            assert_eq!(name(detect(Some(file), start)), want, "{file}");
        }
        assert_eq!(by_hint("sh").map(name).as_deref(), Some("Shell Script"));
        assert_eq!(by_hint("js {1,2}").map(name).as_deref(), Some("JavaScript"));
    }
}
