//! What is open.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use visionaire_text::doc::{Applied, Change, Doc, Eol, Group, Sel, map};
use visionaire_text::edit::{Edit, On};
use visionaire_text::encoding::{self, Encoding};
use visionaire_text::extra::Counts;
use visionaire_text::find::Query;
use visionaire_text::lang;
use visionaire_text::measure::{Measure, Metrics};
use visionaire_text::outline::Item;
use visionaire_text::rope::Rope;
use visionaire_text::view::{Layout, View};

use crate::effects::{Entry, FileHits, Script};
use crate::settings::{Mode, Settings};

/// A flag for work that isn't needed any more when newer one starts.
#[derive(Default)]
pub struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn next(&mut self) -> Arc<AtomicBool> {
        self.0.store(true, Ordering::Relaxed);
        self.0 = Arc::default();
        self.0.clone()
    }
}

#[derive(Default)]
pub struct Found {
    pub query: Query,
    pub within: Vec<Range<usize>>,
    /// Of which text these are the places; after an edit they are moved with it.
    pub revision: u64,
    pub ranges: Vec<Range<usize>>,
    pub error: Option<String>,
}

pub struct Document {
    pub id: u32,
    pub path: Option<PathBuf>,
    /// Its name while it is in no file.
    pub untitled: String,
    pub doc: Doc,
    pub encoding: &'static Encoding,
    pub bom: bool,
    pub mode: Mode,
    /// What a person changed here stays when the settings do.
    pub own: BTreeSet<&'static str>,
    pub locked: bool,
    pub readonly: bool,
    pub loading: bool,
    pub modified: f64,
    pub created: f64,
    pub size: u64,
    /// The file was changed by another program, and the text here too.
    pub conflict: bool,
    pub gone: bool,
    pub closers: Vec<usize>,
    pub found: Option<Found>,
    pub now: Option<Range<usize>>,
    pub outline: Vec<Item>,
    pub counts: Option<Counts>,
    pub picked: Option<Counts>,
    pub missing: Vec<(usize, char)>,
    pub eols: Vec<(usize, Eol)>,
    /// The text that was read last, and the one kept for the next start.
    pub read_revision: u64,
    pub kept_revision: Option<u64>,
    pub finding: Stop,
    pub reading: Stop,
    pub counting: Stop,
}

impl Document {
    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()),
            None => self.untitled.clone(),
        }
    }
    pub fn is_changed(&self) -> bool {
        (self.doc.is_changed() || self.gone) && !(self.path.is_none() && self.doc.text.is_empty())
    }
    /// Nothing was ever done with it.
    pub fn is_blank(&self) -> bool {
        self.path.is_none() && self.doc.text.is_empty() && !self.loading
    }
    pub fn can_edit(&self) -> bool {
        !self.locked && !self.loading
    }
}

pub struct Pane {
    pub doc: u32,
    pub view: View,
    /// How far it is scrolled, for the next start.
    pub top: f32,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: u32,
    pub doc: u32,
    pub panes: Vec<u32>,
    pub active: usize,
    pub vertical: bool,
}

#[derive(Default)]
pub struct Tree {
    pub open: BTreeSet<PathBuf>,
    pub dirs: HashMap<PathBuf, Vec<Entry>>,
    pub picked: Option<PathBuf>,
}

#[derive(Default)]
pub struct Folder {
    pub hits: Vec<FileHits>,
    pub closed: BTreeSet<PathBuf>,
    pub error: Option<String>,
    pub more: bool,
    pub running: bool,
    pub query: Query,
    pub with: String,
    pub stop: Stop,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct PaletteRow {
    pub title: String,
    pub detail: String,
    pub key: String,
    /// The command it is, with its argument.
    pub id: String,
    pub arg: String,
    /// Letters that were typed, for showing them stronger.
    pub hits: Vec<u32>,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Palette {
    pub mode: String,
    pub query: String,
    pub rows: Vec<PaletteRow>,
    pub picked: usize,
}

pub struct Window {
    pub id: u32,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub folder: Option<PathBuf>,
    /// files, find; or empty
    pub side: String,
    /// info, outline, warnings; or empty
    pub inspector: String,
    pub last_side: String,
    pub last_inspector: String,
    /// The find bar: closed, find, replace.
    pub bar: u32,
    pub tree: Tree,
    pub hits: Folder,
    pub files: Vec<PathBuf>,
    pub palette: Option<Palette>,
    pub frame: String,
    pub listing: Stop,
}

impl Window {
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }
    pub fn view(&self) -> Option<u32> {
        self.tab().map(|t| t.panes[t.active.min(t.panes.len() - 1)])
    }
}

/// A person selects with the mouse.
#[derive(Clone, Debug)]
pub struct Drag {
    pub view: u32,
    /// 1 letters, 2 words, 3 lines
    pub unit: u32,
    pub origin: Range<usize>,
    pub others: Vec<Sel>,
    pub from: (u64, f32),
    pub boxed: bool,
}

#[derive(Clone, Debug)]
pub struct Closed {
    pub path: PathBuf,
    pub at: usize,
}

pub trait Fonts: Send + Sync {
    /// `name` is empty for the system's own.
    fn measure(&self, name: &str, mono: bool, size: f32) -> Arc<dyn Measure>;
}

pub struct Model {
    pub docs: BTreeMap<u32, Document>,
    pub views: BTreeMap<u32, Pane>,
    pub windows: Vec<Window>,
    /// The window in front.
    pub front: u32,
    pub settings: Settings,
    pub fonts: Option<Arc<dyn Fonts>>,
    pub metrics: HashMap<(bool, u32, usize), Arc<Metrics>>,
    pub scripts: Vec<Script>,
    pub closed: Vec<Closed>,
    pub drag: Option<Drag>,
    pub time: f64,
    pub last_id: u32,
    pub untitled: u32,
    /// Found places are shown while the find bar is closed too.
    pub highlight: bool,
    pub find: Query,
    pub with: String,
    pub in_selection: bool,
    /// Where the search in the find bar began.
    pub find_from: usize,
    pub within: Vec<Range<usize>>,
    pub settling: bool,
    pub keeping: bool,
    pub quitting: bool,
    pub console: Vec<(String, String, bool)>,
    pub started: bool,
    /// Grow when a folder is listed, something is found in one, a text is read.
    pub stamps: [u64; 3],
    /// Grows with every change of the settings.
    pub settings_stamp: u64,
    /// Commands nothing answers to: for tests.
    pub unknown: Vec<String>,
    /// When it started: a part of the names of kept texts.
    pub born: u64,
}

impl Default for Model {
    fn default() -> Model {
        Model {
            docs: BTreeMap::new(),
            views: BTreeMap::new(),
            windows: vec![],
            front: 0,
            settings: Settings::default(),
            fonts: None,
            metrics: HashMap::new(),
            scripts: vec![],
            closed: vec![],
            drag: None,
            time: 0.0,
            last_id: 0,
            untitled: 0,
            highlight: false,
            find: Query::default(),
            with: String::new(),
            in_selection: false,
            find_from: 0,
            within: vec![],
            settling: false,
            keeping: false,
            quitting: false,
            console: vec![],
            started: false,
            stamps: [0; 3],
            settings_stamp: 1,
            unknown: vec![],
            born: 0,
        }
    }
}

impl Model {
    pub fn id(&mut self) -> u32 {
        self.last_id += 1;
        self.last_id
    }

    pub fn window(&self, id: u32) -> Option<&Window> {
        self.windows.iter().find(|w| w.id == id).or(self.windows.iter().find(|w| w.id == self.front)).or(self.windows.first())
    }
    pub fn window_mut(&mut self, id: u32) -> Option<&mut Window> {
        let id = self.window(id)?.id;
        self.windows.iter_mut().find(|w| w.id == id)
    }

    pub fn doc_of_tab(&self, window: u32, tab: u32) -> Option<&Document> {
        let w = self.windows.iter().find(|w| w.id == window)?;
        self.docs.get(&w.tabs.iter().find(|t| t.id == tab)?.doc)
    }

    pub fn doc_of(&self, view: u32) -> Option<&Document> {
        self.docs.get(&self.views.get(&view)?.doc)
    }

    /// A view with its document, both to be changed.
    pub fn pair(&mut self, view: u32) -> Option<(&mut Document, &mut Pane)> {
        let p = self.views.get_mut(&view)?;
        Some((self.docs.get_mut(&p.doc)?, p))
    }

    /// The window and the tab a view is in.
    pub fn place(&self, view: u32) -> Option<(usize, usize)> {
        self.windows.iter().enumerate().find_map(|(w, x)| Some((w, x.tabs.iter().position(|t| t.panes.contains(&view))?)))
    }

    pub fn place_of_doc(&self, doc: u32) -> Option<(usize, usize)> {
        self.windows.iter().enumerate().find_map(|(w, x)| Some((w, x.tabs.iter().position(|t| t.doc == doc)?)))
    }

    pub fn by_path(&self, path: &Path) -> Option<u32> {
        self.docs.values().find(|d| d.path.as_deref() == Some(path)).map(|d| d.id)
    }

    // ----- how rows are made --------------------------------------------------

    pub fn metrics(&mut self, mono: bool, tab: usize) -> Arc<Metrics> {
        let size = if mono { self.settings.mono_size } else { self.settings.font_size };
        let key = (mono, (size * 8.0) as u32, tab);
        if let Some(m) = self.metrics.get(&key) {
            return m.clone();
        }
        // Another tab width needs no new measuring.
        let same = self.metrics.iter().find(|(k, _)| (k.0, k.1) == (key.0, key.1)).map(|(_, m)| m.clone());
        let m = Arc::new(match (same, &self.fonts) {
            (Some(m), _) => m.with_tab(tab),
            (None, Some(f)) => Metrics::new(f.measure(if mono { &self.settings.mono_font } else { &self.settings.font }, mono, size), tab),
            (None, None) => Metrics::new(Arc::new(visionaire_text::measure::Fixed(8.0)), tab),
        });
        self.metrics.insert(key, m.clone());
        m
    }

    pub fn layout(&mut self, doc: u32, width: f32) -> Layout {
        let (mono, tab, wrap) = self.docs.get(&doc).map_or((true, 4, false), |d| (d.mode.mono, d.mode.style.tab, d.mode.wrap));
        let metrics = self.metrics(mono, tab);
        // At least so many letters in a row, however narrow it is.
        let least = metrics.cell * 8.0;
        Layout { metrics, wrap: (wrap && width > 0.0).then_some(width.max(least)), hang: self.settings.hang as f32 }
    }

    /// Breaks the rows of a document again after its font or wrapping changed.
    pub fn reflow(&mut self, doc: u32) {
        let ids: Vec<u32> = self.views.iter().filter(|(_, p)| p.doc == doc).map(|(id, _)| *id).collect();
        for id in ids {
            let l = self.layout(doc, self.views[&id].width);
            if let Some((d, p)) = self.pair(id) {
                p.view.layout = l;
                p.view.reflow(&d.doc);
                p.view.shift = visionaire_text::view::Shift::All;
            }
        }
    }

    // ----- documents, views, tabs --------------------------------------------

    pub fn add_doc(&mut self, path: Option<PathBuf>, text: Rope, syntax: Option<&str>) -> u32 {
        let id = self.id();
        let name = path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let start = text.slice(0..text.clamp(text.len().min(2000))).into_owned();
        let l = match (syntax.and_then(lang::by_name), &name) {
            (Some(l), _) => l,
            (None, Some(n)) => lang::detect(Some(n), &start),
            (None, None) => lang::by_name(&self.settings.syntax).unwrap_or(lang::plain()),
        };
        let untitled = if path.is_none() {
            // The smallest number no open one has.
            let n = (1..).find(|n| !self.docs.values().any(|d| d.path.is_none() && d.untitled == untitled_name(*n))).unwrap();
            untitled_name(n)
        } else {
            String::new()
        };
        let doc = Doc::new(text, l);
        let mode = self.settings.mode(&doc.lang.file);
        let mut d = Document {
            id,
            path,
            untitled,
            doc,
            encoding: encoding::named(&self.settings.encoding).unwrap_or(encoding::utf8()),
            bom: self.settings.bom,
            mode,
            own: BTreeSet::new(),
            locked: false,
            readonly: false,
            loading: false,
            modified: 0.0,
            created: 0.0,
            size: 0,
            conflict: false,
            gone: false,
            closers: vec![],
            found: None,
            now: None,
            outline: vec![],
            counts: None,
            picked: None,
            missing: vec![],
            eols: vec![],
            read_revision: u64::MAX,
            kept_revision: None,
            finding: Stop::default(),
            reading: Stop::default(),
            counting: Stop::default(),
        };
        d.doc.eol = Eol::named(&self.settings.eol).unwrap_or_default();
        self.docs.insert(id, d);
        id
    }

    pub fn add_view(&mut self, doc: u32, width: f32) -> u32 {
        let id = self.id();
        let layout = self.layout(doc, width);
        let view = View::new(&self.docs[&doc].doc, layout);
        self.views.insert(id, Pane { doc, view, top: 0.0, width });
        id
    }

    pub fn add_tab(&mut self, window: u32, doc: u32, at: Option<usize>) -> u32 {
        // As wide as the tab that is there: its rows are right at once.
        let width = self.window(window).and_then(|w| w.view()).map_or(0.0, |v| self.views[&v].width);
        let view = self.add_view(doc, width);
        let id = self.id();
        let w = self.window_mut(window).expect("tabs are added to windows that are there");
        let at = at.unwrap_or(if w.tabs.is_empty() { 0 } else { w.active + 1 }).min(w.tabs.len());
        w.tabs.insert(at, Tab { id, doc, panes: vec![view], active: 0, vertical: false });
        w.active = at;
        id
    }

    pub fn add_window(&mut self, folder: Option<PathBuf>, frame: String) -> u32 {
        let id = self.id();
        self.windows.push(Window {
            id,
            tabs: vec![],
            active: 0,
            side: if folder.is_some() { "files".into() } else { String::new() },
            folder,
            inspector: String::new(),
            last_side: "files".into(),
            last_inspector: "info".into(),
            bar: 0,
            tree: Tree::default(),
            hits: Folder::default(),
            files: vec![],
            palette: None,
            frame,
            listing: Stop::default(),
        });
        self.front = id;
        id
    }

    /// Takes a tab away; its document too when nothing else shows it.
    pub fn drop_tab(&mut self, w: usize, t: usize) {
        let tab = self.windows[w].tabs.remove(t);
        let win = &mut self.windows[w];
        if win.active > t || win.active >= win.tabs.len() {
            win.active = win.active.saturating_sub(1);
        }
        for p in &tab.panes {
            self.views.remove(p);
        }
        if !self.views.values().any(|p| p.doc == tab.doc)
            && let Some(mut d) = self.docs.remove(&tab.doc)
        {
            d.finding.next();
            d.reading.next();
            d.counting.next();
            if let Some(path) = d.path {
                self.closed.retain(|c| c.path != path);
                self.closed.push(Closed { path, at: t });
            }
        }
    }

    // ----- editing ------------------------------------------------------------

    /// Asks for an edit of a view's text and makes it.
    pub fn edit(&mut self, view: u32, group: Group, f: impl FnOnce(&On, &View, &Document) -> Edit) -> bool {
        let Some((d, p)) = self.pair(view) else { return false };
        if !d.can_edit() {
            return false;
        }
        let on = On { doc: &d.doc, sels: &p.view.sels, main: p.view.main, style: d.mode.style };
        let e = f(&on, &p.view, d);
        self.apply(view, e, group)
    }

    pub fn apply(&mut self, view: u32, e: Edit, group: Group) -> bool {
        let time = self.time;
        let Some((d, p)) = self.pair(view) else { return false };
        if !d.can_edit() {
            return false;
        }
        if e.changes.is_empty() {
            d.closers.retain(|c| !e.sels.iter().any(|s| s.head > *c));
            if !e.sels.is_empty() {
                p.view.select(&d.doc, e.sels, e.main);
            }
            return true;
        }
        let before = p.view.sels.clone();
        let applied = d.doc.edit(e.changes.clone(), &before, &e.sels, group, time);
        let doc = p.doc;
        self.follow(doc, &e.changes, &applied);
        let (d, p) = self.pair(view).unwrap();
        d.closers.extend(e.closers);
        p.view.select(&d.doc, e.sels, e.main);
        let heads: Vec<usize> = p.view.sels.iter().map(|s| s.head).collect();
        for h in heads.iter().take(50) {
            p.view.reveal(&d.doc, *h);
        }
        true
    }

    /// Everything that knows places of a text learns of a change.
    pub fn follow(&mut self, doc: u32, changes: &[Change], applied: &Applied) {
        let Some(d) = self.docs.get_mut(&doc) else { return };
        let splices = match applied {
            Applied::Lines(s) => Some(&s[..]),
            Applied::All => None,
        };
        for p in self.views.values_mut().filter(|p| p.doc == doc) {
            p.view.changed(&d.doc, changes, splices);
        }
        let near = |r: &Range<usize>| map(changes, r.start, true)..map(changes, r.end, false);
        d.closers = d.closers.iter().map(|c| map(changes, *c, true)).filter(|c| d.doc.text.byte_at(*c).is_some_and(|b| b")]}\"'`".contains(&b))).collect();
        d.now = None;
        if let Some(f) = &mut d.found {
            if changes.len() * f.ranges.len() > 5_000_000 {
                f.ranges.clear();
            }
            let touched = |r: &Range<usize>| changes.iter().any(|c| c.at.start < r.end && c.at.end > r.start);
            f.ranges = f.ranges.iter().filter(|r| !touched(r)).map(near).filter(|r| r.start <= r.end).collect();
            f.within = f.within.iter().map(|r| map(changes, r.start, false)..map(changes, r.end, true)).collect();
        }
        d.missing.retain(|(at, _)| !changes.iter().any(|c| c.at.contains(at)));
        d.missing.iter_mut().for_each(|m| m.0 = map(changes, m.0, true));
        for i in &mut d.outline {
            (i.start, i.end) = (map(changes, i.start, true), map(changes, i.end, false).max(map(changes, i.start, true)));
        }
    }

    pub fn undo(&mut self, view: u32, redo: bool) -> bool {
        let Some((d, p)) = self.pair(view) else { return false };
        if !d.can_edit() {
            return false;
        }
        let doc = p.doc;
        let old = d.doc.lexed_to();
        let _ = old;
        // The views follow batch by batch, so each step is made on its own text.
        let Some((sels, done)) = (if redo { d.doc.redo() } else { d.doc.undo() }) else { return false };
        if done.len() == 1 {
            self.follow(doc, &done[0].0, &done[0].1);
        } else {
            for (c, _) in &done {
                self.follow_places(doc, c);
            }
            for p in self.views.values_mut().filter(|p| p.doc == doc) {
                p.view.folds.clear();
                p.view.shift = visionaire_text::view::Shift::All;
                p.view.reflow(&self.docs[&doc].doc);
            }
        }
        let (d, p) = self.pair(view).unwrap();
        p.view.marked = None;
        p.view.select(&d.doc, sels, usize::MAX);
        let h = p.view.main_sel().head;
        p.view.reveal(&d.doc, h);
        true
    }

    /// Only the places in the views, not the rows.
    fn follow_places(&mut self, doc: u32, changes: &[Change]) {
        for p in self.views.values_mut().filter(|p| p.doc == doc) {
            for s in &mut p.view.sels {
                (s.anchor, s.head) = (map(changes, s.anchor, true), map(changes, s.head, true));
            }
        }
        if let Some(d) = self.docs.get_mut(&doc) {
            d.found = None;
            d.now = None;
            d.closers.clear();
        }
    }

    /// Puts another text in place of all of it, as one step to undo.
    pub fn replace_all_text(&mut self, doc: u32, new: &str) {
        let Some(d) = self.docs.get_mut(&doc) else { return };
        let old = d.doc.text.text();
        let c = visionaire_text::find::between(&old, new);
        if c.at.is_empty() && c.text.is_empty() {
            return;
        }
        let c = vec![c];
        let sels = self.views.values().find(|p| p.doc == doc).map(|p| p.view.sels.clone()).unwrap_or_default();
        let after: Vec<Sel> = sels.iter().map(|s| Sel::new(map(&c, s.anchor, false), map(&c, s.head, false))).collect();
        let applied = d.doc.edit(c.clone(), &sels, &after, Group::Other, self.time);
        self.follow(doc, &c, &applied);
    }

    pub fn selected(&self, view: u32) -> String {
        let Some(p) = self.views.get(&view) else { return String::new() };
        let Some(d) = self.docs.get(&p.doc) else { return String::new() };
        let parts: Vec<_> = p.view.sels.iter().filter(|s| !s.is_caret()).map(|s| d.doc.text.slice(s.range())).collect();
        parts.join(d.doc.eol.text())
    }
}

pub fn untitled_name(n: u32) -> String {
    let t = crate::tr::t("Untitled");
    if n == 1 { t } else { format!("{t} {n}") }
}
