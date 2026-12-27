//! What happens when something happens.

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;

use crux_core::{App, Command, render::render};
use visionaire_text::doc::{Doc, Group, Sel};
use visionaire_text::edit::{self, Erase};
use visionaire_text::encoding;
use visionaire_text::extra;
use visionaire_text::find::{Finder, Query};
use visionaire_text::pair;
use visionaire_text::rope::Rope;
use visionaire_text::view::{self, Motion, View};

use crate::effects::*;
use crate::model::*;
use crate::settings::Settings;
use crate::tr::{t, tf, tn};
use crate::{palette, run, session};

pub type Cmd = Command<Effect, Event>;

#[derive(Default)]
pub struct Visionaire;

/// What comes after a file is saved.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Nothing,
    CloseTab(u32),
    CloseWindow(u32),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Drag,
    Up,
}

/// The mouse on the text.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub row: u64,
    pub x: f32,
    pub phase: Phase,
    pub clicks: u32,
    pub shift: bool,
    pub cmd: bool,
    pub alt: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Start {
    pub settings: String,
    pub session: String,
    pub texts: HashMap<String, String>,
    pub files: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    pub languages: Vec<String>,
}

pub enum Event {
    Start(Box<Start>),
    Command { window: u32, id: String, arg: String },
    Open { window: u32, files: Vec<PathBuf>, folders: Vec<PathBuf>, at: Option<(usize, usize)> },
    Insert { view: u32, text: String },
    Paste { view: u32, text: String, exactly: bool },
    /// Text that an input method is still making; `at` is a range of it.
    Compose { view: u32, text: String, at: Range<usize>, instead: Option<Range<usize>> },
    Composed { view: u32 },
    InsertAt { view: u32, text: String, instead: Range<usize> },
    Move { view: u32, motion: Motion, extend: bool },
    Erase { view: u32, what: Erase },
    Newline { view: u32 },
    Tab { view: u32, back: bool },
    Point { view: u32, at: Point },
    /// Text dropped at a place; what was selected goes when it is moved.
    Drop { view: u32, row: u64, x: f32, text: String, moves: bool },
    Select { view: u32, range: Range<usize> },
    Size { view: u32, width: f32, rows: u64 },
    Fonts,
    Idle,
    Settle,
    Keep,
    DiskChanged(Vec<PathBuf>),
    // Answers
    Loaded { doc: u32, at: Option<session::Place>, out: DiskOut, reload: bool },
    SaveTo { doc: u32, path: Option<PathBuf>, lossy: bool, then: Then },
    Saved { doc: u32, revision: u64, path: PathBuf, out: DiskOut, then: Then },
    CloseTab { tab: u32, sure: bool },
    CloseWindow { window: u32, sure: bool },
    Found { doc: u32, revision: u64, query: Query, within: Vec<Range<usize>>, out: WorkOut },
    Read { doc: u32, revision: u64, out: WorkOut },
    Listed { window: u32, dir: PathBuf, out: DiskOut },
    Checked { doc: u32, out: DiskOut },
    Files { window: u32, out: WorkOut },
    FolderFound { window: u32, out: WorkOut },
    Replaced { window: u32, out: WorkOut },
    Scripts(DiskOut),
    Ran { window: u32, view: u32, name: String, how: String, out: WorkOut },
    Imported(DiskOut),
    Failed { window: u32, title: String, out: DiskOut },
}

/// Up to this size work is done at once: it is over before the next frame.
const SMALL: usize = 200 << 10;

pub fn shell(op: ShellOp) -> Cmd {
    Command::notify_shell(op).into()
}

pub fn both(a: Cmd, b: Cmd) -> Cmd {
    a.and(b)
}

pub fn done() -> Cmd {
    Command::done()
}

/// Asks, and goes on with the event for the button; the last one is no.
pub fn ask(window: u32, title: String, text: String, buttons: &[&str], danger: Option<u32>, on: impl Fn(u32) -> Option<Event> + Send + 'static) -> Cmd {
    let buttons = buttons.iter().map(|b| t(b)).collect();
    Command::new(|ctx| async move {
        if let Answer::Button(n) = ctx.request_from_shell(ShellOp::Ask { window, title, text, buttons, danger }).await
            && let Some(e) = on(n)
        {
            ctx.send_event(e);
        }
    })
}

pub fn disk(op: DiskOp, on: impl FnOnce(DiskOut) -> Event + Send + 'static) -> Cmd {
    Command::request_from_shell(op).then_send(on)
}

pub fn work(op: WorkOp, on: impl FnOnce(WorkOut) -> Event + Send + 'static) -> Cmd {
    Command::request_from_shell(op).then_send(on)
}

pub fn show(view: u32) -> Cmd {
    both(shell(ShellOp::Show { view, how: 0 }), render())
}
pub fn show_middle(view: u32) -> Cmd {
    both(shell(ShellOp::Show { view, how: 1 }), render())
}

pub fn toast(window: u32, text: String) -> Cmd {
    shell(ShellOp::Toast { window, text })
}

impl App for Visionaire {
    type Event = Event;
    type Model = Model;
    type ViewModel = ();
    type Effect = Effect;

    fn view(&self, _: &Model) {}

    fn update(&self, event: Event, m: &mut Model) -> Cmd {
        match &event {
            Event::Listed { .. } => m.stamps[0] += 1,
            Event::FolderFound { .. } | Event::Replaced { .. } => m.stamps[1] += 1,
            Event::Read { .. } => m.stamps[2] += 1,
            _ => {}
        }
        // The list of words goes on with typing, and away with anything else.
        let typing = match &event {
            Event::Insert { view, .. } | Event::Erase { view, .. } | Event::Compose { view, .. } => Some((*view, true)),
            Event::Move { view, .. } | Event::Point { view, .. } | Event::Newline { view } | Event::Tab { view, .. } | Event::Select { view, .. } => Some((*view, false)),
            _ => None,
        };
        if let Some((view, goes_on)) = typing
            && let Some((w, _)) = m.place(view)
            && m.windows[w].palette.as_ref().is_some_and(|p| p.mode == "complete")
        {
            let c = self.answer(event, m);
            let id = m.windows[w].id;
            if goes_on {
                m.windows[w].palette.as_mut().unwrap().picked = 0;
                crate::palette::refresh(m, id);
            }
            if !goes_on || m.windows[w].palette.as_ref().is_some_and(|p| p.rows.is_empty()) {
                m.windows[w].palette = None;
            }
            return both(c, render());
        }
        self.answer(event, m)
    }
}

impl Visionaire {
    fn answer(&self, event: Event, m: &mut Model) -> Cmd {
        match event {
            Event::Start(s) => start(m, *s),
            Event::Command { window, id, arg } => run::run(m, window, &id, &arg),
            Event::Open { window, files, folders, at } => {
                let mut all = done();
                for f in folders {
                    all = both(all, open_folder(m, window, f));
                }
                for f in files {
                    let w = if m.windows.iter().any(|w| w.id == window) { window } else { m.front };
                    let place = at.map(|(line, column)| session::Place { line: Some((line, column)), ..Default::default() });
                    all = both(all, open(m, w, f, place, false));
                }
                both(all, render())
            }
            Event::Insert { view, text } => insert(m, view, &text),
            Event::Paste { view, text, exactly } => {
                let Some(d) = m.doc_of(view) else { return done() };
                let text = if exactly { text } else { extra::with_eol(&text, d.doc.eol) };
                changed(m, view, |m| m.edit(view, Group::Other, |on, _, _| on.insert(&text)))
            }
            Event::Compose { view, text, at, instead } => compose(m, view, &text, at, instead),
            Event::Composed { view } => {
                if let Some((d, p)) = m.pair(view) {
                    p.view.marked = None;
                    d.doc.close_group();
                }
                render()
            }
            Event::InsertAt { view, text, instead } => {
                if let Some((d, p)) = m.pair(view) {
                    let r = d.doc.text.clamp(instead.start)..d.doc.text.clamp(instead.end);
                    p.view.marked = None;
                    p.view.select(&d.doc, vec![Sel::new(r.start, r.end)], 0);
                }
                changed(m, view, |m| m.edit(view, Group::Other, |on, _, _| on.insert(&text)))
            }
            Event::Move { view, motion, extend } => {
                let Some((d, p)) = m.pair(view) else { return done() };
                p.view.move_all(&d.doc, motion, extend);
                d.closers.clear();
                d.doc.close_group();
                show(view)
            }
            Event::Erase { view, what } => {
                let group = if matches!(what, Erase::Back | Erase::Forward) { Group::Delete } else { Group::Other };
                changed(m, view, |m| m.edit(view, group, |on, v, d| on.erase(v, what, &d.closers)))
            }
            Event::Newline { view } => changed(m, view, |m| m.edit(view, Group::Type, |on, _, d| on.newline(d.mode.help.indent))),
            Event::Tab { view, back } => {
                let indents = m.settings.tab_indents;
                changed(m, view, |m| {
                    m.edit(view, Group::Other, |on, _, _| {
                        let many = on.sels.iter().any(|s| on.doc.text.line_of(s.range().start) != on.doc.text.line_of(s.range().end));
                        if back { on.shift_left() } else if many && indents { on.shift_right() } else { on.tab() }
                    })
                })
            }
            Event::Point { view, at } => point(m, view, at),
            Event::Drop { view, row, x, text, moves } => drop_text(m, view, row, x, &text, moves),
            Event::Select { view, range } => {
                let Some((d, p)) = m.pair(view) else { return done() };
                p.view.select(&d.doc, vec![Sel::new(range.start, range.end)], 0);
                let r = p.view.main_sel().range();
                p.view.reveal(&d.doc, r.start);
                p.view.reveal(&d.doc, r.end);
                d.doc.close_group();
                show(view)
            }
            Event::Size { view, width, rows } => {
                let Some(p) = m.views.get_mut(&view) else { return done() };
                p.view.page = rows.saturating_sub(1).max(1);
                if (p.width - width).abs() < 0.01 {
                    return done();
                }
                p.width = width;
                let doc = p.doc;
                let l = m.layout(doc, width);
                if l.wrap != m.views[&view].view.layout.wrap
                    && let Some((d, p)) = m.pair(view)
                {
                    p.view.layout = l;
                    p.view.reflow(&d.doc);
                    p.view.shift = visionaire_text::view::Shift::All;
                }
                render()
            }
            Event::Fonts => {
                m.metrics.clear();
                for d in m.docs.keys().copied().collect::<Vec<_>>() {
                    m.reflow(d);
                }
                render()
            }
            Event::Idle => {
                let mut any = false;
                for d in m.docs.values_mut().filter(|d| d.doc.is_lexing()) {
                    d.doc.lex(2 << 20);
                    any = true;
                }
                if any { render() } else { done() }
            }
            Event::Settle => settle(m),
            Event::Keep => {
                m.keeping = false;
                session::keep(m)
            }
            Event::DiskChanged(paths) => disk_changed(m, paths),
            Event::Loaded { doc, at, out, reload } => loaded(m, doc, at, out, reload),
            Event::SaveTo { doc, path, lossy, then } => save(m, doc, path, lossy, then),
            Event::Saved { doc, revision, path, out, then } => saved(m, doc, revision, path, out, then),
            Event::CloseTab { tab, sure } => close_tab(m, tab, sure),
            Event::CloseWindow { window, sure } => close_window(m, window, sure),
            Event::Found { doc, revision, query, within, out } => {
                let WorkOut::Found(r) = out else { return done() };
                let Some(d) = m.docs.get_mut(&doc) else { return done() };
                if d.doc.revision != revision {
                    // It will be looked for again when the typing stops.
                    return done();
                }
                let (ranges, error) = r.map_or_else(|e| (vec![], Some(e)), |r| (r, None));
                d.found = Some(Found { query, within, revision, ranges, error });
                render()
            }
            Event::Read { doc, revision, out } => {
                let WorkOut::Read(r) = out else { return done() };
                let Some(d) = m.docs.get_mut(&doc) else { return done() };
                if d.doc.revision != revision {
                    return done();
                }
                if let Some(o) = r.outline {
                    d.outline = o;
                }
                d.counts = Some(r.counts);
                d.missing = r.missing;
                d.eols = r.eols;
                render()
            }
            Event::Listed { window, dir, out } => {
                let entries = match out {
                    DiskOut::Entries(e) => e,
                    _ => vec![],
                };
                if let Some(w) = m.window_mut(window) {
                    w.tree.dirs.insert(dir, entries);
                }
                both(watch(m), render())
            }
            Event::Checked { doc, out } => checked(m, doc, out),
            Event::Files { window, out } => {
                if let (WorkOut::Files(f), Some(w)) = (out, m.window_mut(window)) {
                    w.files = f;
                    palette::refresh(m, window);
                }
                render()
            }
            Event::FolderFound { window, out } => {
                if let (WorkOut::Folder(r), Some(w)) = (out, m.window_mut(window)) {
                    w.hits.running = false;
                    match r {
                        Ok((hits, more)) => (w.hits.hits, w.hits.more, w.hits.error) = (hits, more, None),
                        Err(e) => (w.hits.hits, w.hits.more, w.hits.error) = (vec![], false, Some(e)),
                    }
                }
                render()
            }
            Event::Replaced { window, out } => {
                let WorkOut::Replaced { count, files, failed } = out else { return done() };
                let text = if failed.is_empty() { format!("{} {}", tn("{} replaced|{} replaced", count), tn("in {} file|in {} files", files)) } else { tf("Can't change {}", &[&failed.join(", ")]) };
                both(toast(window, text), run::folder_find(m, window))
            }
            Event::Scripts(out) => {
                if let DiskOut::Scripts(s) = out {
                    m.scripts = s;
                }
                render()
            }
            Event::Ran { window, view, name, how, out } => run::ran(m, window, view, name, &how, out),
            Event::Imported(out) => match out {
                DiskOut::Text(s) if serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&s).is_ok() => {
                    let recent = std::mem::take(&mut m.settings.recent);
                    m.settings = Settings { recent, ..Settings::read(&s) };
                    let c = settings_changed(m, "");
                    both(c, toast(m.front, t("Settings imported")))
                }
                _ => toast(m.front, t("This file has no settings")),
            },
            Event::Failed { window, title, out } => {
                if let DiskOut::Failed(e) = out { ask(window, title, e, &["OK"], None, |_| None) } else { render() }
            }
        }
    }
}

// ----- starting ----------------------------------------------------------------

fn start(m: &mut Model, s: Start) -> Cmd {
    crate::tr::use_first(&s.languages);
    m.settings = Settings::read(&s.settings);
    m.find = m.settings.find.clone();
    m.started = true;
    m.born = (m.time * 1000.0) as u64;
    let mut c = if m.settings.startup == "restore" { session::restore(m, &s) } else { done() };
    for f in s.folders {
        c = both(c, open_folder(m, 0, f));
    }
    let any = !s.files.is_empty();
    for f in s.files {
        c = both(c, open(m, m.front, f, None, false));
    }
    if m.windows.is_empty() && !any && m.settings.startup != "nothing" {
        c = both(c, new_window(m));
    }
    c.and(disk(DiskOp::Scripts, Event::Scripts)).and(watch(m)).and(render())
}

pub fn new_window(m: &mut Model) -> Cmd {
    let w = m.add_window(None, String::new());
    let d = m.add_doc(None, Rope::default(), None);
    m.add_tab(w, d, None);
    both(shell(ShellOp::NewWindow { window: w, frame: String::new() }), render())
}

pub fn new_tab(m: &mut Model, window: u32) -> Cmd {
    let Some(w) = m.window(window).map(|w| w.id) else { return new_window(m) };
    if !m.settings.in_tabs {
        return new_window(m);
    }
    let d = m.add_doc(None, Rope::default(), None);
    m.add_tab(w, d, None);
    both(render(), keep_soon(m))
}

pub fn open_folder(m: &mut Model, window: u32, path: PathBuf) -> Cmd {
    if let Some(w) = m.windows.iter().find(|w| w.folder.as_ref() == Some(&path)) {
        return shell(ShellOp::FocusWindow { window: w.id });
    }
    let mut c = done();
    let id = match m.window_mut(window).filter(|w| w.folder.is_none()) {
        Some(w) => {
            w.folder = Some(path.clone());
            w.side = "files".into();
            w.id
        }
        None => {
            let w = m.add_window(Some(path.clone()), String::new());
            let d = m.add_doc(None, Rope::default(), None);
            m.add_tab(w, d, None);
            c = shell(ShellOp::NewWindow { window: w, frame: String::new() });
            w
        }
    };
    remember(m, &path);
    c.and(list(id, path)).and(files(m, id)).and(keep_soon(m)).and(render())
}

pub fn list(window: u32, dir: PathBuf) -> Cmd {
    let d = dir.clone();
    disk(DiskOp::List { dir }, move |out| Event::Listed { window, dir: d, out })
}

/// All files of the window's folder, for opening them by name.
pub fn files(m: &mut Model, window: u32) -> Cmd {
    let hidden = m.settings.hidden_files;
    let Some(w) = m.window_mut(window) else { return done() };
    let Some(root) = w.folder.clone() else { return done() };
    let stop = w.listing.next();
    let id = w.id;
    work(WorkOp::Files { root, hidden, stop }, move |out| Event::Files { window: id, out })
}

pub fn remember(m: &mut Model, path: &std::path::Path) {
    let p = path.to_string_lossy().into_owned();
    m.settings.recent.retain(|r| *r != p);
    m.settings.recent.insert(0, p);
    m.settings.recent.truncate(20);
}

fn read_op(m: &Model, path: PathBuf, encoding: Option<Enc>) -> DiskOp {
    let order = m.settings.encodings.iter().filter_map(|e| encoding::named(e)).map(Enc).collect();
    DiskOp::Open { path, encoding, order, declared: m.settings.declared }
}

pub fn open(m: &mut Model, window: u32, path: PathBuf, at: Option<session::Place>, quiet: bool) -> Cmd {
    if let Some(d) = m.by_path(&path) {
        let Some((w, t)) = m.place_of_doc(d) else { return done() };
        m.windows[w].active = t;
        let id = m.windows[w].id;
        let view = m.windows[w].view().unwrap();
        let mut c = shell(ShellOp::FocusWindow { window: id });
        if let (Some(at), Some((d, p))) = (at, m.pair(view)) {
            at.put(&d.doc, p);
            c = both(c, show_middle(view));
        }
        return both(c, render());
    }
    let mut c = done();
    let own_window = !quiet && !m.settings.in_tabs && m.window(window).is_some_and(|w| w.tab().is_some_and(|t| !m.docs[&t.doc].is_blank()));
    let w = match m.window(window) {
        Some(w) if !own_window => w.id,
        _ => {
            let w = m.add_window(None, String::new());
            c = shell(ShellOp::NewWindow { window: w, frame: String::new() });
            w
        }
    };
    // An empty tab nobody used gives its place.
    let blank = m.window(w).and_then(|x| x.tab()).filter(|t| m.docs[&t.doc].is_blank()).map(|t| t.id);
    let doc = m.add_doc(Some(path.clone()), Rope::default(), None);
    m.docs.get_mut(&doc).unwrap().loading = true;
    m.add_tab(w, doc, None);
    if let Some(b) = blank.filter(|_| !quiet)
        && let Some((w, t)) = m.windows.iter().enumerate().find_map(|(i, w)| Some((i, w.tabs.iter().position(|t| t.id == b)?)))
    {
        m.drop_tab(w, t);
    }
    if !quiet {
        remember(m, &path);
    }
    let op = read_op(m, path, at.as_ref().and_then(|a| a.encoding.as_deref()).and_then(encoding::named).map(Enc));
    c.and(disk(op, move |out| Event::Loaded { doc, at, out, reload: false }))
}

fn loaded(m: &mut Model, doc: u32, at: Option<session::Place>, out: DiskOut, reload: bool) -> Cmd {
    let Some(d) = m.docs.get_mut(&doc) else { return done() };
    let l = match out {
        DiskOut::Loaded(l) => *l,
        DiskOut::Failed(e) => {
            let name = d.name();
            if reload {
                return done();
            }
            let Some((w, t)) = m.place_of_doc(doc) else { return done() };
            let window = m.windows[w].id;
            m.settings.recent.retain(|r| Some(r.as_str()) != m.docs[&doc].path.as_ref().and_then(|p| p.to_str()));
            m.drop_tab(w, t);
            if m.windows[w].tabs.is_empty() {
                let d = m.add_doc(None, Rope::default(), None);
                m.add_tab(window, d, None);
            }
            return both(ask(window, tf("Can't open {}", &[&name]), e, &["OK"], None, |_| None), render());
        }
        _ => return done(),
    };
    (d.encoding, d.bom, d.modified, d.created, d.size, d.readonly) = (l.encoding.0, l.bom, l.modified, l.created, l.size, l.readonly);
    d.conflict = false;
    d.gone = false;
    let mut c = done();
    if !l.whole {
        let w = m.place_of_doc(doc).map_or(0, |(w, _)| m.windows[w].id);
        c = toast(w, tf("Not all of it could be read as {}", &[l.encoding.0.title]));
    }
    let d = m.docs.get_mut(&doc).unwrap();
    if reload && !d.loading {
        let new = l.text.text();
        d.doc.eol = l.eol.unwrap_or(d.doc.eol);
        m.replace_all_text(doc, &new);
        let d = m.docs.get_mut(&doc).unwrap();
        d.doc.mark_saved();
        return c.and(settle_soon(m)).and(render());
    }
    d.loading = false;
    let name = d.name();
    let start = l.text.slice(0..l.text.clamp(l.text.len().min(2000))).into_owned();
    let wanted = at.as_ref().and_then(|a| a.syntax.as_deref()).and_then(visionaire_text::lang::by_name);
    let lang = wanted.unwrap_or_else(|| visionaire_text::lang::detect(Some(&name), &start));
    let eol = l.eol.unwrap_or(d.doc.eol);
    d.doc = Doc::new(l.text, lang);
    d.doc.eol = eol;
    let detect = m.settings.detect;
    let mut mode = m.settings.mode(&d.doc.lang.file);
    if detect {
        mode.style = style_of(edit::detect(&d.doc), mode.style);
    }
    d.mode = mode;
    let ids: Vec<u32> = m.views.iter().filter(|(_, p)| p.doc == doc).map(|(i, _)| *i).collect();
    let panes = m.place_of_doc(doc).map_or(vec![], |(w, t)| m.windows[w].tabs[t].panes.clone());
    for &id in &ids {
        let layout = m.layout(doc, m.views[&id].width);
        let v = View::new(&m.docs[&doc].doc, layout);
        let p = m.views.get_mut(&id).unwrap();
        let page = p.view.page;
        p.view = v;
        p.view.page = page;
    }
    // Unsaved text of the last time goes on top, so that it can be undone.
    if let Some(t) = at.as_ref().and_then(|a| a.text.as_ref()) {
        m.replace_all_text(doc, t);
    }
    // Places are those of the text as it was left.
    for id in ids {
        if let (Some(at), Some((d, p))) = (&at, m.pair(id)) {
            at.of(panes.iter().position(|p| *p == id).unwrap_or(0)).put(&d.doc, p);
            if at.line.is_some() {
                c = both(c, shell(ShellOp::Show { view: id, how: 1 }));
            }
        }
    }
    c.and(settle(m)).and(watch(m)).and(keep_soon(m)).and(render())
}

/// Watches what is open, and nothing else.
pub fn watch(m: &Model) -> Cmd {
    let files = m.docs.values().filter_map(|d| d.path.clone()).collect();
    let mut dirs: Vec<PathBuf> = vec![];
    for w in &m.windows {
        if let Some(f) = &w.folder {
            dirs.push(f.clone());
            dirs.extend(w.tree.open.iter().filter(|d| d.starts_with(f)).cloned());
        }
    }
    disk(DiskOp::Watch { files, dirs }, |_| Event::Idle)
}

fn disk_changed(m: &mut Model, paths: Vec<PathBuf>) -> Cmd {
    let mut c = done();
    let mut again = vec![];
    for p in &paths {
        if let Some(d) = m.by_path(p) {
            let path = p.clone();
            c = both(c, disk(DiskOp::Check { path }, move |out| Event::Checked { doc: d, out }));
        }
        for w in &m.windows {
            for dir in [Some(p.as_path()), p.parent()].into_iter().flatten() {
                if w.tree.dirs.contains_key(dir) && !again.contains(&(w.id, dir.to_path_buf())) {
                    again.push((w.id, dir.to_path_buf()));
                }
            }
        }
    }
    let windows: std::collections::BTreeSet<u32> = again.iter().map(|a| a.0).collect();
    for (w, d) in again {
        c = both(c, list(w, d));
    }
    for w in windows {
        c = both(c, files(m, w));
    }
    c
}

fn checked(m: &mut Model, doc: u32, out: DiskOut) -> Cmd {
    let DiskOut::Modified(time) = out else { return done() };
    let how = m.settings.on_conflict.clone();
    let window = m.place_of_doc(doc).map_or(0, |(w, _)| m.windows[w].id);
    let Some(d) = m.docs.get_mut(&doc) else { return done() };
    let Some(time) = time else {
        d.gone = true;
        return render();
    };
    d.gone = false;
    if (time - d.modified).abs() < 0.001 || d.loading {
        return render();
    }
    d.modified = time;
    let again = |m: &Model| {
        let d = &m.docs[&doc];
        disk(read_op(m, d.path.clone().unwrap(), Some(Enc(d.encoding))), move |out| Event::Loaded { doc, at: None, out, reload: true })
    };
    if !d.doc.is_changed() || how == "reload" {
        return again(m);
    }
    d.conflict = true;
    let name = d.name();
    if how == "keep" {
        return both(toast(window, tf("{} was changed by another program", &[&name])), render());
    }
    let id = m.windows.iter().find(|w| w.id == window).map_or(0, |w| w.id);
    let c = ask(id, tf("{} was changed by another program", &[&name]), t("It also has changes of yours that aren't saved."), &["Keep Mine", "Take the New One"], None, move |n| (n == 1).then(|| Event::Command { window: id, id: "file.reload".into(), arg: doc.to_string() }));
    both(c, render())
}

pub fn reload(m: &mut Model, doc: u32, encoding: Option<&'static encoding::Encoding>) -> Cmd {
    let Some(d) = m.docs.get(&doc) else { return done() };
    let Some(path) = d.path.clone() else { return done() };
    let e = encoding.unwrap_or(d.encoding);
    disk(read_op(m, path, Some(Enc(e))), move |out| Event::Loaded { doc, at: None, out, reload: true })
}

// ----- saving and closing ---------------------------------------------------------

pub fn save(m: &mut Model, doc: u32, path: Option<PathBuf>, lossy: bool, then: Then) -> Cmd {
    let window = m.place_of_doc(doc).map_or(m.front, |(w, _)| m.windows[w].id);
    let Some(d) = m.docs.get(&doc) else { return done() };
    if d.loading {
        return done();
    }
    let Some(to) = path.clone().or(d.path.clone()) else {
        let name = d.name();
        let dir = m.window(window).and_then(|w| w.folder.clone()).map_or(String::new(), |f| f.display().to_string());
        return save_as(window, doc, name, dir, then);
    };
    if d.conflict && path.is_none() {
        m.docs.get_mut(&doc).unwrap().conflict = false;
        let name = m.docs[&doc].name();
        return ask(window, tf("{} was changed by another program", &[&name]), t("Saving puts your text in place of the new one."), &["Save Anyway", "Cancel"], Some(0), move |n| {
            (n == 0).then(|| Event::SaveTo { doc, path: Some(to.clone()), lossy, then: then.clone() })
        });
    }
    if !lossy {
        let bad = d.encoding.missing(&d.doc.text, 1000);
        if !bad.is_empty() {
            let mut some: Vec<char> = bad.iter().map(|b| b.1).collect();
            some.dedup();
            let some: String = some.iter().take(12).flat_map(|c| [*c, ' ']).collect();
            let title = tf("{} doesn't have some of the letters", &[d.encoding.title]);
            return ask(window, title, tf("They would become question marks: {}", &[some.trim()]), &["Save as UTF-8", "Save Anyway", "Cancel"], Some(1), move |n| match n {
                0 => Some(Event::Command { window, id: "doc.encoding-save".into(), arg: doc.to_string() }),
                1 => Some(Event::SaveTo { doc, path: Some(to.clone()), lossy: true, then: then.clone() }),
                _ => None,
            });
        }
    }
    if m.settings.trim_on_save
        && let Some(view) = m.views.iter().find(|(_, p)| p.doc == doc).map(|(id, _)| *id)
    {
        let empty = m.settings.trim_empty;
        m.edit(view, Group::Other, |on, _, _| on.trim(empty, true));
    }
    let mark = m.settings.mark;
    let d = &m.docs[&doc];
    let revision = d.doc.revision;
    let op = DiskOp::Save { path: to.clone(), text: d.doc.text.clone(), encoding: Enc(d.encoding), bom: d.bom, mark };
    disk(op, move |out| Event::Saved { doc, revision, path: to, out, then })
}

pub fn save_as(window: u32, doc: u32, name: String, dir: String, then: Then) -> Cmd {
    Command::new(move |ctx| async move {
        if let Answer::Paths(p) = ctx.request_from_shell(ShellOp::SavePanel { window, name, dir }).await
            && let Some(p) = p.first()
        {
            ctx.send_event(Event::SaveTo { doc, path: Some(p.into()), lossy: false, then });
        }
    })
}

fn saved(m: &mut Model, doc: u32, revision: u64, path: PathBuf, out: DiskOut, then: Then) -> Cmd {
    let window = m.place_of_doc(doc).map_or(m.front, |(w, _)| m.windows[w].id);
    let Some(d) = m.docs.get_mut(&doc) else { return done() };
    let DiskOut::Saved { modified, size, .. } = out else {
        let e = if let DiskOut::Failed(e) = out { e } else { String::new() };
        return ask(window, tf("Can't save {}", &[&path.file_name().unwrap_or_default().to_string_lossy()]), e, &["OK"], None, |_| None);
    };
    let renamed = d.path.as_ref() != Some(&path);
    (d.modified, d.size, d.conflict, d.gone, d.readonly) = (modified, size, false, false, false);
    d.path = Some(path.clone());
    if d.doc.revision == revision {
        d.doc.mark_saved();
    }
    let mut c = done();
    if renamed {
        remember(m, &path);
        let d = m.docs.get_mut(&doc).unwrap();
        if d.doc.lang.id == visionaire_text::lang::plain() {
            let name = d.name();
            let start = d.doc.text.slice(0..d.doc.text.clamp(d.doc.text.len().min(2000))).into_owned();
            let l = visionaire_text::lang::detect(Some(&name), &start);
            run::set_lang(m, doc, l);
        }
        c = watch(m);
    }
    let next = match then {
        Then::Nothing => done(),
        Then::CloseTab(tab) => close_tab(m, tab, false),
        Then::CloseWindow(w) => close_window(m, w, false),
        Then::Quit => run::run(m, 0, "app.quit", ""),
    };
    c.and(next).and(keep_soon(m)).and(render())
}

pub fn close_tab(m: &mut Model, tab: u32, sure: bool) -> Cmd {
    let Some((w, t)) = m.windows.iter().enumerate().find_map(|(i, w)| Some((i, w.tabs.iter().position(|t| t.id == tab)?))) else { return done() };
    let window = m.windows[w].id;
    let doc = m.windows[w].tabs[t].doc;
    let d = &m.docs[&doc];
    if !sure && d.is_changed() {
        m.windows[w].active = t;
        let title = tf("Save the changes to {}?", &[&d.name()]);
        let c = ask(window, title, t_lost(), &["Save", "Don't Save", "Cancel"], Some(1), move |n| match n {
            0 => Some(Event::SaveTo { doc, path: None, lossy: false, then: Then::CloseTab(tab) }),
            1 => Some(Event::CloseTab { tab, sure: true }),
            _ => None,
        });
        return both(c, render());
    }
    m.drop_tab(w, t);
    let mut c = done();
    if m.windows[w].tabs.is_empty() {
        if m.windows[w].folder.is_some() {
            let d = m.add_doc(None, Rope::default(), None);
            m.add_tab(window, d, None);
        } else {
            m.windows.remove(w);
            c = shell(ShellOp::CloseWindow { window });
        }
    }
    c.and(watch(m)).and(keep_soon(m)).and(render())
}

fn t_lost() -> String {
    t("They are lost if you don't.")
}

pub fn close_window(m: &mut Model, window: u32, sure: bool) -> Cmd {
    let Some(w) = m.windows.iter().position(|w| w.id == window) else { return done() };
    let changed: Vec<u32> = m.windows[w].tabs.iter().map(|t| t.doc).filter(|d| m.docs[d].is_changed()).collect();
    if !sure && !changed.is_empty() {
        let (first, n) = (changed[0], changed.len());
        let title = if n == 1 { tf("Save the changes to {}?", &[&m.docs[&first].name()]) } else { tn("{} document has changes that aren't saved|{} documents have changes that aren't saved", n) };
        let buttons = if n == 1 { ["Save", "Don't Save", "Cancel"] } else { ["Save All", "Don't Save", "Cancel"] };
        return ask(window, title, t_lost(), &buttons, Some(1), move |n| match n {
            // One after another: each comes back here until none is left.
            0 => Some(Event::SaveTo { doc: first, path: None, lossy: false, then: Then::CloseWindow(window) }),
            1 => Some(Event::CloseWindow { window, sure: true }),
            _ => None,
        });
    }
    while !m.windows[w].tabs.is_empty() {
        m.drop_tab(w, 0);
    }
    m.windows.remove(w);
    if m.front == window {
        m.front = m.windows.last().map_or(0, |w| w.id);
    }
    shell(ShellOp::CloseWindow { window }).and(watch(m)).and(keep_soon(m)).and(render())
}

// ----- after an edit -----------------------------------------------------------------

/// Runs an edit and does what every edit needs after it.
pub fn changed(m: &mut Model, view: u32, f: impl FnOnce(&mut Model) -> bool) -> Cmd {
    if !f(m) {
        let locked = m.doc_of(view).is_some_and(|d| d.locked);
        let w = m.place(view).map_or(0, |(w, _)| m.windows[w].id);
        return if locked { both(shell(ShellOp::Beep), toast(w, t("Editing is prevented"))) } else { done() };
    }
    let Some(doc) = m.views.get(&view).map(|p| p.doc) else { return done() };
    let c = refind(m, doc, false);
    c.and(settle_soon(m)).and(show(view))
}

pub fn settle_soon(m: &mut Model) -> Cmd {
    if m.settling {
        return done();
    }
    m.settling = true;
    Command::request_from_shell(LaterOp(300)).then_send(|_| Event::Settle)
}

pub fn keep_soon(m: &mut Model) -> Cmd {
    if m.keeping || !m.started {
        return done();
    }
    m.keeping = true;
    Command::request_from_shell(LaterOp(1500)).then_send(|_| Event::Keep)
}

/// Reads what is on the screen again: outline, counts, warnings, places found.
fn settle(m: &mut Model) -> Cmd {
    m.settling = false;
    let mut c = keep_soon(m);
    let seen: Vec<u32> = m.windows.iter().filter_map(|w| w.tab().map(|t| t.doc)).collect();
    for id in seen {
        c = both(c, refind(m, id, true));
        let Some(d) = m.docs.get_mut(&id) else { continue };
        if d.read_revision == d.doc.revision || d.loading {
            continue;
        }
        d.read_revision = d.doc.revision;
        let revision = d.doc.revision;
        let op = WorkOp::Read { text: d.doc.text.clone(), lang: d.doc.lang.clone(), selected: vec![], encoding: Enc(d.encoding), eol: d.doc.eol, outline: true, stop: d.reading.next() };
        c = both(c, work(op, move |out| Event::Read { doc: id, revision, out }));
    }
    c
}

/// Looks for all places again when they are shown and the text or the
/// question changed. Large texts wait until the typing stops.
pub fn refind(m: &mut Model, doc: u32, large: bool) -> Cmd {
    let open = m.place_of_doc(doc).is_some_and(|(w, _)| m.windows[w].bar > 0);
    let q = m.find.clone();
    let within = if m.in_selection { m.within.clone() } else { vec![] };
    let Some(d) = m.docs.get_mut(&doc) else { return done() };
    if q.text.is_empty() || !(open || m.highlight) {
        d.found = None;
        d.now = None;
        return done();
    }
    if d.found.as_ref().is_some_and(|f| f.query == q && f.within == within && f.revision == d.doc.revision) {
        return done();
    }
    let revision = d.doc.revision;
    let stop = d.finding.next();
    if d.doc.text.len() <= SMALL {
        let (ranges, error) = match Finder::new(&q) {
            Ok(f) => (f.all(&d.doc.text.text(), &within, &stop), None),
            Err(e) => (vec![], Some(e)),
        };
        d.found = Some(Found { query: q, within, revision, ranges, error });
        return done();
    }
    if !large && d.found.as_ref().is_some_and(|f| f.query == q) {
        return done();
    }
    let op = WorkOp::Find { text: d.doc.text.clone(), query: q.clone(), within: within.clone(), stop };
    work(op, move |out| Event::Found { doc, revision, query: q, within, out })
}

// ----- typing --------------------------------------------------------------------------

fn insert(m: &mut Model, view: u32, text: &str) -> Cmd {
    if let Some((d, p)) = m.pair(view)
        && let Some(r) = p.view.marked.take()
    {
        // What was composed is now sure: one step to undo with its making.
        p.view.select(&d.doc, vec![Sel::new(r.start, r.end)], 0);
        let c = changed(m, view, |m| m.edit(view, Group::Compose, |on, _, _| on.insert(text)));
        if let Some((d, _)) = m.pair(view) {
            d.doc.close_group();
        }
        return c;
    }
    let one = text.chars().count() == 1;
    let c = changed(m, view, |m| {
        m.edit(view, if one { Group::Type } else { Group::Other }, |on, _, d| on.typed(text, &d.mode.help, &d.closers))
    });
    let auto = m.doc_of(view).is_some_and(|d| d.mode.complete_auto);
    let min = m.settings.complete_min as usize;
    let word = m.pair(view).map_or(0, |(d, p)| d.doc.text.slice(visionaire_text::view::word_left(&d.doc, p.view.main_sel().head)..p.view.main_sel().head).chars().count());
    if auto && one && word >= min && text.chars().all(|c| c.is_alphanumeric() || c == '_') {
        let w = m.place(view).map_or(0, |(w, _)| m.windows[w].id);
        return both(c, shell(ShellOp::Perform { window: w, what: "complete".into(), arg: "auto".into() }));
    }
    c
}

fn compose(m: &mut Model, view: u32, text: &str, at: Range<usize>, instead: Option<Range<usize>>) -> Cmd {
    let Some((d, p)) = m.pair(view) else { return done() };
    if !d.can_edit() {
        return shell(ShellOp::Beep);
    }
    let r = instead.or(p.view.marked.clone()).unwrap_or(p.view.main_sel().range());
    let r = d.doc.text.clamp(r.start)..d.doc.text.clamp(r.end);
    if p.view.marked.is_none() {
        d.doc.close_group();
    }
    let was = Sel::new(r.start, r.end);
    p.view.select(&d.doc, vec![was], 0);
    p.view.marked = None;
    let c = changed(m, view, |m| {
        m.edit(view, Group::Compose, |on, _, _| {
            let mut e = on.insert(text);
            e.sels = vec![Sel::new(r.start + at.start, r.start + at.end)];
            e
        })
    });
    if let Some((_, p)) = m.pair(view) {
        p.view.marked = (!text.is_empty()).then(|| r.start..r.start + text.len());
    }
    c
}

// ----- the mouse -------------------------------------------------------------------------

fn unit_at(d: &Doc, unit: u32, at: usize) -> Range<usize> {
    match unit {
        2 => {
            // On a bracket all that it holds is taken.
            if let Some(b) = d.text.byte_at(at).filter(|b| b"()[]{}".contains(b))
                && let Some(o) = pair::matching(d, at)
            {
                let _ = b;
                return at.min(o)..at.max(o) + 1;
            }
            view::word_at(d, at)
        }
        3 => d.text.line_full(d.text.line_of(at)),
        _ => at..at,
    }
}

fn point(m: &mut Model, view: u32, at: Point) -> Cmd {
    let drag = m.drag.clone();
    if at.phase == Phase::Up {
        m.drag = None;
        return render();
    }
    let Some((d, p)) = m.pair(view) else { return done() };
    d.closers.clear();
    d.doc.close_group();
    let row = p.view.row_at(&d.doc, at.row);
    let (place, up) = p.view.at_x(&d.doc, &row, at.x);
    if at.phase == Phase::Down {
        let unit = at.clicks.clamp(1, 3);
        if at.alt && at.shift {
            // A box from the caret to here.
            let s = p.view.main_sel();
            let r = p.view.row_of(&d.doc, s.anchor, s.up);
            let from = (r.row, p.view.x_of(&d.doc, &r, s.anchor));
            p.view.select_box(&d.doc, from, (at.row, at.x));
            m.drag = Some(Drag { view, unit: 1, origin: 0..0, others: vec![], from, boxed: true });
            return render();
        }
        let mut origin = unit_at(&d.doc, unit, place);
        let mut others = vec![];
        if at.shift {
            let s = p.view.main_sel();
            origin = s.anchor..s.anchor;
            let mut n = Sel::new(s.anchor, place);
            n.up = up;
            p.view.select(&d.doc, vec![n], 0);
        } else {
            let mut n = Sel::new(origin.start, origin.end);
            n.up = up && unit == 1;
            if at.cmd {
                others = p.view.sels.clone();
                // A click on a caret that is there takes it away.
                if unit == 1 && others.len() > 1 && others.iter().any(|s| s.is_caret() && s.head == place) {
                    others.retain(|s| s.head != place);
                    p.view.select(&d.doc, others, 0);
                    return render();
                }
                if unit > 1 {
                    others.retain(|s| !(s.range().start >= origin.start && s.range().end <= origin.end));
                }
            }
            let mut all = others.clone();
            all.push(n);
            let last = all.len() - 1;
            p.view.select(&d.doc, all, last);
        }
        m.drag = Some(Drag { view, unit, origin, others, from: (at.row, at.x), boxed: at.alt });
        return render();
    }
    let Some(g) = drag.filter(|g| g.view == view) else { return done() };
    if g.boxed {
        p.view.select_box(&d.doc, g.from, (at.row, at.x));
        return render();
    }
    let here = unit_at(&d.doc, if g.unit == 2 { 1 } else { g.unit }, place);
    let here = if g.unit == 2 { view::word_at(&d.doc, place) } else { here };
    let mut n = if place >= g.origin.start { Sel::new(g.origin.start, here.end.max(g.origin.end)) } else { Sel::new(g.origin.end, here.start) };
    if g.unit == 1 {
        n = Sel::new(g.origin.start, place);
    }
    n.up = up && g.unit == 1;
    let mut all = g.others.clone();
    all.push(n);
    let last = all.len() - 1;
    p.view.select(&d.doc, all, last);
    render()
}

fn drop_text(m: &mut Model, view: u32, row: u64, x: f32, text: &str, moves: bool) -> Cmd {
    let Some((d, p)) = m.pair(view) else { return done() };
    let r = p.view.row_at(&d.doc, row);
    let (at, _) = p.view.at_x(&d.doc, &r, x);
    let text = extra::with_eol(text, d.doc.eol);
    let sels = p.view.sels.clone();
    if moves && sels.iter().any(|s| !s.is_caret() && s.range().start <= at && at <= s.range().end) {
        return done();
    }
    let mut changes: Vec<visionaire_text::doc::Change> = vec![];
    if moves {
        changes.extend(sels.iter().filter(|s| !s.is_caret()).map(|s| visionaire_text::doc::Change::new(s.range(), "")));
    }
    let i = changes.partition_point(|c| c.at.start < at);
    changes.insert(i, visionaire_text::doc::Change::new(at..at, text.clone()));
    let gone: usize = changes[..i].iter().map(|c| c.at.len()).sum();
    let start = at - gone;
    let e = edit::Edit { changes, sels: vec![Sel::new(start, start + text.len())], main: 0, closers: vec![] };
    changed(m, view, |m| m.apply(view, e, Group::Other))
}

/// The settings changed: `key` or, when it is empty, any of them.
pub fn settings_changed(m: &mut Model, key: &str) -> Cmd {
    m.settings_stamp += 1;
    let rows = ["mono_font", "mono_size", "font", "font_size"];
    if key.is_empty() || rows.contains(&key) {
        m.metrics.clear();
    }
    let docs: Vec<u32> = m.docs.keys().copied().collect();
    let mode = ["", "wrap", "hang", "tab", "spaces", "pairs", "auto_indent", "smart_quotes", "smart_dashes", "spell", "complete_auto", "modes"];
    if rows.contains(&key) || mode.contains(&key) {
        for id in docs {
            let d = m.docs.get_mut(&id).unwrap();
            let new = m.settings.mode(&d.doc.lang.file);
            let old = std::mem::replace(&mut d.mode, new);
            for (own, take) in [("mono", 0), ("wrap", 1), ("style", 2), ("spell", 3)] {
                if d.own.contains(own) || (take == 2 && d.path.is_some()) {
                    match take {
                        0 => d.mode.mono = old.mono,
                        1 => d.mode.wrap = old.wrap,
                        2 => d.mode.style = old.style,
                        _ => d.mode.spell = old.spell,
                    }
                }
            }
            m.reflow(id);
        }
    }
    let kept = disk(DiskOp::Keep { name: "settings.json".into(), text: Rope::new(&m.settings.write()) }, |out| Event::Failed { window: 0, title: t("Can't keep the settings"), out });
    both(kept, render())
}
