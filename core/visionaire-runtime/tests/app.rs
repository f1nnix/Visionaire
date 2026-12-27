//! The whole app on a real disk, without a window.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use visionaire_app::app::{Event, Phase, Point};
use visionaire_app::commands;
use visionaire_app::effects::{Answer, ShellOp};
use visionaire_app::state;
use visionaire_runtime::{Do, Engine};
use visionaire_text::edit::Erase;
use visionaire_text::view::Motion;

struct World {
    e: Engine,
    rx: mpsc::Receiver<()>,
    did: Vec<Do>,
    dir: tempfile::TempDir,
}

impl World {
    fn on(dir: tempfile::TempDir, files: &[&str]) -> World {
        let (tx, rx) = mpsc::channel();
        let e = Engine::new(&dir.path().join("support"), None, Arc::new(move || {
            let _ = tx.send(());
        }));
        let mut w = World { e, rx, did: vec![], dir };
        let files = files.iter().map(|f| w.dir.path().join(f)).collect();
        w.did = w.e.start(files, vec![], vec!["en".into()]);
        w
    }
    fn new() -> World {
        World::on(tempfile::tempdir().unwrap(), &[])
    }
    fn path(&self, n: &str) -> PathBuf {
        self.dir.path().join(n)
    }
    fn send(&mut self, e: Event) {
        let d = self.e.send(e);
        self.did.extend(d);
    }
    fn run(&mut self, id: &str, arg: &str) {
        self.send(Event::Command { window: 0, id: id.into(), arg: arg.into() });
    }
    /// Waits for threads until something is so.
    fn until(&mut self, what: &str, f: impl Fn(&World) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !f(self) {
            assert!(Instant::now() < end, "never came: {what}");
            let _ = self.rx.recv_timeout(Duration::from_millis(20));
            let d = self.e.pump();
            self.did.extend(d);
        }
    }
    fn view(&self) -> u32 {
        self.e.model.window(0).unwrap().view().unwrap()
    }
    fn text(&self) -> String {
        self.e.model.doc_of(self.view()).unwrap().doc.text.text()
    }
    fn type_in(&mut self, s: &str) {
        for c in s.chars() {
            let view = self.view();
            if c == '\n' { self.send(Event::Newline { view }) } else { self.send(Event::Insert { view, text: c.into() }) }
        }
    }
    fn state(&self) -> state::WindowState {
        state::window(&self.e.model, self.e.model.window(0).unwrap().id).unwrap()
    }
    fn open(&mut self, n: &str) {
        let p = self.path(n);
        self.send(Event::Open { window: 0, files: vec![p], folders: vec![], at: None });
        self.until("the file is read", |w| w.e.model.docs.values().all(|d| !d.loading));
    }
    /// Answers the question that was asked last.
    fn answer(&mut self, a: Answer) -> ShellOp {
        let i = self.did.iter().rposition(|d| matches!(d, Do::Shell(Some(_), _))).expect("a question");
        let Do::Shell(Some(id), op) = self.did.remove(i) else { unreachable!() };
        let d = self.e.answer(id, a);
        self.did.extend(d);
        op
    }
    fn select(&mut self, a: usize, b: usize) {
        let view = self.view();
        self.send(Event::Select { view, range: a..b });
    }
    fn end(mut self) -> tempfile::TempDir {
        self.run("app.quit", "");
        assert_eq!(self.did.last(), Some(&Do::Shell(None, ShellOp::Quit)));
        self.dir
    }
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap()
}

#[test]
fn a_new_text_is_written_and_saved() {
    let mut w = World::new();
    assert!(matches!(w.did[0], Do::Shell(None, ShellOp::NewWindow { .. })));
    assert_eq!(w.state().title, "Untitled");
    w.run("file.new", "");
    assert_eq!(w.state().title, "Untitled 2");
    w.type_in("fn a() {\nb");
    assert_eq!(w.text(), "fn a() {\n    b\n}");
    assert!(w.state().changed);
    w.run("file.save", "");
    let to = w.path("a.rs");
    let op = w.answer(Answer::Paths(vec![to.display().to_string()]));
    assert!(matches!(op, ShellOp::SavePanel { name, .. } if name == "Untitled 2"));
    w.until("saved", |w| !w.state().changed);
    assert_eq!(read(&to), "fn a() {\n    b\n}");
    let s = w.state();
    assert_eq!((s.title.as_str(), s.status.last().unwrap().text.as_str()), ("a.rs", "Rust"));
    w.type_in("c");
    assert!(w.state().changed);
    w.run("edit.undo", "");
    assert!(!w.state().changed, "undone to what is on the disk");
}

#[test]
fn closing_asks_only_when_something_would_be_lost() {
    let mut w = World::new();
    fs::write(w.path("a.txt"), "a").unwrap();
    w.open("a.txt");
    assert_eq!(w.state().tabs.len(), 1, "the empty tab gave its place");
    w.run("file.new", "");
    w.type_in("x");
    w.run("file.close", "");
    w.answer(Answer::Button(2));
    assert_eq!(w.state().tabs.len(), 2);
    w.run("file.close", "");
    w.answer(Answer::Button(1));
    assert_eq!(w.state().tabs.len(), 1);
    w.type_in("b");
    w.run("file.close", "");
    w.answer(Answer::Button(0));
    w.until("saved and closed", |w| w.e.model.windows.is_empty());
    assert_eq!(read(&w.path("a.txt")), "ba");
    assert!(w.did.iter().any(|d| matches!(d, Do::Shell(None, ShellOp::CloseWindow { .. }))));
    w.run("file.reopen", "");
    w.until("open again", |w| w.e.model.docs.values().any(|d| !d.loading));
    assert_eq!(w.text(), "ba");
}

#[test]
fn changes_from_outside() {
    let mut w = World::new();
    fs::write(w.path("a.txt"), "one\ntwo\n").unwrap();
    w.open("a.txt");
    w.select(5, 5);
    std::thread::sleep(Duration::from_millis(50));
    fs::write(w.path("a.txt"), "zero\none\ntwo\n").unwrap();
    w.until("the new text", |w| w.text().starts_with("zero"));
    assert_eq!(w.e.model.views[&w.view()].view.main_sel().head, 10, "the caret stays at its word");
    assert!(!w.state().changed);
    w.type_in("!");
    fs::write(w.path("a.txt"), "other").unwrap();
    w.until("a question", |w| w.did.iter().any(|d| matches!(d, Do::Shell(Some(_), ShellOp::Ask { .. }))));
    w.answer(Answer::Button(1));
    w.until("theirs", |w| w.text() == "other");
    w.run("edit.undo", "");
    assert!(w.text().contains('!'), "mine can still be had back");
    fs::remove_file(w.path("a.txt")).unwrap();
    w.until("gone", |w| w.state().tabs[0].gone);
    w.run("file.save", "");
    w.until("there again", |w| w.path("a.txt").exists());
}

#[test]
fn everything_comes_back_after_quitting() {
    let mut w = World::new();
    fs::write(w.path("a.rs"), "fn a() {\n    x\n}\nfn b() {\n    y\n}\n").unwrap();
    w.open("a.rs");
    w.run("fold.at", "0");
    w.select(20, 24);
    w.run("file.new", "");
    w.type_in("never saved");
    w.run("tab.prev", "");
    w.run("view.split", "");
    w.type_in("z");
    let dir = w.end();
    assert_eq!(read(&dir.path().join("a.rs")).len(), 34);
    let mut w = World::on(dir, &[]);
    w.until("read", |w| w.e.model.docs.values().all(|d| !d.loading));
    let s = w.state();
    assert_eq!(s.tabs.iter().map(|t| (t.title.as_str(), t.changed)).collect::<Vec<_>>(), [("a.rs", true), ("Untitled", true)]);
    assert_eq!(w.text(), "fn a() {\n    x\n}\nfn z{\n    y\n}\n");
    let panes = &w.e.model.windows[0].tabs[0].panes;
    assert_eq!(panes.len(), 2, "the split");
    assert!(panes.iter().all(|v| w.e.model.views[v].view.folds.len() == 1), "folds of both");
    assert_eq!(w.e.model.views[&w.view()].view.main_sel().head, 21, "the place in the text as it was left");
    w.run("edit.undo", "");
    assert_eq!(w.text().len(), 34);
    w.run("tab.next", "");
    assert_eq!(w.text(), "never saved");
    // Nothing that was saved or thrown away stays in the support folder.
    w.run("file.close", "");
    w.answer(Answer::Button(1));
    let dir = w.end();
    assert_eq!(fs::read_dir(dir.path().join("support/Unsaved")).unwrap().count(), 0);
}

#[test]
fn finding_and_replacing() {
    let mut w = World::new();
    w.type_in("one two one");
    let q = |t: &str, re: bool| format!("{{\"text\":\"{t}\",\"regex\":{re}}}");
    w.select(0, 0);
    w.run("find.open", "");
    w.run("find.query", &q("on", false));
    let s = w.state();
    assert_eq!((s.find.bar, s.find.count, s.find.now), (1, 2, 1));
    w.run("find.next", "");
    assert_eq!(w.state().find.now, 2);
    w.run("find.next", "");
    assert_eq!(w.state().find.now, 1, "around the end");
    w.run("find.prev", "");
    assert_eq!(w.state().find.now, 2);
    w.run("find.query", &q("(o)n", true));
    w.run("find.with", "$1$1");
    w.run("find.next", "");
    w.run("find.replace-next", "");
    assert_eq!(w.text(), "one two ooe");
    w.run("find.replace-all", "");
    assert_eq!(w.text(), "ooe two ooe");
    w.run("edit.undo", "");
    w.run("edit.undo", "");
    assert_eq!(w.text(), "one two one");
    w.run("find.query", &q("(o", true));
    assert!(!w.state().find.error.is_empty());
    w.run("find.query", &q("e", false));
    w.run("find.select-all", "");
    w.type_in("E");
    assert_eq!(w.text(), "onE two onE");
    w.run("find.close", "");
    assert_eq!(w.state().find.bar, 0);
}

#[test]
fn a_folder() {
    let mut w = World::new();
    let root = w.path("p");
    fs::create_dir_all(root.join("src/in")).unwrap();
    fs::write(root.join("b.txt"), "needle 1\nneedle 2").unwrap();
    fs::write(root.join("src/a.rs"), "// needle").unwrap();
    fs::write(root.join("src/in/bin"), b"needle\0").unwrap();
    w.send(Event::Open { window: 0, files: vec![], folders: vec![root.clone()], at: None });
    let names = |w: &World| state::tree(&w.e.model, w.state().id).into_iter().map(|r| format!("{}{}", "-".repeat(r.depth as usize), r.name)).collect::<Vec<_>>();
    w.until("listed", |w| names(w).len() == 2);
    w.run("tree.toggle", &root.join("src").display().to_string());
    w.until("opened", |w| names(w) == ["src", "-in", "-a.rs", "b.txt"]);
    fs::write(root.join("src/c.rs"), "").unwrap();
    w.until("a new file is seen", |w| names(w).contains(&"-c.rs".to_string()));

    w.run("find.folder-query", "{\"text\":\"needle\"}");
    w.until("found", |w| state::hits(&w.e.model, w.state().id).len() == 5);
    w.run("find.folder-open", "0 1");
    w.until("open", |w| w.state().title == "b.txt" && !w.e.model.doc_of(w.view()).unwrap().loading);
    assert_eq!(w.e.model.selected(w.view()), "needle");
    w.run("find.folder-with", "pin");
    w.run("find.folder-replace", "");
    w.answer(Answer::Button(0));
    w.until("replaced", |_| read(&root.join("src/a.rs")) == "// pin");
    assert_eq!(w.text(), "pin 1\npin 2");
    assert!(w.state().changed, "what is open is only changed where it is open");

    w.run("palette.files", "");
    w.run("palette.query", "a.r");
    w.until("the files are known", |w| w.e.model.windows[0].palette.as_ref().unwrap().rows.first().is_some_and(|r| r.title == "a.rs"));
    w.run("palette.pick", "");
    w.until("opened by name", |w| w.state().title == "a.rs");
    w.run("tree.rename", &format!("{}\nz.py", root.join("src/a.rs").display()));
    w.until("renamed", |w| w.state().title == "z.py");
}

#[test]
fn encodings_and_line_ends() {
    let mut w = World::new();
    fs::write(w.path("r.txt"), b"\xCF\xF0\xE8\xE2\xE5\xF2, \xEC\xE8\xF0\r\n\xDD\xF2\xEE \xF2\xE5\xF1\xF2\r\n").unwrap();
    w.open("r.txt");
    assert!(w.text().starts_with("Привет, мир\r\n"), "{}", w.text());
    let item = |w: &World, id: &str| w.state().status.iter().find(|s| s.id == id).unwrap().text.clone();
    assert_eq!((item(&w, "encoding"), item(&w, "eol")), ("Windows-1251".into(), "CRLF".into()));
    w.type_in("→");
    w.run("file.save", "");
    let op = w.answer(Answer::Button(0));
    assert!(matches!(op, ShellOp::Ask { text, .. } if text.contains('→')));
    w.until("saved", |w| !w.state().changed);
    assert!(read(&w.path("r.txt")).starts_with("→Привет"));
    w.run("doc.eol", "LF");
    assert!(!w.text().contains('\r'));
    w.run("edit.undo", "");
    assert!(w.text().contains('\r'));
}

#[test]
fn composing_with_an_input_method() {
    let mut w = World::new();
    w.type_in("a");
    let view = w.view();
    let compose = |w: &mut World, t: &str| w.send(Event::Compose { view, text: t.into(), at: t.len()..t.len(), instead: None });
    compose(&mut w, "に");
    compose(&mut w, "にほ");
    assert_eq!(w.text(), "aにほ");
    w.type_in("日");
    assert_eq!(w.text(), "a日");
    w.run("edit.undo", "");
    assert_eq!(w.text(), "a");
    compose(&mut w, "x");
    compose(&mut w, "");
    w.send(Event::Composed { view });
    assert_eq!(w.text(), "a");
}

#[test]
fn the_mouse() {
    let mut w = World::new();
    w.type_in("one two\nthree (four) five");
    let view = w.view();
    // Letters are 8 wide without fonts.
    let at = |w: &mut World, row, col: f32, phase, clicks, cmd, alt| w.send(Event::Point { view, at: Point { row, x: col * 8.0, phase, clicks, shift: false, cmd, alt } });
    at(&mut w, 0, 5.0, Phase::Down, 2, false, false);
    assert_eq!(w.e.model.selected(view), "two");
    at(&mut w, 1, 2.0, Phase::Drag, 2, false, false);
    assert_eq!(w.e.model.selected(view), "two\nthree");
    at(&mut w, 1, 2.0, Phase::Up, 2, false, false);
    at(&mut w, 1, 6.0, Phase::Down, 2, false, false);
    assert_eq!(w.e.model.selected(view), "(four)");
    at(&mut w, 0, 1.0, Phase::Down, 3, false, false);
    assert_eq!(w.e.model.selected(view), "one two\n");
    at(&mut w, 0, 1.0, Phase::Down, 1, false, true);
    at(&mut w, 1, 3.0, Phase::Drag, 1, false, true);
    assert_eq!(w.e.model.selected(view), "ne\nhr");
    at(&mut w, 0, 0.0, Phase::Down, 1, false, false);
    at(&mut w, 1, 0.0, Phase::Down, 1, true, false);
    w.type_in("> ");
    assert_eq!(w.text(), "> one two\n> three (four) five");
    w.select(2, 6);
    w.send(Event::Drop { view, row: 1, x: 16.0, text: "one ".into(), moves: true });
    assert_eq!(w.text(), "> two\n> one three (four) five");
}

#[test]
fn settings_and_scripts() {
    let mut w = World::new();
    w.run("set", "tab=2");
    w.run("set.guides", "");
    w.run("doc.syntax", "Rust");
    w.type_in("{\nx");
    assert_eq!(w.text(), "{\n  x\n}");
    let scripts = w.path("support/Scripts");
    fs::create_dir_all(&scripts).unwrap();
    let up = scripts.join("Up.@$u.sh");
    fs::write(&up, "#!/bin/sh\n# %%%{CotEditorXInput=AllText}%%%\n# %%%{CotEditorXOutput=ReplaceAllText}%%%\ntr a-z A-Z\n").unwrap();
    fs::set_permissions(&up, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    w.run("scripts.read", "");
    w.until("the script is known", |w| w.e.model.scripts.first().is_some_and(|s| s.name == "Up" && s.key == "shift+cmd+u"));
    w.run("script", &up.display().to_string());
    w.until("run", |w| w.text() == "{\n  X\n}");
    let dir = w.end();
    assert_eq!(read(&dir.path().join("support/settings.json")), "{\n  \"guides\": false,\n  \"tab\": 2\n}");
}

/// Every command, in any order, on texts of every kind: nothing breaks, and
/// undoing all of it gives the text it began with.
#[test]
fn any_command_at_any_time() {
    let texts = ["", "x", "a\r\nb\r\n", "fn a() {\n\tif b {\n\t\tc(\"é👩‍👧\")\n\t}\n}\n// x\n", "日本語 text\n\n\n  - one\n  - two\n"];
    let ids: Vec<&str> = commands::all().iter().map(|c| c.id).filter(|i| !i.is_empty() && !i.starts_with("file.") && !i.starts_with("tab.") && !i.starts_with("shell.")).collect();
    let mut x = 88172645463325252u64;
    let mut rand = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    for round in 0..150 {
        let mut w = World::new();
        let start = texts[round % texts.len()];
        w.run("doc.syntax", ["Rust", "Markdown", "Python", "HTML", "Plain Text"][rand(5)]);
        let view = w.view();
        w.send(Event::Paste { view, text: start.into(), exactly: true });
        w.run("find.query", "{\"text\":\"[a-e]\",\"regex\":true}");
        w.run("find.with", "<$0>");
        let mut log = vec![];
        for _ in 0..60 {
            let view = w.view();
            let len = w.text().len();
            match rand(6) {
                0 => {
                    let m = [Motion::Left, Motion::Right, Motion::Up, Motion::Down, Motion::WordLeft, Motion::WordRight, Motion::DocEnd, Motion::RowStart, Motion::BlockDown, Motion::PageUp][rand(10)];
                    w.send(Event::Move { view, motion: m, extend: rand(2) == 0 });
                }
                1 => w.select(rand(len + 1), rand(len + 1)),
                2 => w.send(Event::Insert { view, text: ["(", "\"", "}", "é", "\n", "x y"][rand(6)].into() }),
                3 => w.send(Event::Erase { view, what: [Erase::Back, Erase::Forward, Erase::WordBack, Erase::ToLineEnd][rand(4)] }),
                _ => {
                    let id = ids[rand(ids.len())];
                    log.push(id);
                    w.run(id, "");
                }
            }
            let v = &w.e.model.views[&w.view()].view;
            let d = w.e.model.doc_of(w.view()).unwrap();
            for s in &v.sels {
                assert!(s.head <= d.doc.text.len() && s.anchor <= d.doc.text.len(), "{log:?}");
                assert_eq!(d.doc.text.clamp(s.head), s.head, "{log:?}");
                assert!(!v.is_hidden(d.doc.text.line_of(s.head)), "a caret in a fold after {log:?}");
            }
            let _ = w.state();
            if len > 200_000 {
                break;
            }
        }
        if w.state().locked {
            w.run("doc.lock", "");
        }
        for _ in 0..500 {
            w.run("edit.undo", "");
        }
        assert_eq!(w.text(), "", "after {log:?}");
    }
}

#[test]
fn every_command_of_the_menu_is_known() {
    let mut w = World::new();
    w.type_in("a (b) c\nd");
    for c in commands::all().iter().filter(|c| !c.id.is_empty() && !c.id.starts_with("file.close")) {
        w.run(c.id, "");
    }
    assert_eq!(w.e.model.unknown, Vec::<String>::new());
}

#[test]
fn words_to_complete_follow_typing() {
    let mut w = World::new();
    w.type_in("alphabet alpine beta\nal");
    w.run("edit.complete", "");
    let rows = |w: &World| w.e.model.windows[0].palette.as_ref().map(|p| p.rows.iter().map(|r| r.title.clone()).collect::<Vec<_>>());
    assert_eq!(rows(&w).unwrap(), ["alpine", "alphabet"]);
    w.type_in("ph");
    assert_eq!(rows(&w).unwrap(), ["alphabet"]);
    w.run("palette.pick", "");
    assert!(w.text().ends_with("\nalphabet"), "{}", w.text());
    w.type_in(" be");
    w.run("edit.complete", "");
    w.type_in(" ");
    assert_eq!(rows(&w), None);
}
