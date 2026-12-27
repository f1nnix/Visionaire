//! What can be set. Kept as JSON: what isn't there is as it was made.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use visionaire_text::edit::{Help, Style};
use visionaire_text::find::{Pair, Query};
use visionaire_text::lang::LangFile;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub name: String,
    /// A language, or empty for all.
    pub scope: String,
    pub text: String,
    pub key: String,
    /// Endings of files that put it in when they are dropped on the text.
    pub drop: String,
}
impl Default for Snippet {
    fn default() -> Snippet {
        Snippet { name: "Snippet".into(), scope: String::new(), text: String::new(), key: String::new(), drop: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // General
    /// restore, new, nothing
    pub startup: String,
    pub keep_unsaved: bool,
    /// ask, reload, keep
    pub on_conflict: String,
    pub in_tabs: bool,
    pub hidden_files: bool,

    // What is shown
    pub line_numbers: bool,
    pub folding: bool,
    pub invisibles: bool,
    pub inv_space: bool,
    pub inv_tab: bool,
    pub inv_eol: bool,
    pub inv_other: bool,
    pub guides: bool,
    pub page_guide: bool,
    pub page_column: u32,
    pub current_line: bool,
    pub wrap: bool,
    pub hang: u32,
    pub overscroll: bool,
    pub status_bar: bool,
    pub status: Vec<String>,

    // How it looks
    pub theme: String,
    /// system, light, dark
    pub look: String,
    /// always, system, off
    pub motion: String,
    pub mono_font: String,
    pub mono_size: f32,
    pub font: String,
    pub font_size: f32,
    pub line_height: f32,
    pub ligatures: bool,
    pub antialias: bool,

    // Editing
    pub spaces: bool,
    pub tab: u32,
    pub detect: bool,
    pub auto_indent: bool,
    pub tab_indents: bool,
    pub pairs: bool,
    pub trim_on_save: bool,
    pub trim_empty: bool,
    pub comment_space: bool,
    pub comment_at_indent: bool,
    pub smart_quotes: bool,
    pub smart_dashes: bool,
    pub links: bool,
    pub spell: bool,
    pub show_pairs: bool,
    pub show_same: bool,
    pub complete_auto: bool,
    pub complete_min: u32,
    pub complete_text: bool,
    pub complete_lang: bool,

    // Files
    pub eol: String,
    pub encoding: String,
    pub bom: bool,
    pub encodings: Vec<String>,
    pub declared: bool,
    pub mark: bool,
    pub syntax: String,
    /// Settings that differ for a kind of language or one of them.
    pub modes: BTreeMap<String, BTreeMap<String, serde_json::Value>>,

    pub snippets: Vec<Snippet>,
    pub keys: BTreeMap<String, String>,

    // Finding
    pub find: Query,
    pub find_wrap: bool,
    pub find_history: Vec<String>,
    pub replace_history: Vec<String>,
    pub multi: BTreeMap<String, Vec<Pair>>,

    // Printing
    pub print_size: f32,
    pub print_numbers: bool,
    pub print_header: String,
    pub print_footer: String,
    pub print_color: bool,

    // Counting letters
    pub count_unit: u32,
    pub count_breaks: bool,
    pub count_spaces: bool,

    pub recent: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        let modes = [("markup", serde_json::json!({"wrap": true})), ("Markdown", serde_json::json!({"wrap": true, "pairs": false}))];
        Settings {
            startup: "restore".into(),
            keep_unsaved: true,
            on_conflict: "ask".into(),
            in_tabs: true,
            hidden_files: false,
            line_numbers: true,
            folding: true,
            invisibles: false,
            inv_space: true,
            inv_tab: true,
            inv_eol: true,
            inv_other: true,
            guides: true,
            page_guide: false,
            page_column: 80,
            current_line: true,
            wrap: true,
            hang: 2,
            overscroll: true,
            status_bar: true,
            status: ["caret", "lines", "letters", "indent", "eol", "encoding", "syntax"].map(String::from).to_vec(),
            theme: "facets".into(),
            look: "system".into(),
            motion: "always".into(),
            mono_font: String::new(),
            mono_size: 13.0,
            font: String::new(),
            font_size: 14.0,
            line_height: 1.4,
            ligatures: false,
            antialias: true,
            spaces: true,
            tab: 4,
            detect: true,
            auto_indent: true,
            tab_indents: true,
            pairs: true,
            trim_on_save: false,
            trim_empty: true,
            comment_space: true,
            comment_at_indent: true,
            smart_quotes: false,
            smart_dashes: false,
            links: true,
            spell: false,
            show_pairs: true,
            show_same: true,
            complete_auto: false,
            complete_min: 3,
            complete_text: true,
            complete_lang: true,
            eol: "LF".into(),
            encoding: "utf-8".into(),
            bom: false,
            encodings: ["windows-1251", "shift_jis", "euc-jp", "gb18030", "big5", "euc-kr", "windows-1252"].map(String::from).to_vec(),
            declared: true,
            mark: true,
            syntax: "Plain Text".into(),
            modes: modes.into_iter().map(|(k, v)| (k.into(), serde_json::from_value(v).unwrap())).collect(),
            snippets: vec![],
            keys: BTreeMap::new(),
            find: Query::default(),
            find_wrap: true,
            find_history: vec![],
            replace_history: vec![],
            multi: BTreeMap::new(),
            print_size: 10.0,
            print_numbers: false,
            print_header: "name".into(),
            print_footer: "page".into(),
            print_color: true,
            count_unit: 0,
            count_breaks: true,
            count_spaces: true,
            recent: vec![],
        }
    }
}

/// What a document of some language follows.
#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub mono: bool,
    pub wrap: bool,
    pub style: Style,
    pub spell: bool,
    pub help: Help,
    pub complete_auto: bool,
}

impl Settings {
    /// Reads what was kept. A value of a wrong kind doesn't lose the others.
    pub fn read(json: &str) -> Settings {
        let Ok(serde_json::Value::Object(kept)) = serde_json::from_str(json) else { return Settings::default() };
        let mut s = Settings::default();
        for (k, v) in kept {
            s.set(&k, v);
        }
        s
    }

    /// Only what differs from how it was made.
    pub fn write(&self) -> String {
        let own = serde_json::to_value(self).unwrap();
        let made = serde_json::to_value(Settings::default()).unwrap();
        let out: serde_json::Map<_, _> = own.as_object().unwrap().iter().filter(|(k, v)| made.get(k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        serde_json::to_string_pretty(&out).unwrap()
    }

    pub fn get(&self, key: &str) -> serde_json::Value {
        serde_json::to_value(self).unwrap().get(key).cloned().unwrap_or_default()
    }

    /// Sets one value; false when there is no such one or it can't be this.
    pub fn set(&mut self, key: &str, v: serde_json::Value) -> bool {
        let mut all = serde_json::to_value(&*self).unwrap();
        let Some(slot) = all.get_mut(key) else { return false };
        *slot = if v.is_null() { serde_json::to_value(Settings::default()).unwrap()[key].clone() } else { v };
        match serde_json::from_value::<Settings>(all) {
            Ok(mut s) => {
                s.tab = s.tab.clamp(1, 16);
                s.mono_size = s.mono_size.clamp(5.0, 96.0);
                s.font_size = s.font_size.clamp(5.0, 96.0);
                s.line_height = s.line_height.clamp(1.0, 3.0);
                s.hang = s.hang.min(16);
                *self = s;
                true
            }
            Err(_) => false,
        }
    }

    pub fn mode(&self, lang: &LangFile) -> Mode {
        let mut m = Mode {
            mono: true,
            wrap: self.wrap,
            style: Style { tab: self.tab as usize, spaces: self.spaces && !lang.tabs },
            spell: self.spell,
            help: Help { pairs: self.pairs, indent: self.auto_indent, quotes: None, dashes: self.smart_dashes },
            complete_auto: self.complete_auto,
        };
        let mut quotes = self.smart_quotes;
        let kind = if lang.kind.is_empty() { "code" } else { &lang.kind };
        for of in [kind, &lang.name].into_iter().filter_map(|k| self.modes.get(k)) {
            for (k, v) in of {
                let b = v.as_bool();
                match (k.as_str(), b) {
                    ("mono", Some(b)) => m.mono = b,
                    ("wrap", Some(b)) => m.wrap = b,
                    ("spaces", Some(b)) => m.style.spaces = b,
                    ("spell", Some(b)) => m.spell = b,
                    ("pairs", Some(b)) => m.help.pairs = b,
                    ("smart_quotes", Some(b)) => quotes = b,
                    ("smart_dashes", Some(b)) => m.help.dashes = b,
                    ("complete_auto", Some(b)) => m.complete_auto = b,
                    ("tab", _) => m.style.tab = v.as_u64().map_or(m.style.tab, |n| n.clamp(1, 16) as usize),
                    _ => {}
                }
            }
        }
        if quotes {
            m.help.quotes = Some(["“", "”", "‘", "’"].map(String::from));
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_and_read() {
        let mut s = Settings::default();
        assert_eq!(s.write(), "{}");
        assert!(s.set("tab", 2.into()));
        assert!(!s.set("tab", "wide".into()));
        assert!(!s.set("no such", 2.into()));
        assert_eq!(s.write(), "{\n  \"tab\": 2\n}");
        assert_eq!(Settings::read("{\"tab\": 2, \"wrap\": 7, \"x\": 1}"), s);
        assert!(s.set("tab", serde_json::Value::Null));
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn modes() {
        let s = Settings { wrap: false, ..Settings::default() };
        let md = LangFile { name: "Markdown".into(), kind: "markup".into(), ..LangFile::default() };
        assert!(s.mode(&md).wrap && !s.mode(&md).help.pairs);
        let make = LangFile { name: "Makefile".into(), tabs: true, ..LangFile::default() };
        assert!(!s.mode(&make).wrap && !s.mode(&make).style.spaces);
    }
}
