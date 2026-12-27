//! What a window shows, besides the text: made anew after each event, and
//! the shell changes only what differs.

use std::hash::Hasher;
use std::path::{Path, PathBuf};

use visionaire_text::extra;

use crate::model::{Document, Model, Window};
use crate::palette::short;
use crate::run::style_text;
use crate::tr::{t, tf};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct TabState {
    pub id: u32,
    pub title: String,
    pub tip: String,
    pub changed: bool,
    pub gone: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct StatusItem {
    pub id: String,
    pub text: String,
    pub tip: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct FindState {
    /// 0 closed, 1 find, 2 replace
    pub bar: u32,
    pub text: String,
    pub with: String,
    pub regex: bool,
    pub case: bool,
    pub word: bool,
    pub loose: bool,
    pub in_selection: bool,
    pub count: u64,
    /// Which one is selected, from 1; 0 none.
    pub now: u64,
    pub error: String,
}

/// How a view draws its text.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EditorState {
    pub view: u32,
    pub doc: u32,
    pub revision: u64,
    pub mono: bool,
    pub wrap: bool,
    pub spell: bool,
    pub locked: bool,
    pub loading: bool,
    pub lexing: bool,
    pub tab: u32,
    pub top: f32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct WindowState {
    pub id: u32,
    pub title: String,
    pub path: String,
    pub changed: bool,
    pub locked: bool,
    pub tabs: Vec<TabState>,
    pub tab: u32,
    pub panes: Vec<EditorState>,
    pub active: u32,
    pub vertical: bool,
    pub side: String,
    pub folder: String,
    pub folder_name: String,
    pub inspector: String,
    pub find: FindState,
    pub status: Vec<StatusItem>,
    pub palette: String,
    /// Another number says that the list has to be read again.
    pub tree_stamp: u64,
    pub outline_stamp: u64,
    pub hits_stamp: u64,
    pub warnings_stamp: u64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct TreeRow {
    pub path: String,
    pub name: String,
    pub depth: u32,
    pub dir: bool,
    pub open: bool,
    pub picked: bool,
    pub current: bool,
    pub changed: bool,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct OutlineRow {
    pub title: String,
    pub kind: String,
    pub depth: u32,
    pub start: u64,
    pub line: u64,
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct HitRow {
    /// A file, or a place in the file above it.
    pub file: u32,
    pub hit: Option<u32>,
    pub title: String,
    pub detail: String,
    pub from: u32,
    pub to: u32,
    pub open: bool,
    pub line: u64,
}

fn stamp(of: impl std::hash::Hash) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    of.hash(&mut h);
    // Never 0: that is a list nobody sees.
    h.finish() | 1
}

fn digits(n: usize) -> String {
    // 12 345: a thin space between thousands.
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

pub fn size(n: u64) -> String {
    match n {
        0..1000 => format!("{n} B"),
        1000..1_000_000 => format!("{:.1} KB", n as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.2} GB", n as f64 / 1e9),
    }
}

/// Texts longer than this aren't counted at every step.
const LONG: usize = 200_000;

fn status(m: &Model, d: &Document, view: u32) -> Vec<StatusItem> {
    let v = &m.views[&view].view;
    let s = v.main_sel();
    let text = &d.doc.text;
    let line = text.line_of(s.head);
    let start = text.line_start(line);
    let column = if s.head - start < 10_000 { extra::letters(&text.slice(start..s.head)) } else { s.head - start } + 1;
    let picked: usize = v.sels.iter().map(|s| s.range().len()).sum();
    let item = |id: &str, text: String, tip: &str| StatusItem { id: id.into(), text, tip: t(tip) };
    let of = |now: Option<usize>, all: Option<usize>, word: &str| match (now, all) {
        (Some(n), Some(a)) if picked > 0 => tf(&format!("{word}: {{}} of {{}}"), &[&digits(n), &digits(a)]),
        (_, Some(a)) => tf(&format!("{word}: {{}}"), &[&digits(a)]),
        _ => tf(&format!("{word}: {{}}"), &["…"]),
    };
    let sum = |f: &dyn Fn(&str) -> usize| (picked > 0 && picked < LONG && v.sels.len() < 1000).then(|| v.sels.iter().map(|s| f(&text.slice(s.range()))).sum::<usize>());
    // The first count of a short text is made at once.
    let counts = d.counts.or_else(|| (text.len() < LONG && !d.loading).then(|| extra::count(text, 0..text.len(), &Default::default())));
    m.settings
        .status
        .iter()
        .filter_map(|id| {
            Some(match id.as_str() {
                "caret" => {
                    let more = if v.sels.len() > 1 { format!(" · {}", tf("{} carets", &[&digits(v.sels.len())])) } else { String::new() };
                    item(id, format!("{}:{}{more}", digits(line + 1), digits(column)), "Go to Line…")
                }
                "lines" => {
                    let now = v.sels.iter().map(|s| text.line_of(s.range().end) - text.line_of(s.range().start) + 1).sum();
                    item(id, of((picked > 0).then_some(now), Some(text.lines()), "Lines"), "")
                }
                "letters" => item(id, of(sum(&extra::letters), counts.map(|c| c.letters), "Characters"), ""),
                "words" => item(id, of(sum(&extra::words), counts.map(|c| c.words), "Words"), ""),
                "place" => item(id, tf("Place: {}", &[&digits(text.to16(s.head))]), ""),
                "size" => item(id, size(text.len() as u64), "Size of the text"),
                "indent" => item(id, style_text(d.mode.style), "Indentation"),
                "eol" => item(id, d.doc.eol.name().into(), "Line Endings"),
                "encoding" => item(id, format!("{}{}", encoding_name(d.encoding.id), if d.bom { " BOM" } else { "" }), "Text Encoding"),
                "syntax" => item(id, syntax_name(d.doc.lang.name()), "Syntax"),
                _ => return None,
            })
        })
        .collect()
}

/// Names of languages are the same everywhere, but this one is a word.
pub fn syntax_name(name: &str) -> String {
    if name == "Plain Text" { t(name) } else { name.into() }
}

pub fn encoding_name(id: &str) -> String {
    match id {
        "macintosh" => "Mac Roman".into(),
        "x-mac-cyrillic" => "Mac Cyrillic".into(),
        "shift_jis" => "Shift JIS".into(),
        i if i.starts_with("windows-") => format!("Windows-{}", &i[8..]),
        i => i.to_uppercase(),
    }
}

fn tab_titles(m: &Model, w: &Window) -> Vec<TabState> {
    let docs: Vec<&Document> = w.tabs.iter().map(|t| &m.docs[&t.doc]).collect();
    w.tabs
        .iter()
        .zip(&docs)
        .map(|(t, d)| {
            let name = d.name();
            // Two files of one name say which folder they are in.
            let twin = docs.iter().any(|o| o.id != d.id && o.name() == name);
            let dir = d.path.as_ref().and_then(|p| p.parent()).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            TabState {
                id: t.id,
                title: match dir {
                    Some(f) if twin => format!("{name} — {f}"),
                    _ => name,
                },
                tip: d.path.as_ref().map_or(String::new(), |p| short(Some(p), None)),
                changed: d.is_changed(),
                gone: d.gone,
            }
        })
        .collect()
}

pub fn window(m: &Model, id: u32) -> Option<WindowState> {
    let w = m.windows.iter().find(|w| w.id == id)?;
    let tab = w.tab()?;
    let view = w.view()?;
    let d = m.docs.get(&tab.doc)?;
    let v = &m.views[&view].view;
    let found = d.found.as_ref();
    let sel = v.main_sel().range();
    let now = found.map_or(0, |f| f.ranges.binary_search_by_key(&sel.start, |r| r.start).ok().filter(|i| f.ranges[*i] == sel && !sel.is_empty()).map_or(0, |i| i + 1));
    Some(WindowState {
        id,
        title: d.name(),
        path: d.path.as_ref().map_or(String::new(), |p| p.display().to_string()),
        changed: d.is_changed(),
        locked: d.locked,
        tabs: tab_titles(m, w),
        tab: tab.id,
        panes: tab
            .panes
            .iter()
            .map(|v| EditorState {
                view: *v,
                doc: d.id,
                revision: d.doc.revision,
                mono: d.mode.mono,
                wrap: d.mode.wrap,
                spell: d.mode.spell,
                locked: !d.can_edit(),
                loading: d.loading,
                lexing: d.doc.is_lexing(),
                tab: d.mode.style.tab as u32,
                top: m.views[v].top,
            })
            .collect(),
        active: view,
        vertical: tab.vertical,
        side: w.side.clone(),
        folder: w.folder.as_ref().map_or(String::new(), |f| f.display().to_string()),
        folder_name: w.folder.as_ref().map_or(String::new(), |f| f.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned())),
        inspector: w.inspector.clone(),
        find: FindState {
            bar: w.bar,
            text: m.find.text.clone(),
            with: m.with.clone(),
            regex: m.find.regex,
            case: m.find.case,
            word: m.find.word,
            loose: m.find.loose,
            in_selection: m.in_selection,
            count: found.map_or(0, |f| f.ranges.len() as u64),
            now: now as u64,
            error: found.and_then(|f| f.error.clone()).unwrap_or_default(),
        },
        status: if m.settings.status_bar { status(m, d, view) } else { vec![] },
        palette: w.palette.as_ref().map_or(String::new(), |p| p.mode.clone()),
        tree_stamp: if w.side == "files" {
            let changed: Vec<&PathBuf> = m.docs.values().filter(|d| d.is_changed()).filter_map(|d| d.path.as_ref()).collect();
            stamp((m.stamps[0], &w.folder, &w.tree.open, &w.tree.picked, &d.path, changed, m.settings.hidden_files))
        } else {
            0
        },
        outline_stamp: if w.inspector == "outline" { stamp((m.stamps[2], d.id, d.outline.len(), d.outline.partition_point(|i| i.start <= v.main_sel().head))) } else { 0 },
        hits_stamp: if w.side == "find" { stamp((m.stamps[1], &w.folder, &w.hits.closed, w.hits.running, &w.hits.query.text, w.hits.hits.len())) } else { 0 },
        warnings_stamp: if w.inspector == "warnings" { stamp((d.id, d.doc.revision, d.missing.len(), d.eols.len(), d.encoding.id)) } else { 0 },
    })
}

pub fn tree(m: &Model, id: u32) -> Vec<TreeRow> {
    let Some(w) = m.windows.iter().find(|w| w.id == id) else { return vec![] };
    let Some(root) = &w.folder else { return vec![] };
    let current = w.tab().and_then(|t| m.docs[&t.doc].path.clone());
    let changed: Vec<&PathBuf> = m.docs.values().filter(|d| d.is_changed()).filter_map(|d| d.path.as_ref()).collect();
    let mut out = vec![];
    fn walk(m: &Model, w: &Window, dir: &Path, depth: u32, current: &Option<PathBuf>, changed: &[&PathBuf], out: &mut Vec<TreeRow>) {
        for e in w.tree.dirs.get(dir).into_iter().flatten() {
            if (e.hidden && !m.settings.hidden_files) || out.len() > 50_000 {
                continue;
            }
            let open = e.dir && w.tree.open.contains(&e.path);
            out.push(TreeRow {
                path: e.path.display().to_string(),
                name: e.name.clone(),
                depth,
                dir: e.dir,
                open,
                picked: w.tree.picked.as_ref() == Some(&e.path),
                current: current.as_ref() == Some(&e.path),
                changed: changed.contains(&&e.path),
                hidden: e.hidden,
            });
            if open {
                walk(m, w, &e.path, depth + 1, current, changed, out);
            }
        }
    }
    walk(m, w, root, 0, &current, &changed, &mut out);
    out
}

pub fn outline(m: &Model, id: u32) -> Vec<OutlineRow> {
    let Some(w) = m.windows.iter().find(|w| w.id == id) else { return vec![] };
    let Some(view) = w.view() else { return vec![] };
    let Some(d) = m.doc_of(view) else { return vec![] };
    let at = m.views[&view].view.main_sel().head;
    let now = d.outline.partition_point(|i| i.start <= at).checked_sub(1);
    d.outline
        .iter()
        .enumerate()
        .map(|(k, i)| OutlineRow { title: i.title.clone(), kind: i.kind.clone(), depth: i.depth as u32, start: i.start as u64, line: d.doc.text.line_of(i.start) as u64 + 1, current: Some(k) == now })
        .collect()
}

pub fn hits(m: &Model, id: u32) -> Vec<HitRow> {
    let Some(w) = m.windows.iter().find(|w| w.id == id) else { return vec![] };
    let mut out = vec![];
    for (i, f) in w.hits.hits.iter().enumerate() {
        let open = !w.hits.closed.contains(&f.path);
        out.push(HitRow {
            file: i as u32,
            title: f.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            detail: short(f.path.parent(), w.folder.as_deref()),
            open,
            line: f.hits.len() as u64,
            ..HitRow::default()
        });
        if open {
            out.extend(f.hits.iter().enumerate().map(|(k, h)| HitRow { file: i as u32, hit: Some(k as u32), title: h.text.clone(), from: h.from as u32, to: h.to as u32, line: h.line as u64 + 1, ..HitRow::default() }));
        }
    }
    out
}

/// Lines of the inspector: a name and what it is. An empty name is a heading.
pub fn info(m: &Model, id: u32) -> Vec<(String, String)> {
    let Some(w) = m.windows.iter().find(|w| w.id == id) else { return vec![] };
    let Some(view) = w.view() else { return vec![] };
    let Some(d) = m.doc_of(view) else { return vec![] };
    let s = m.views[&view].view.main_sel();
    let text = &d.doc.text;
    let mut out: Vec<(String, String)> = vec![];
    let mut add = |k: &str, v: String| out.push((if k.is_empty() { String::new() } else { t(k) }, v));
    add("", t("File"));
    if d.path.is_some() {
        add("Created", format!("@{}", d.created));
        add("Changed", format!("@{}", d.modified));
        add("Size", size(d.size));
        add("Where", d.path.as_ref().map_or(String::new(), |p| short(p.parent(), None)));
    } else {
        add("Size", size(text.len() as u64));
    }
    add("", t("Text"));
    add("Encoding", format!("{}{}", encoding_name(d.encoding.id), if d.bom { " BOM" } else { "" }));
    add("Line Endings", d.doc.eol.name().into());
    add("Syntax", syntax_name(d.doc.lang.name()));
    let c = d.counts.unwrap_or_default();
    add("Lines", digits(text.lines()));
    add("Characters", digits(c.letters));
    add("Words", digits(c.words));
    add("", t("Selection"));
    let r = s.range();
    if !r.is_empty() && r.len() < LONG {
        let t = text.slice(r.clone());
        add("Lines", digits(text.line_of(r.end) - text.line_of(r.start) + 1));
        add("Characters", digits(extra::letters(&t)));
        add("Words", digits(extra::words(&t)));
    }
    let line = text.line_of(s.head);
    add("Line", digits(line + 1));
    add("Column", digits(text.to16(s.head) - text.to16(text.line_start(line)) + 1));
    add("Place", digits(text.to16(s.head)));
    if let Some(c) = text.char_at(r.start) {
        add("Character", format!("U+{:04X}", c as u32));
    }
    out
}

/// What the inspector warns of: heading, or line, text, place.
pub fn warnings(m: &Model, id: u32) -> Vec<(u64, String, u64)> {
    let Some(w) = m.windows.iter().find(|w| w.id == id) else { return vec![] };
    let Some(d) = w.view().and_then(|v| m.doc_of(v)) else { return vec![] };
    let line = |at: usize| d.doc.text.line_of(at) as u64 + 1;
    let mut out = vec![];
    if !d.missing.is_empty() {
        out.push((0, tf("Not in {}", &[&encoding_name(d.encoding.id)]), 0));
        out.extend(d.missing.iter().map(|(at, c)| (line(*at), format!("{c}  U+{:04X}", *c as u32), *at as u64)));
    }
    if !d.eols.is_empty() {
        out.push((0, tf("Line endings other than {}", &[d.doc.eol.name()]), 0));
        out.extend(d.eols.iter().map(|(at, e)| (line(*at), e.name().to_string(), *at as u64)));
    }
    out
}
