//! Work that takes long: each piece of it on a thread of its own, and it
//! stops when nobody waits for it any more.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ignore::{WalkBuilder, WalkState};
use visionaire_app::effects::{FileHits, Hit, ReadOut, WorkOp, WorkOut};
use visionaire_text::encoding;
use visionaire_text::extra;
use visionaire_text::find::{Finder, Query};
use visionaire_text::outline;
use visionaire_text::rope::Rope;

use crate::disk;

const MOST_HITS: usize = 10_000;
const LARGE: u64 = 20 << 20;

fn walk(root: &Path, hidden: bool) -> WalkBuilder {
    let mut w = WalkBuilder::new(root);
    w.hidden(!hidden).require_git(false).filter_entry(|e| !matches!(e.file_name().to_str(), Some(".git" | "node_modules" | ".DS_Store" | ".build")));
    w
}

fn files(root: &Path, hidden: bool, stop: &AtomicBool) -> Vec<PathBuf> {
    let out = Mutex::new(vec![]);
    walk(root, hidden).build_parallel().run(|| {
        Box::new(|e| {
            if stop.load(Ordering::Relaxed) {
                return WalkState::Quit;
            }
            if let Ok(e) = e
                && e.file_type().is_some_and(|t| t.is_file())
            {
                let mut o = out.lock().unwrap();
                o.push(e.into_path());
                if o.len() > 300_000 {
                    return WalkState::Quit;
                }
            }
            WalkState::Continue
        })
    });
    let mut out = out.into_inner().unwrap();
    out.sort();
    out
}

fn read(path: &Path) -> Option<(String, &'static encoding::Encoding, bool)> {
    if std::fs::metadata(path).ok()?.len() > LARGE {
        return None;
    }
    let b = std::fs::read(path).ok()?;
    let (e, bom) = encoding::detect(&b, None, false, &[]);
    // A zero among the first letters: not a text.
    if memchr::memchr(0, &b[..b.len().min(8000)]).is_some() && !(e.is_unicode() && e.id != "utf-8") {
        return None;
    }
    let (t, whole) = e.read(&b);
    whole.then_some((t, e, bom))
}

fn hits(text: &str, found: &[std::ops::Range<usize>]) -> Vec<Hit> {
    let b = text.as_bytes();
    let (mut line, mut at) = (0, 0);
    found
        .iter()
        .map(|r| {
            while let Some((_, e)) = visionaire_text::rope::next_break(b, at) {
                if e > r.start {
                    break;
                }
                line += 1;
                at = e;
            }
            let end = visionaire_text::rope::next_break(b, r.start.max(at)).map_or(b.len(), |x| x.0).max(r.start);
            let lead = text[at..end].len() - text[at..end].trim_start().len();
            // A long line is cut to what is around the place.
            let mut from = (at + lead).min(r.start);
            let cut = r.start - from > 24;
            if cut {
                from = r.start - 16;
                while !text.is_char_boundary(from) {
                    from += 1;
                }
            }
            let mut to = end.min(from + 300);
            while !text.is_char_boundary(to) {
                to -= 1;
            }
            let dots = if cut { "…" } else { "" };
            let u = |x: usize| dots.chars().count() + visionaire_text::rope::len16(&text[from..x.clamp(from, to)]);
            Hit { line, start: r.start, end: r.end, text: format!("{dots}{}", &text[from..to]), from: u(r.start), to: u(r.end) }
        })
        .collect()
}

fn folder(root: &Path, q: &Query, hidden: bool, stop: &AtomicBool) -> Result<(Vec<FileHits>, bool), String> {
    let f = Finder::new(q)?;
    let (out, count) = (Mutex::new(vec![]), AtomicUsize::new(0));
    walk(root, hidden).build_parallel().run(|| {
        Box::new(|e| {
            if stop.load(Ordering::Relaxed) || count.load(Ordering::Relaxed) > MOST_HITS {
                return WalkState::Quit;
            }
            if let Ok(e) = e
                && e.file_type().is_some_and(|t| t.is_file())
                && let Some((text, _, _)) = read(e.path())
            {
                let mut found = f.all(&text, &[], stop);
                if !found.is_empty() {
                    found.truncate(MOST_HITS);
                    count.fetch_add(found.len(), Ordering::Relaxed);
                    out.lock().unwrap().push(FileHits { path: e.path().to_path_buf(), hits: hits(&text, &found) });
                }
            }
            WalkState::Continue
        })
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by(|a: &FileHits, b| a.path.cmp(&b.path));
    Ok((out, count.into_inner() > MOST_HITS))
}

fn replace(files: &[PathBuf], q: &Query, with: &str) -> WorkOut {
    let (mut count, mut done, mut failed) = (0, 0, vec![]);
    let Ok(f) = Finder::new(q) else { return WorkOut::Replaced { count, files: 0, failed } };
    let stop = AtomicBool::new(false);
    for p in files {
        let Some((text, e, bom)) = read(p) else { continue };
        let found = f.all(&text, &[], &stop);
        if found.is_empty() {
            continue;
        }
        let mut new = String::with_capacity(text.len());
        let mut at = 0;
        for c in f.changes(q, &text, &found, with) {
            new.push_str(&text[at..c.at.start]);
            new.push_str(&c.text);
            at = c.at.end;
        }
        new.push_str(&text[at..]);
        let (bytes, lost) = e.write(&Rope::new(&new), bom);
        if lost > 0 || disk::write(p, &bytes).is_err() {
            failed.push(p.file_name().unwrap_or_default().to_string_lossy().into_owned());
        } else {
            count += found.len();
            done += 1;
        }
    }
    WorkOut::Replaced { count, files: done, failed }
}

fn script(path: &Path, input: &str, args: &[String]) -> WorkOut {
    let apple = path.extension().is_some_and(|e| e == "scpt" || e == "applescript" || e == "scptd");
    let mut c = if apple { Command::new("/usr/bin/osascript") } else { Command::new(path) };
    if apple {
        c.arg(path);
    }
    c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(d) = path.parent() {
        c.current_dir(d);
    }
    let mut run = || -> std::io::Result<std::process::Output> {
        let mut child = c.spawn()?;
        let mut stdin = child.stdin.take().expect("it was asked for");
        let input = input.to_string();
        // On its own thread: the script may answer before it has read all.
        let w = std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
        let out = child.wait_with_output();
        let _ = w.join();
        out
    };
    match run() {
        Ok(o) => WorkOut::Ran { output: String::from_utf8_lossy(&o.stdout).into(), error: String::from_utf8_lossy(&o.stderr).into(), ok: o.status.success() },
        Err(e) => WorkOut::Ran { output: String::new(), error: disk::said(&e), ok: false },
    }
}

pub fn run(op: &WorkOp) -> WorkOut {
    let ended = |stop: &AtomicBool, out: WorkOut| if stop.load(Ordering::Relaxed) { WorkOut::Stopped } else { out };
    match op {
        WorkOp::Find { text, query, within, stop } => {
            let r = Finder::new(query).map(|f| f.all(&text.text(), within, stop));
            ended(stop, WorkOut::Found(r))
        }
        WorkOp::Read { text, lang, encoding, eol, outline: with_outline, stop, .. } => {
            let outline = (*with_outline && !lang.outline().is_empty()).then(|| outline::read(lang, &text.text(), stop));
            let out = ReadOut {
                outline: outline.or(Some(vec![])),
                counts: extra::count(text, 0..text.len(), stop),
                missing: encoding.0.missing(text, 1000),
                eols: extra::other_eols(text, *eol, 1000),
                ..ReadOut::default()
            };
            ended(stop, WorkOut::Read(Box::new(out)))
        }
        WorkOp::Count { text, stop, .. } => ended(stop, WorkOut::Counted(extra::count(text, 0..text.len(), stop), Default::default())),
        WorkOp::Files { root, hidden, stop } => {
            let f = files(root, *hidden, stop);
            ended(stop, WorkOut::Files(f))
        }
        WorkOp::Folder { root, query, hidden, stop } => {
            let f = folder(root, query, *hidden, stop);
            ended(stop, WorkOut::Folder(f))
        }
        WorkOp::ReplaceIn { files, query, with } => replace(files, query, with),
        WorkOp::Run { path, input, args } => script(path, input, args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_in_files() {
        let t = "one\r\n   two one\nend";
        let f = Finder::new(&Query { text: "one".into(), ..Query::default() }).unwrap();
        let h = hits(t, &f.all(t, &[], &AtomicBool::new(false)));
        assert_eq!((h[0].line, h[0].text.as_str(), h[0].from, h[0].to), (0, "one", 0, 3));
        assert_eq!((h[1].line, h[1].text.as_str(), h[1].from, h[1].to), (1, "two one", 4, 7));
    }

    #[test]
    fn a_script_is_run() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("up.sh");
        std::fs::write(&p, "#!/bin/sh\ntr a-z A-Z\necho bad >&2").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        let WorkOut::Ran { output, error, ok } = script(&p, "abc", &[]) else { panic!() };
        assert_eq!((output.as_str(), error.as_str(), ok), ("ABC", "bad\n", true));
    }
}
