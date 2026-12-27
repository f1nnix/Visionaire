//! What the macOS app talks to. Places in a text are in UTF-16 here, as the
//! system counts them; inside they are bytes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use visionaire_app::app::{Event, Phase, Point};
use visionaire_app::commands;
use visionaire_app::effects::{Answer, ShellOp};
use visionaire_app::model::{Fonts, Model, PaletteRow};
use visionaire_app::run;
use visionaire_app::state::{self, EditorState, FindState, HitRow, OutlineRow, StatusItem, TabState, TreeRow, WindowState};
use visionaire_app::tr;
use visionaire_runtime::{Do, Engine};
use visionaire_text::doc::{Doc, Eol};
use visionaire_text::edit::Erase;
use visionaire_text::encoding;
use visionaire_text::extra::{self, CountBy};
use visionaire_text::frame::{self, Look};
use visionaire_text::lang;
use visionaire_text::lex::Kind;
use visionaire_text::measure::{Measure, Metrics};
use visionaire_text::view::{Layout, Motion, View};

uniffi::setup_scaffolding!();

// ----- the shapes of things ------------------------------------------------------

#[uniffi::remote(Record)]
pub struct TabState {
    pub id: u32,
    pub title: String,
    pub tip: String,
    pub changed: bool,
    pub gone: bool,
}
#[uniffi::remote(Record)]
pub struct StatusItem {
    pub id: String,
    pub text: String,
    pub tip: String,
}
#[uniffi::remote(Record)]
pub struct FindState {
    pub bar: u32,
    pub text: String,
    pub with: String,
    pub regex: bool,
    pub case: bool,
    pub word: bool,
    pub loose: bool,
    pub in_selection: bool,
    pub count: u64,
    pub now: u64,
    pub error: String,
}
#[uniffi::remote(Record)]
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
#[uniffi::remote(Record)]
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
    pub tree_stamp: u64,
    pub outline_stamp: u64,
    pub hits_stamp: u64,
    pub warnings_stamp: u64,
}
#[derive(uniffi::Record)]
pub struct DocumentState {
    pub name: String,
    pub path: String,
    pub changed: bool,
    pub syntax: String,
    pub eol: String,
    pub encoding: String,
    pub tab: u32,
    pub spaces: bool,
    pub wrap: bool,
}
#[uniffi::remote(Record)]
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
#[uniffi::remote(Record)]
pub struct OutlineRow {
    pub title: String,
    pub kind: String,
    pub depth: u32,
    pub start: u64,
    pub line: u64,
    pub current: bool,
}
#[uniffi::remote(Record)]
pub struct HitRow {
    pub file: u32,
    pub hit: Option<u32>,
    pub title: String,
    pub detail: String,
    pub from: u32,
    pub to: u32,
    pub open: bool,
    pub line: u64,
}
#[uniffi::remote(Record)]
pub struct PaletteRow {
    pub title: String,
    pub detail: String,
    pub key: String,
    pub id: String,
    pub arg: String,
    pub hits: Vec<u32>,
    pub on: bool,
}
#[uniffi::remote(Enum)]
pub enum ShellOp {
    Ask { window: u32, title: String, text: String, buttons: Vec<String>, danger: Option<u32> },
    OpenPanel { window: u32, folders: bool, dir: String, title: String, kinds: Vec<String> },
    SavePanel { window: u32, name: String, dir: String },
    Copy { text: String },
    Toast { window: u32, text: String },
    Beep,
    Reveal { path: String },
    OpenUrl { url: String },
    Trash { path: String },
    NewWindow { window: u32, frame: String },
    FocusWindow { window: u32 },
    CloseWindow { window: u32 },
    Show { view: u32, how: u32 },
    Perform { window: u32, what: String, arg: String },
    Quit,
}
#[uniffi::remote(Enum)]
pub enum Answer {
    None,
    Button(u32),
    Paths(Vec<String>),
}

/// Something for the shell to do: nothing but drawing again when `op` is none.
#[derive(uniffi::Record)]
pub struct Act {
    pub id: Option<u64>,
    pub op: Option<ShellOp>,
}

#[derive(uniffi::Record, Clone, Copy)]
pub struct Span {
    pub start: u64,
    pub len: u64,
}
#[derive(uniffi::Record)]
pub struct Place {
    pub row: u64,
    pub x: f32,
    /// How far the row goes, for the end of what is asked for.
    pub end_x: f32,
}
#[derive(uniffi::Record)]
pub struct MenuItem {
    pub depth: u32,
    pub title: String,
    pub id: String,
    pub arg: String,
    pub key: String,
    /// A menu filled when it opens.
    pub list: String,
}
#[derive(uniffi::Record)]
pub struct CommandState {
    pub enabled: bool,
    pub on: bool,
}
#[derive(uniffi::Record)]
pub struct PaletteState {
    pub mode: String,
    pub query: String,
    pub rows: Vec<PaletteRow>,
    pub picked: u32,
}
#[derive(uniffi::Record)]
pub struct Pair {
    pub name: String,
    pub text: String,
}
#[derive(uniffi::Record)]
pub struct Warning {
    pub line: u64,
    pub text: String,
    pub at: u64,
}
#[derive(uniffi::Record)]
pub struct Said {
    pub from: String,
    pub text: String,
    pub good: bool,
}
/// A piece of text of one colour.
#[derive(uniffi::Record)]
pub struct Piece {
    pub text: String,
    pub kind: u32,
}
#[derive(uniffi::Record)]
pub struct FolderState {
    pub text: String,
    pub with: String,
    pub regex: bool,
    pub case: bool,
    pub word: bool,
    pub running: bool,
    pub more: bool,
    pub error: String,
    pub count: u64,
    pub files: u64,
}
#[derive(uniffi::Record)]
pub struct Language {
    pub name: String,
    pub kind: String,
    pub endings: Vec<String>,
    pub own: bool,
}

/// What the core needs of the shell while it works.
#[uniffi::export(with_foreign)]
pub trait Shell: Send + Sync {
    /// Something is ready: call `pump` on the main thread. Comes from any.
    fn wake(&self);
    /// How wide the 256 letters of a page are.
    fn widths(&self, font: String, mono: bool, size: f32, page: u32) -> Vec<f32>;
    /// How wide each UTF-16 unit of a line is when it is set as a whole.
    fn shape(&self, font: String, mono: bool, size: f32, text: String) -> Vec<f32>;
}

struct Font {
    shell: Arc<dyn Shell>,
    name: String,
    mono: bool,
    size: f32,
}
impl Measure for Font {
    fn page(&self, page: u32) -> Vec<f32> {
        self.shell.widths(self.name.clone(), self.mono, self.size, page)
    }
    fn shape(&self, line: &str) -> Vec<f32> {
        self.shell.shape(self.name.clone(), self.mono, self.size, line.into())
    }
}
struct Set(Arc<dyn Shell>);
impl Fonts for Set {
    fn measure(&self, name: &str, mono: bool, size: f32) -> Arc<dyn Measure> {
        Arc::new(Font { shell: self.0.clone(), name: name.into(), mono, size })
    }
}

fn acts(d: Vec<Do>) -> Vec<Act> {
    d.into_iter()
        .map(|d| match d {
            Do::Render => Act { id: None, op: None },
            Do::Shell(id, op) => Act { id, op: Some(op) },
        })
        .collect()
}

#[derive(uniffi::Object)]
pub struct Core {
    engine: Mutex<Engine>,
    shell: Arc<dyn Shell>,
}

impl Core {
    fn send(&self, e: Event) -> Vec<Act> {
        acts(self.engine.lock().send(e))
    }
    /// Something about a view and its document; `None` when there is no such view.
    fn with<T>(&self, view: u32, f: impl FnOnce(&Model, &Doc, &View) -> T) -> Option<T> {
        let e = self.engine.lock();
        let p = e.model.views.get(&view)?;
        Some(f(&e.model, &e.model.docs.get(&p.doc)?.doc, &p.view))
    }
    fn bytes(&self, view: u32, s: Span) -> Option<std::ops::Range<usize>> {
        self.with(view, |_, d, _| d.text.from16(s.start as usize)..d.text.from16((s.start + s.len) as usize))
    }
}

fn span(d: &Doc, r: std::ops::Range<usize>) -> Span {
    let start = d.text.to16(r.start) as u64;
    Span { start, len: d.text.to16(r.end) as u64 - start }
}

#[uniffi::export]
impl Core {
    #[uniffi::constructor]
    pub fn new(support: String, shell: Arc<dyn Shell>) -> Arc<Core> {
        let ring = shell.clone();
        let engine = Engine::new(Path::new(&support), Some(Arc::new(Set(shell.clone()))), Arc::new(move || ring.wake()));
        Arc::new(Core { engine: Mutex::new(engine), shell })
    }

    pub fn start(&self, files: Vec<String>, folders: Vec<String>, languages: Vec<String>) -> Vec<Act> {
        let p = |v: Vec<String>| v.into_iter().map(PathBuf::from).collect();
        acts(self.engine.lock().start(p(files), p(folders), languages))
    }
    pub fn pump(&self) -> Vec<Act> {
        acts(self.engine.lock().pump())
    }
    pub fn answer(&self, id: u64, answer: Answer) -> Vec<Act> {
        acts(self.engine.lock().answer(id, answer))
    }
    pub fn command(&self, window: u32, id: String, arg: String) -> Vec<Act> {
        self.send(Event::Command { window, id, arg })
    }
    pub fn open(&self, window: u32, paths: Vec<String>, line: u32, column: u32) -> Vec<Act> {
        let (folders, files) = paths.into_iter().map(PathBuf::from).partition(|p: &PathBuf| p.is_dir());
        self.send(Event::Open { window, files, folders, at: (line > 0).then_some((line as usize, column.max(1) as usize)) })
    }

    // ----- typing

    pub fn insert(&self, view: u32, text: String) -> Vec<Act> {
        self.send(Event::Insert { view, text })
    }
    pub fn paste(&self, view: u32, text: String, exactly: bool) -> Vec<Act> {
        self.send(Event::Paste { view, text, exactly })
    }
    /// `at` is a range of `text`, `instead` one of the document.
    pub fn compose(&self, view: u32, text: String, at: Span, instead: Option<Span>) -> Vec<Act> {
        let instead = instead.and_then(|s| self.bytes(view, s));
        let b = |n: u64| visionaire_text::rope::byte_of16(&text, n as usize);
        let at = b(at.start)..b(at.start + at.len);
        self.send(Event::Compose { view, text, at, instead })
    }
    pub fn composed(&self, view: u32) -> Vec<Act> {
        self.send(Event::Composed { view })
    }
    pub fn insert_at(&self, view: u32, text: String, instead: Span) -> Vec<Act> {
        match self.bytes(view, instead) {
            Some(instead) => self.send(Event::InsertAt { view, text, instead }),
            None => vec![],
        }
    }
    /// In the order of `Motion`.
    pub fn go(&self, view: u32, motion: u32, extend: bool) -> Vec<Act> {
        use Motion::*;
        let all = [Left, Right, WordLeft, WordRight, Up, Down, PageUp, PageDown, RowStart, RowEnd, LineStart, LineEnd, DocStart, DocEnd, BlockUp, BlockDown];
        all.get(motion as usize).map_or(vec![], |m| self.send(Event::Move { view, motion: *m, extend }))
    }
    /// In the order of `Erase`.
    pub fn erase(&self, view: u32, what: u32) -> Vec<Act> {
        use Erase::*;
        [Back, Forward, WordBack, WordForward, ToLineStart, ToLineEnd].get(what as usize).map_or(vec![], |w| self.send(Event::Erase { view, what: *w }))
    }
    pub fn newline(&self, view: u32) -> Vec<Act> {
        self.send(Event::Newline { view })
    }
    pub fn tab(&self, view: u32, back: bool) -> Vec<Act> {
        self.send(Event::Tab { view, back })
    }

    // ----- the mouse

    /// `phase`: 0 down, 1 drag, 2 up. `keys`: 1 shift, 2 command, 4 option.
    pub fn point(&self, view: u32, row: u64, x: f32, phase: u32, clicks: u32, keys: u32) -> Vec<Act> {
        let phase = [Phase::Down, Phase::Drag, Phase::Up][phase.min(2) as usize];
        self.send(Event::Point { view, at: Point { row, x, phase, clicks, shift: keys & 1 > 0, cmd: keys & 2 > 0, alt: keys & 4 > 0 } })
    }
    pub fn drop_text(&self, view: u32, row: u64, x: f32, text: String, moves: bool) -> Vec<Act> {
        self.send(Event::Drop { view, row, x, text, moves })
    }
    pub fn select(&self, view: u32, at: Span) -> Vec<Act> {
        self.bytes(view, at).map_or(vec![], |range| self.send(Event::Select { view, range }))
    }
    pub fn size(&self, view: u32, width: f32, rows: u64) -> Vec<Act> {
        self.send(Event::Size { view, width, rows })
    }
    pub fn fonts_changed(&self) -> Vec<Act> {
        self.send(Event::Fonts)
    }
    pub fn scrolled(&self, view: u32, top: f32) {
        if let Some(p) = self.engine.lock().model.views.get_mut(&view) {
            p.top = top;
        }
    }
    pub fn idle(&self) -> Vec<Act> {
        self.send(Event::Idle)
    }
    /// Something is written to the disk before the program may end.
    pub fn flush(&self) {
        self.engine.lock().flush()
    }

    // ----- what to draw

    pub fn frame(&self, view: u32, first: u64, count: u32, left: f32, right: f32) -> Vec<u8> {
        let mut e = self.engine.lock();
        let m = &mut e.model;
        let (set, find) = (&m.settings, &m.find);
        let Some(p) = m.views.get_mut(&view) else { return vec![] };
        let Some(d) = m.docs.get(&p.doc) else { return vec![] };
        let found = d.found.as_ref().filter(|f| f.query == *find).map_or(&[][..], |f| &f.ranges[..]);
        let bad: Vec<_> = d.missing.iter().map(|(at, c)| *at..at + c.len_utf8()).collect();
        let look = Look {
            first,
            count: count as usize,
            clip: Some((left, right)),
            signs: set.invisibles,
            guides: set.guides,
            links: set.links,
            same: set.show_same,
            pairs: set.show_pairs,
            plain: false,
            found,
            now: d.now.clone(),
            bad: &bad,
            tab: d.mode.style.tab,
        };
        frame::frame(&d.doc, &mut p.view, &look)
    }
    pub fn window(&self, id: u32) -> Option<WindowState> {
        state::window(&self.engine.lock().model, id)
    }
    /// What AppleScript asks of a tab.
    pub fn document(&self, window: u32, tab: u32) -> Option<DocumentState> {
        let e = self.engine.lock();
        let d = e.model.doc_of_tab(window, tab)?;
        Some(DocumentState {
            name: d.name(),
            path: d.path.as_ref().map_or(String::new(), |p| p.display().to_string()),
            changed: d.is_changed(),
            syntax: d.doc.lang.name().into(),
            eol: d.doc.eol.name().into(),
            encoding: d.encoding.title.into(),
            tab: d.mode.style.tab as u32,
            spaces: d.mode.style.spaces,
            wrap: d.mode.wrap,
        })
    }
    pub fn document_text(&self, window: u32, tab: u32) -> String {
        self.engine.lock().model.doc_of_tab(window, tab).map_or(String::new(), |d| d.doc.text.text())
    }
    pub fn windows(&self) -> Vec<u32> {
        self.engine.lock().model.windows.iter().map(|w| w.id).collect()
    }
    pub fn tree(&self, window: u32) -> Vec<TreeRow> {
        state::tree(&self.engine.lock().model, window)
    }
    pub fn outline(&self, window: u32) -> Vec<OutlineRow> {
        state::outline(&self.engine.lock().model, window)
    }
    pub fn hits(&self, window: u32) -> Vec<HitRow> {
        state::hits(&self.engine.lock().model, window)
    }
    pub fn folder_find(&self, window: u32) -> FolderState {
        let e = self.engine.lock();
        let h = e.model.windows.iter().find(|w| w.id == window).map(|w| &w.hits);
        let q = h.map(|h| h.query.clone()).unwrap_or_default();
        FolderState {
            text: q.text,
            regex: q.regex,
            case: q.case,
            word: q.word,
            with: h.map_or(String::new(), |h| h.with.clone()),
            running: h.is_some_and(|h| h.running),
            more: h.is_some_and(|h| h.more),
            error: h.and_then(|h| h.error.clone()).unwrap_or_default(),
            count: h.map_or(0, |h| h.hits.iter().map(|f| f.hits.len() as u64).sum()),
            files: h.map_or(0, |h| h.hits.len() as u64),
        }
    }
    pub fn info(&self, window: u32) -> Vec<Pair> {
        state::info(&self.engine.lock().model, window).into_iter().map(|(name, text)| Pair { name, text }).collect()
    }
    pub fn warnings(&self, window: u32) -> Vec<Warning> {
        state::warnings(&self.engine.lock().model, window).into_iter().map(|(line, text, at)| Warning { line, text, at }).collect()
    }
    pub fn palette(&self, window: u32) -> Option<PaletteState> {
        let e = self.engine.lock();
        let p = e.model.windows.iter().find(|w| w.id == window)?.palette.as_ref()?;
        Some(PaletteState { mode: p.mode.clone(), query: p.query.clone(), rows: p.rows.clone(), picked: p.picked as u32 })
    }
    pub fn console(&self) -> Vec<Said> {
        self.engine.lock().model.console.iter().map(|(from, text, good)| Said { from: from.clone(), text: text.clone(), good: *good }).collect()
    }

    // ----- the text, for the system: input methods, accessibility, services

    pub fn selection(&self, view: u32) -> Span {
        self.with(view, |_, d, v| span(d, v.main_sel().range())).unwrap_or(Span { start: 0, len: 0 })
    }
    pub fn selections(&self, view: u32) -> Vec<Span> {
        self.with(view, |_, d, v| v.sels.iter().take(1000).map(|s| span(d, s.range())).collect()).unwrap_or_default()
    }
    pub fn marked(&self, view: u32) -> Option<Span> {
        self.with(view, |_, d, v| v.marked.clone().map(|r| span(d, r))).flatten()
    }
    pub fn length(&self, view: u32) -> u64 {
        self.with(view, |_, d, _| d.text.len16() as u64).unwrap_or(0)
    }
    pub fn text(&self, view: u32, at: Span) -> String {
        self.with(view, |_, d, _| {
            let end = (at.start.saturating_add(at.len)).min(d.text.len16() as u64);
            d.text.slice(d.text.from16(at.start.min(end) as usize)..d.text.from16(end as usize)).into_owned()
        })
        .unwrap_or_default()
    }
    /// Where a range is: its row, its start, and its end or the row's.
    pub fn place(&self, view: u32, at: Span) -> Place {
        self.with(view, |_, d, v| {
            let (a, b) = (d.text.from16(at.start as usize), d.text.from16((at.start + at.len) as usize));
            let row = v.row_of(d, a, false);
            Place { row: row.row, x: v.x_of(d, &row, a), end_x: v.x_of(d, &row, b.clamp(row.start, row.end)) }
        })
        .unwrap_or(Place { row: 0, x: 0.0, end_x: 0.0 })
    }
    pub fn at(&self, view: u32, row: u64, x: f32) -> u64 {
        self.with(view, |_, d, v| {
            let r = v.row_at(d, row);
            d.text.to16(v.at_x(d, &r, x).0) as u64
        })
        .unwrap_or(0)
    }
    /// The range of a row, for what is seen and for reading aloud.
    pub fn row_span(&self, view: u32, row: u64) -> Span {
        self.with(view, |_, d, v| {
            let r = v.row_at(d, row);
            span(d, r.start..r.end)
        })
        .unwrap_or(Span { start: 0, len: 0 })
    }
    pub fn line_span(&self, view: u32, line: u64) -> Span {
        self.with(view, |_, d, _| span(d, d.text.line_full((line as usize).min(d.text.lines() - 1)))).unwrap_or(Span { start: 0, len: 0 })
    }
    pub fn line_of(&self, view: u32, at: u64) -> u64 {
        self.with(view, |_, d, _| d.text.line_of(d.text.from16(at as usize)) as u64).unwrap_or(0)
    }
    pub fn total_rows(&self, view: u32) -> u64 {
        self.with(view, |_, _, v| v.total_rows()).unwrap_or(1)
    }
    pub fn selected(&self, view: u32) -> String {
        self.engine.lock().model.selected(view)
    }
    /// What is selected, in pieces of one colour.
    pub fn selected_pieces(&self, view: u32) -> Vec<Piece> {
        self.with(view, |_, d, v| {
            let mut out: Vec<Piece> = vec![];
            let mut put = |t: &str, kind: Kind| {
                let kind = kind as u32;
                match out.last_mut() {
                    Some(p) if p.kind == kind => p.text.push_str(t),
                    _ if t.is_empty() => {}
                    _ => out.push(Piece { text: t.into(), kind }),
                }
            };
            for (i, s) in v.sels.iter().filter(|s| !s.is_caret()).enumerate() {
                if i > 0 {
                    put("\n", Kind::Plain);
                }
                let r = s.range();
                for l in d.text.line_of(r.start)..=d.text.line_of(r.end) {
                    let full = d.text.line_full(l);
                    let text = d.line_at(full.clone());
                    let (a, b) = (r.start.max(full.start) - full.start, r.end.min(full.end) - full.start);
                    let mut at = a;
                    for p in d.parts(l).spans {
                        let (x, y) = ((p.start as usize).clamp(at, b), (p.end as usize).clamp(at, b));
                        put(&text[at..x], Kind::Plain);
                        put(&text[x..y], p.kind);
                        at = y;
                    }
                    put(&text[at..b], Kind::Plain);
                }
            }
            out
        })
        .unwrap_or_default()
    }
    pub fn is_in_selection(&self, view: u32, row: u64, x: f32) -> bool {
        self.with(view, |_, d, v| {
            let r = v.row_at(d, row);
            let at = v.at_x(d, &r, x).0;
            v.sels.iter().any(|s| !s.is_caret() && s.range().contains(&at))
        })
        .unwrap_or(false)
    }
    pub fn link_at(&self, view: u32, row: u64, x: f32) -> Option<String> {
        self.with(view, |_, d, v| {
            let r = v.row_at(d, row);
            if x > v.x_of(d, &r, r.end) {
                return None;
            }
            let at = v.at_x(d, &r, x).0 - r.line_start;
            let text = d.line_text(r.line);
            frame::links(&text).into_iter().find(|l| l.start <= at && at <= l.end).map(|l| text[l].to_string())
        })
        .flatten()
    }
    pub fn count(&self, view: u32, unit: u32, no_breaks: bool, no_spaces: bool, one_space: bool) -> u64 {
        self.with(view, |m, d, _| {
            let s = m.selected(view);
            let s = if s.is_empty() { d.text.text() } else { s };
            extra::count_by(&s, CountBy { unit: unit as u8, no_breaks, no_spaces, one_space }) as u64
        })
        .unwrap_or(0)
    }

    // ----- commands and settings

    pub fn state(&self, window: u32, id: String) -> CommandState {
        let (enabled, on) = run::state(&self.engine.lock().model, window, &id);
        CommandState { enabled, on }
    }
    pub fn menus(&self) -> Vec<MenuItem> {
        let e = self.engine.lock();
        let key = |c: &commands::Item| e.model.settings.keys.get(c.id).cloned().unwrap_or_else(|| c.key.into());
        commands::all().iter().map(|c| MenuItem { depth: c.depth as u32, title: tr::t(c.title), id: c.id.into(), arg: String::new(), key: key(c), list: c.list.into() }).collect()
    }
    /// The items of a menu that is filled when it opens.
    pub fn menu(&self, list: String) -> Vec<MenuItem> {
        let e = self.engine.lock();
        let m = &e.model;
        let item = |depth: usize, title: String, id: &str, arg: String| MenuItem { depth: depth as u32, title, id: id.into(), arg, key: String::new(), list: String::new() };
        let line = || item(0, "-".into(), "", String::new());
        match list.as_str() {
            "recent" => {
                let name = |r: &String| Path::new(r).file_name().map_or(r.clone(), |n| n.to_string_lossy().into_owned());
                let mut out: Vec<MenuItem> = m.settings.recent.iter().map(|r| item(0, name(r), "file.open-path", r.clone())).collect();
                if !out.is_empty() {
                    out.push(line());
                    out.push(item(0, tr::t("Clear Menu"), "recent.clear", String::new()));
                }
                out
            }
            "eols" => Eol::ALL.iter().map(|e| item(0, format!("{}{}", e.name(), match e { Eol::Lf => " — macOS, Linux", Eol::Crlf => " — Windows", _ => "" }), "doc.eol", e.name().into())).collect(),
            "encodings" | "reinterpret" => {
                let id = if list == "encodings" { "doc.encoding" } else { "doc.reinterpret" };
                let mut out = vec![];
                let mut last = "Unicode";
                for x in encoding::all() {
                    // A line between scripts.
                    let head = x.title.split(" (").next().unwrap_or("");
                    if head != last && (last == "Unicode" || head.starts_with("Cyrillic") || head.starts_with("Japanese") || head.starts_with("Central") || head.starts_with("Greek")) {
                        out.push(line());
                    }
                    last = head;
                    out.push(item(0, tr::t(x.title), id, x.id.into()));
                }
                if list == "encodings" {
                    out.push(line());
                    out.push(item(0, tr::t("With a Byte Order Mark"), "doc.bom", String::new()));
                }
                out
            }
            "syntaxes" => {
                let mut all = lang::all();
                let plain = all.iter().position(|l| l.name == "Plain Text").map(|i| all.remove(i));
                let mut out: Vec<MenuItem> = plain.into_iter().map(|l| item(0, tr::t(&l.name), "doc.syntax", l.name)).collect();
                out.push(line());
                out.extend(all.into_iter().map(|l| item(0, l.name.clone(), "doc.syntax", l.name)));
                out
            }
            "themes" => run::themes().iter().map(|t| item(0, title(t), "set.theme", t.to_string())).collect(),
            "snippets" => {
                let lang = m.window(0).and_then(|w| w.view()).and_then(|v| m.doc_of(v)).map_or(String::new(), |d| d.doc.lang.name().into());
                m.settings.snippets.iter().filter(|s| s.scope.is_empty() || s.scope == lang).map(|s| MenuItem { key: s.key.clone(), ..item(0, s.name.clone(), "snippet", s.name.clone()) }).collect()
            }
            "scripts" => {
                let mut out: Vec<MenuItem> = m.scripts.iter().map(|s| MenuItem { key: s.key.clone(), ..item(s.depth, s.name.clone(), if s.dir { "" } else { "script" }, s.path.display().to_string()) }).collect();
                if !out.is_empty() {
                    out.push(line());
                }
                out.push(item(0, tr::t("Open Scripts Folder"), "shell.scripts-folder", String::new()));
                out.push(item(0, tr::t("Read Scripts Again"), "scripts.read", String::new()));
                out
            }
            _ => vec![],
        }
    }
    /// Another number says that the settings have to be read again.
    pub fn settings_stamp(&self) -> u64 {
        self.engine.lock().model.settings_stamp
    }
    /// All settings as JSON.
    pub fn settings(&self) -> String {
        serde_json::to_string(&self.engine.lock().model.settings).unwrap_or_default()
    }
    pub fn words(&self) -> HashMap<String, String> {
        tr::words()
    }
    pub fn languages(&self) -> Vec<Language> {
        lang::all()
            .into_iter()
            .map(|l| {
                let endings = lang::by_name(&l.name).map_or(vec![], |i| lang::get(i).file.ext.clone());
                Language { name: l.name, kind: l.kind, endings, own: l.own }
            })
            .collect()
    }
    pub fn encodings(&self) -> Vec<Pair> {
        encoding::all().iter().map(|e| Pair { name: e.id.into(), text: tr::t(e.title) }).collect()
    }
    /// The colour a text stands for: red, green, blue, how solid.
    pub fn color(&self, text: String) -> Option<Vec<f64>> {
        extra::color(&text).map(|c| c.to_vec())
    }
    pub fn color_text(&self, color: Vec<f64>, form: String) -> String {
        let c = |i: usize| color.get(i).copied().unwrap_or(1.0);
        extra::color_text([c(0), c(1), c(2), c(3)], &form)
    }

    /// A copy of the text set for paper of some width.
    pub fn sheet(&self, view: u32, size: f32, width: f32) -> Option<Arc<Sheet>> {
        let (text, id, mono, tab, name) = {
            let e = self.engine.lock();
            let d = e.model.doc_of(view)?;
            (d.doc.text.clone(), d.doc.lang.id, d.mode.mono, d.mode.style.tab, if d.mode.mono { e.model.settings.mono_font.clone() } else { e.model.settings.font.clone() })
        };
        let mut doc = Doc::new(text, id);
        while doc.lex(usize::MAX / 2).is_some() {}
        let metrics = Arc::new(Metrics::new(Arc::new(Font { shell: self.shell.clone(), name, mono, size }), tab));
        let v = View::new(&doc, Layout { metrics, wrap: Some(width), hang: 2.0 });
        Some(Arc::new(Sheet { inner: Mutex::new((doc, v)), tab }))
    }
}

fn title(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

#[derive(uniffi::Object)]
pub struct Sheet {
    inner: Mutex<(Doc, View)>,
    tab: usize,
}
#[uniffi::export]
impl Sheet {
    pub fn rows(&self) -> u64 {
        self.inner.lock().1.total_rows()
    }
    pub fn frame(&self, first: u64, count: u32) -> Vec<u8> {
        let mut g = self.inner.lock();
        let (d, v) = &mut *g;
        frame::frame(d, v, &Look { first, count: count as usize, tab: self.tab, ..Look::default() })
    }
}
