//! Runs the app: gives it events, does what it asks for, and hands the shell
//! what only a shell can do.

mod disk;
mod watch;
mod work;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crux_core::{App, Request};
use visionaire_app::app::{Cmd, Event, Start, Visionaire};
use visionaire_app::effects::*;
use visionaire_app::model::{Fonts, Model};

/// For the shell.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Render,
    /// With a number when an answer is waited for.
    Shell(Option<u64>, ShellOp),
}

enum Done {
    Disk(Request<DiskOp>, DiskOut),
    Work(Request<WorkOp>, WorkOut),
    Later(Request<LaterOp>),
    Changed(Vec<PathBuf>),
    Flushed,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Engine {
    pub model: Model,
    app: Visionaire,
    live: Vec<Cmd>,
    asked: HashMap<u64, Request<ShellOp>>,
    last: u64,
    support: PathBuf,
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
    /// Writes that must come one after another.
    line: mpsc::Sender<Option<Request<DiskOp>>>,
    watch: Option<watch::Watch>,
    wake: Wake,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

impl Engine {
    /// `wake` is called from any thread when there is something to `pump`.
    pub fn new(support: &Path, fonts: Option<Arc<dyn Fonts>>, wake: Wake) -> Engine {
        let (tx, rx) = mpsc::channel();
        let (line, jobs) = mpsc::channel::<Option<Request<DiskOp>>>();
        let (out, ring, dir) = (tx.clone(), wake.clone(), support.to_path_buf());
        std::thread::Builder::new()
            .name("keep".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let done = match job {
                        Some(r) => {
                            let o = disk::run(&r.operation, &dir);
                            Done::Disk(r, o)
                        }
                        None => Done::Flushed,
                    };
                    if out.send(done).is_err() {
                        break;
                    }
                    ring();
                }
            })
            .expect("a thread can be made");
        visionaire_text::lang::set_own(disk::languages(support));
        Engine {
            model: Model { fonts, ..Model::default() },
            app: Visionaire,
            live: vec![],
            asked: HashMap::new(),
            last: 0,
            support: support.into(),
            tx,
            rx,
            line,
            watch: None,
            wake,
        }
    }

    pub fn start(&mut self, files: Vec<PathBuf>, folders: Vec<PathBuf>, languages: Vec<String>) -> Vec<Do> {
        let read = |n: &str| std::fs::read_to_string(self.support.join(n)).unwrap_or_default();
        let s = Start { settings: read("settings.json"), session: read("session.json"), texts: disk::unsaved(&self.support), files, folders, languages };
        self.send(Event::Start(Box::new(s)))
    }

    pub fn support(&self) -> &Path {
        &self.support
    }

    pub fn send(&mut self, e: Event) -> Vec<Do> {
        let mut out = vec![];
        self.feed(e, &mut out);
        out
    }

    fn feed(&mut self, e: Event, out: &mut Vec<Do>) {
        self.model.time = now();
        let cmd = self.app.update(e, &mut self.model);
        self.live.push(cmd);
        self.settle(out);
    }

    /// Goes on until nothing more happens by itself.
    fn settle(&mut self, out: &mut Vec<Do>) {
        loop {
            let (mut effects, mut events) = (vec![], vec![]);
            for c in &mut self.live {
                effects.extend(c.effects());
                events.extend(c.events());
            }
            self.live.retain_mut(|c| !c.is_done());
            if effects.is_empty() && events.is_empty() {
                return;
            }
            for f in effects {
                self.perform(f, out);
            }
            for e in events {
                let cmd = self.app.update(e, &mut self.model);
                self.live.push(cmd);
            }
        }
    }

    fn perform(&mut self, f: Effect, out: &mut Vec<Do>) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        match f {
            Effect::Render(_) => {
                if !out.contains(&Do::Render) {
                    out.push(Do::Render);
                }
            }
            Effect::Shell(r) => {
                let op = r.operation.clone();
                let waits = matches!(op, ShellOp::Ask { .. } | ShellOp::OpenPanel { .. } | ShellOp::SavePanel { .. });
                if op == ShellOp::Quit {
                    self.flush();
                }
                let id = waits.then(|| {
                    self.last += 1;
                    self.asked.insert(self.last, r);
                    self.last
                });
                // Scrolling twice to the same place is once.
                let d = Do::Shell(id, op);
                if id.is_some() || out.last() != Some(&d) {
                    out.push(d);
                }
            }
            Effect::Disk(mut r) => match &r.operation {
                DiskOp::Watch { files, dirs } => {
                    if self.watch.is_none() {
                        self.watch = Some(watch::Watch::new(move |p| {
                            let _ = tx.send(Done::Changed(p));
                            wake();
                        }));
                    }
                    self.watch.as_mut().unwrap().set(files, dirs);
                    let _ = r.resolve(DiskOut::Done);
                }
                DiskOp::Keep { .. } | DiskOp::KeepSession { .. } => {
                    let _ = self.line.send(Some(r));
                }
                _ => {
                    let dir = self.support.clone();
                    std::thread::spawn(move || {
                        let o = disk::run(&r.operation, &dir);
                        let _ = tx.send(Done::Disk(r, o));
                        wake();
                    });
                }
            },
            Effect::Work(r) => {
                // Deep patterns need a deep stack.
                let run = move || {
                    let o = work::run(&r.operation);
                    let _ = tx.send(Done::Work(r, o));
                    wake();
                };
                let _ = std::thread::Builder::new().name("work".into()).stack_size(16 << 20).spawn(run);
            }
            Effect::Later(r) => {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(r.operation.0));
                    let _ = tx.send(Done::Later(r));
                    wake();
                });
            }
        }
    }

    /// Waits until everything that is kept is on the disk.
    pub fn flush(&mut self) {
        let _ = self.line.send(None);
        let mut others = vec![];
        while let Ok(d) = self.rx.recv_timeout(Duration::from_secs(20)) {
            if matches!(d, Done::Flushed) {
                break;
            }
            others.push(d);
        }
        for d in others {
            let _ = self.tx.send(d);
        }
    }

    /// Takes in what threads have finished.
    pub fn pump(&mut self) -> Vec<Do> {
        let mut out = vec![];
        while let Ok(d) = self.rx.try_recv() {
            self.model.time = now();
            match d {
                Done::Disk(mut r, o) => {
                    let _ = r.resolve(o);
                }
                Done::Work(mut r, o) => {
                    let _ = r.resolve(o);
                }
                Done::Later(mut r) => {
                    let _ = r.resolve(());
                }
                Done::Changed(p) => {
                    self.feed(Event::DiskChanged(p), &mut out);
                    continue;
                }
                Done::Flushed => continue,
            }
            self.settle(&mut out);
        }
        out
    }

    pub fn answer(&mut self, id: u64, a: Answer) -> Vec<Do> {
        let mut out = vec![];
        if let Some(mut r) = self.asked.remove(&id) {
            let _ = r.resolve(a);
            self.settle(&mut out);
        }
        out
    }
}
