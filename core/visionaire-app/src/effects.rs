//! What the app asks of the world.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crux_core::capability::Operation;
use crux_core::macros::effect;
use crux_core::render::RenderOperation;
use visionaire_text::doc::Eol;
use visionaire_text::edit::Style;
use visionaire_text::encoding::Encoding;
use visionaire_text::extra::Counts;
use visionaire_text::find::Query;
use visionaire_text::lang::Lang;
use visionaire_text::outline::Item;
use visionaire_text::rope::Rope;

#[effect]
pub enum Effect {
    Render(RenderOperation),
    Shell(ShellOp),
    Disk(DiskOp),
    Work(WorkOp),
    Later(LaterOp),
}

/// For the shell: windows, panels, the clipboard.
#[derive(Clone, Debug, PartialEq)]
pub enum ShellOp {
    /// Buttons from the one Return presses; the last one cancels.
    Ask { window: u32, title: String, text: String, buttons: Vec<String>, danger: Option<u32> },
    OpenPanel { window: u32, folders: bool, dir: String, title: String, kinds: Vec<String> },
    SavePanel { window: u32, name: String, dir: String },
    Copy { text: String },
    Toast { window: u32, text: String },
    Beep,
    Reveal { path: String },
    OpenUrl { url: String },
    Trash { path: String },
    /// Makes a window for one of the model's, brings it up, or closes it.
    NewWindow { window: u32, frame: String },
    FocusWindow { window: u32 },
    CloseWindow { window: u32 },
    /// Scrolls a view to its caret: 0 as little as it takes, 1 to the middle.
    Show { view: u32, how: u32 },
    /// Something only the shell does, by the name of its command.
    Perform { window: u32, what: String, arg: String },
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    None,
    Button(u32),
    Paths(Vec<String>),
}
impl Operation for ShellOp {
    type Output = Answer;
}

#[derive(Clone, Copy)]
pub struct Enc(pub &'static Encoding);
impl std::fmt::Debug for Enc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.id)
    }
}

#[derive(Clone, Debug)]
pub enum DiskOp {
    /// Reads a file and makes it a text.
    Open { path: PathBuf, encoding: Option<Enc>, order: Vec<Enc>, declared: bool },
    Save { path: PathBuf, text: Rope, encoding: Enc, bom: bool, mark: bool },
    List { dir: PathBuf },
    /// When a file was changed last.
    Check { path: PathBuf },
    /// Watches these and no others.
    Watch { files: Vec<PathBuf>, dirs: Vec<PathBuf> },
    /// Writes one of the app's own files.
    Keep { name: String, text: Rope },
    /// The session, and the texts it needs that are in no file.
    KeepSession { session: String, texts: Vec<(String, Rope)>, all: Vec<String> },
    ReadText { path: PathBuf },
    WriteText { path: PathBuf, text: String },
    NewFile { path: PathBuf },
    NewFolder { path: PathBuf },
    Rename { from: PathBuf, to: PathBuf },
    Copy { from: PathBuf, to: PathBuf },
    Scripts,
}

#[derive(Clone, Debug)]
pub struct Loaded {
    pub text: Rope,
    pub encoding: Enc,
    pub bom: bool,
    /// Whether every byte could be read.
    pub whole: bool,
    pub eol: Option<Eol>,
    pub modified: f64,
    pub created: f64,
    pub size: u64,
    pub readonly: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    pub name: String,
    pub path: PathBuf,
    /// Folders it is in, for the menu.
    pub depth: usize,
    pub dir: bool,
    pub key: String,
}

#[derive(Clone, Debug)]
pub enum DiskOut {
    Done,
    Loaded(Box<Loaded>),
    Saved { modified: f64, size: u64, lost: usize },
    Entries(Vec<Entry>),
    Modified(Option<f64>),
    Text(String),
    Scripts(Vec<Script>),
    Failed(String),
}
impl Operation for DiskOp {
    type Output = DiskOut;
}

/// Work that takes long, beside the main thread.
#[derive(Clone)]
pub enum WorkOp {
    Find { text: Rope, query: Query, within: Vec<std::ops::Range<usize>>, stop: Arc<AtomicBool> },
    /// The outline and the counts.
    Read { text: Rope, lang: Arc<Lang>, selected: Vec<std::ops::Range<usize>>, encoding: Enc, eol: Eol, outline: bool, stop: Arc<AtomicBool> },
    Count { text: Rope, selected: Vec<std::ops::Range<usize>>, stop: Arc<AtomicBool> },
    Files { root: PathBuf, hidden: bool, stop: Arc<AtomicBool> },
    Folder { root: PathBuf, query: Query, hidden: bool, stop: Arc<AtomicBool> },
    ReplaceIn { files: Vec<PathBuf>, query: Query, with: String },
    Run { path: PathBuf, input: String, args: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub line: usize,
    /// In the whole text, as it was read.
    pub start: usize,
    pub end: usize,
    /// The line, cut around the place, and where in it the place is.
    pub text: String,
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileHits {
    pub path: PathBuf,
    pub hits: Vec<Hit>,
}

#[derive(Clone, Debug, Default)]
pub struct ReadOut {
    pub outline: Option<Vec<Item>>,
    pub counts: Counts,
    pub selected: Counts,
    /// Letters the encoding doesn't have, and line ends unlike the others.
    pub missing: Vec<(usize, char)>,
    pub eols: Vec<(usize, Eol)>,
}

#[derive(Clone, Debug)]
pub enum WorkOut {
    Found(Result<Vec<std::ops::Range<usize>>, String>),
    Read(Box<ReadOut>),
    Counted(Counts, Counts),
    Files(Vec<PathBuf>),
    Folder(Result<(Vec<FileHits>, bool), String>),
    Replaced { count: usize, files: usize, failed: Vec<String> },
    Ran { output: String, error: String, ok: bool },
    Stopped,
}
impl Operation for WorkOp {
    type Output = WorkOut;
}

/// Answers after some milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaterOp(pub u64);
impl Operation for LaterOp {
    type Output = ();
}

/// How a new document starts: only for reading files.
pub fn style_of(found: Option<Style>, own: Style) -> Style {
    match found {
        Some(s) => Style { tab: if s.tab == 0 { own.tab } else { s.tab }, spaces: s.spaces },
        None => own,
    }
}
