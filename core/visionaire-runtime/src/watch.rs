//! Tells when files that are open, or folders that are shown, change.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

/// Real folders, and the names they were asked for by.
type Names = Arc<Mutex<BTreeMap<PathBuf, PathBuf>>>;

pub struct Watch {
    watcher: Option<RecommendedWatcher>,
    names: Names,
    files: Arc<Mutex<BTreeSet<PathBuf>>>,
}

impl Watch {
    pub fn new(tell: impl Fn(Vec<PathBuf>) + Send + 'static) -> Watch {
        let names: Names = Arc::default();
        let files: Arc<Mutex<BTreeSet<PathBuf>>> = Arc::default();
        let (tx, rx) = mpsc::channel::<PathBuf>();
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            for p in e.map(|e| e.paths).unwrap_or_default() {
                let _ = tx.send(p);
            }
        })
        .ok();
        let known = names.clone();
        std::thread::Builder::new()
            .name("watch".into())
            .spawn(move || {
                while let Ok(p) = rx.recv() {
                    // Changes come in bursts: one answer for each.
                    let mut all = BTreeSet::from([p]);
                    std::thread::sleep(Duration::from_millis(80));
                    all.extend(rx.try_iter());
                    let names = known.lock().unwrap().clone();
                    let mine = |p: &PathBuf| {
                        if p.to_string_lossy().ends_with(".saving") {
                            return None;
                        }
                        if let Some(d) = names.get(p) {
                            return Some(d.clone());
                        }
                        Some(names.get(p.parent()?)?.join(p.file_name()?))
                    };
                    let out: Vec<PathBuf> = all.iter().filter_map(mine).collect::<BTreeSet<_>>().into_iter().collect();
                    if !out.is_empty() {
                        tell(out);
                    }
                }
            })
            .expect("a thread can be made");
        Watch { watcher, names, files }
    }

    pub fn set(&mut self, files: &[PathBuf], dirs: &[PathBuf]) {
        let Some(w) = &mut self.watcher else { return };
        let real = |d: &Path| std::fs::canonicalize(d).ok();
        let all = files.iter().filter_map(|f| f.parent()).chain(dirs.iter().map(|d| d.as_path()));
        let new: BTreeMap<PathBuf, PathBuf> = all.filter_map(|d| Some((real(d)?, d.to_path_buf()))).collect();
        *self.files.lock().unwrap() = files.iter().cloned().collect();
        let old = std::mem::replace(&mut *self.names.lock().unwrap(), new.clone());
        for d in old.keys().filter(|d| !new.contains_key(*d)) {
            let _ = w.unwatch(d);
        }
        for d in new.keys().filter(|d| !old.contains_key(*d)) {
            let _ = w.watch(d, RecursiveMode::NonRecursive);
        }
    }
}
