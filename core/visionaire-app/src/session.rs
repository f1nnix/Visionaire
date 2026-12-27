//! What is open is kept, with texts that are in no file yet, and comes back
//! at the next start.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use visionaire_text::doc::{Doc, Eol, Sel};
use visionaire_text::encoding;
use visionaire_text::fold;
use visionaire_text::lang;
use visionaire_text::rope::Rope;

use crate::app::{Cmd, Start, both, done, keep_soon, list, files, open, shell};
use crate::effects::{DiskOp, DiskOut, ShellOp};
use crate::model::{Model, Pane};

/// Where to be in a file when it is there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    /// From 1.
    pub line: Option<(usize, usize)>,
    pub sels: Vec<(usize, usize)>,
    pub folds: Vec<usize>,
    pub top: f32,
    pub encoding: Option<String>,
    pub syntax: Option<String>,
    /// Changes that weren't saved.
    pub text: Option<String>,
    /// Of the other editors of a split.
    pub others: Vec<Place>,
}

impl Place {
    /// That of one of the editors, by its number in the split.
    pub fn of(&self, n: usize) -> &Place {
        n.checked_sub(1).and_then(|n| self.others.get(n)).unwrap_or(self)
    }

    pub fn put(&self, d: &Doc, p: &mut Pane) {
        if let Some((line, column)) = self.line {
            let l = d.text.line(line.max(1).min(d.text.lines()) - 1);
            let text = d.text.slice(l.clone());
            let at = l.start + text.char_indices().nth(column.max(1) - 1).map_or(text.len(), |c| c.0);
            p.view.select(d, vec![Sel::caret(at)], 0);
            p.view.reveal(d, at);
            return;
        }
        let sels: Vec<Sel> = self.sels.iter().map(|(a, h)| Sel::new((*a).min(d.text.len()), (*h).min(d.text.len()))).collect();
        p.view.select(d, sels, usize::MAX);
        if !self.folds.is_empty() {
            let folds: Vec<_> = self.folds.iter().filter(|l| **l < d.text.lines()).filter_map(|l| fold::at(d, *l)).collect();
            p.view.fold_many(d, folds.into_iter());
        }
        p.top = self.top;
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Session {
    windows: Vec<W>,
    front: usize,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct W {
    frame: String,
    folder: Option<String>,
    side: String,
    inspector: String,
    active: usize,
    tabs: Vec<T>,
    dirs: Vec<String>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct T {
    path: Option<String>,
    name: String,
    kept: Option<String>,
    encoding: String,
    eol: String,
    syntax: String,
    views: Vec<V>,
    vertical: bool,
    active: usize,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct V {
    sels: Vec<(usize, usize)>,
    folds: Vec<usize>,
    top: f32,
}

pub fn keep(m: &mut Model) -> Cmd {
    let mut texts = vec![];
    let mut all = vec![];
    let born = m.born;
    let unsaved = m.settings.keep_unsaved;
    for d in m.docs.values_mut().filter(|d| unsaved && d.is_changed() && !d.loading) {
        let name = format!("{born}-{}", d.id);
        if d.kept_revision != Some(d.doc.revision) {
            d.kept_revision = Some(d.doc.revision);
            texts.push((name.clone(), d.doc.text.clone()));
        }
        all.push(name);
    }
    let windows = m
        .windows
        .iter()
        .map(|w| W {
            frame: w.frame.clone(),
            folder: w.folder.as_ref().map(|f| f.display().to_string()),
            side: w.side.clone(),
            inspector: w.inspector.clone(),
            active: w.active,
            dirs: w.tree.open.iter().map(|d| d.display().to_string()).collect(),
            tabs: w
                .tabs
                .iter()
                .map(|t| {
                    let d = &m.docs[&t.doc];
                    T {
                        path: d.path.as_ref().map(|p| p.display().to_string()),
                        name: d.untitled.clone(),
                        kept: all.iter().find(|n| **n == format!("{born}-{}", d.id)).cloned(),
                        encoding: d.encoding.id.into(),
                        eol: d.doc.eol.name().into(),
                        syntax: d.doc.lang.name().into(),
                        vertical: t.vertical,
                        active: t.active,
                        views: t
                            .panes
                            .iter()
                            .map(|v| {
                                let p = &m.views[v];
                                V { sels: p.view.sels.iter().take(100).map(|s| (s.anchor, s.head)).collect(), folds: p.view.folds.iter().map(|f| f.line).collect(), top: p.top }
                            })
                            .collect(),
                    }
                })
                .collect(),
        })
        .collect();
    let front = m.windows.iter().position(|w| w.id == m.front).unwrap_or(0);
    let session = serde_json::to_string(&Session { windows, front }).unwrap();
    crate::app::disk(DiskOp::KeepSession { session, texts, all }, |out| crate::app::Event::Failed {
        window: 0,
        title: crate::tr::t("Can't keep what is open"),
        out: if matches!(out, DiskOut::Failed(_)) { out } else { DiskOut::Done },
    })
}

pub fn restore(m: &mut Model, s: &Start) -> Cmd {
    let Ok(old) = serde_json::from_str::<Session>(&s.session) else { return done() };
    let mut c = done();
    let mut fronts = vec![];
    for w in old.windows {
        if w.tabs.is_empty() {
            continue;
        }
        let folder = w.folder.map(PathBuf::from).filter(|f| f.is_dir());
        let id = m.add_window(folder.clone(), w.frame.clone());
        fronts.push(id);
        c = both(c, shell(ShellOp::NewWindow { window: id, frame: w.frame }));
        for t in w.tabs {
            let text = t.kept.as_ref().and_then(|k| s.texts.get(k)).cloned();
            let mut views = t.views.iter().map(|v| Place { sels: v.sels.clone(), folds: v.folds.clone(), top: v.top, ..Place::default() });
            let first = views.next().unwrap_or_default();
            let place = Place { encoding: Some(t.encoding.clone()), syntax: Some(t.syntax.clone()), text, others: views.collect(), ..first };
            let split = |m: &mut Model| {
                let Some(tab) = m.window(id).and_then(|w| w.tabs.last()) else { return };
                let (tab, doc, width) = (tab.id, tab.doc, m.views[&tab.panes[0]].width);
                for _ in 1..t.views.len() {
                    let v = m.add_view(doc, width);
                    m.window_mut(id).unwrap().tabs.iter_mut().find(|t| t.id == tab).unwrap().panes.push(v);
                }
                let tab = m.window_mut(id).unwrap().tabs.iter_mut().find(|t| t.id == tab).unwrap();
                (tab.vertical, tab.active) = (t.vertical, t.active.min(tab.panes.len() - 1));
            };
            if let Some(path) = t.path.clone() {
                let before = m.window(id).map_or(0, |w| w.tabs.len());
                c = both(c, open(m, id, path.into(), Some(place), true));
                if m.window(id).is_some_and(|w| w.tabs.len() > before) {
                    split(m);
                }
                continue;
            }
            // In no file: what was kept is all there is of it.
            let doc = m.add_doc(None, Rope::new(place.text.as_deref().unwrap_or("")), Some(&t.syntax));
            let d = m.docs.get_mut(&doc).unwrap();
            if !t.name.is_empty() {
                d.untitled = t.name.clone();
            }
            if place.text.is_some() {
                d.doc.mark_changed();
            }
            d.encoding = encoding::named(&t.encoding).unwrap_or(encoding::utf8());
            d.doc.eol = Eol::named(&t.eol).unwrap_or_default();
            m.add_tab(id, doc, Some(usize::MAX));
            split(m);
            let panes = m.window(id).and_then(|w| w.tabs.last()).map_or(vec![], |t| t.panes.clone());
            for (n, view) in panes.into_iter().enumerate() {
                let (d, p) = m.pair(view).unwrap();
                place.of(n).put(&d.doc, p);
            }
        }
        // Those of the session were put in order, each after the last one.
        let win = m.window_mut(id).unwrap();
        win.active = w.active.min(win.tabs.len() - 1);
        (win.side, win.inspector) = (w.side, w.inspector);
        if folder.is_none() && win.side == "files" {
            win.side.clear();
        }
        if let Some(f) = folder {
            win.tree.open = w.dirs.iter().map(PathBuf::from).filter(|d| d.starts_with(&f)).collect();
            let dirs: Vec<PathBuf> = win.tree.open.iter().cloned().collect();
            c = both(c, list(id, f));
            for d in dirs {
                c = both(c, list(id, d));
            }
            c = both(c, files(m, id));
        }
    }
    if let Some(f) = fronts.get(old.front).or(fronts.last()) {
        m.front = *f;
        c = both(c, shell(ShellOp::FocusWindow { window: *f }));
    }
    both(c, keep_soon(m))
}

/// Whether the name of a language is one that is there.
pub fn known(syntax: &str) -> bool {
    lang::by_name(syntax).is_some()
}
