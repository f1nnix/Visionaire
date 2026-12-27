//! Files: read whole, written so that a crash leaves the old or the new one.

use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use visionaire_app::effects::{DiskOp, DiskOut, Enc, Entry, Loaded, Script};
use visionaire_text::edit::natural;
use visionaire_text::encoding::{self, Encoding};
use visionaire_text::extra;
use visionaire_text::rope::Rope;

const MARK: &str = "com.apple.TextEncoding";

pub fn said(e: &io::Error) -> String {
    let s = e.to_string();
    s.split(" (os error").next().unwrap_or(&s).to_string()
}

pub fn time_of(m: &fs::Metadata) -> f64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64())
}

fn c(p: &Path) -> CString {
    CString::new(p.as_os_str().as_bytes()).unwrap_or_default()
}

fn mark_of(path: &Path) -> Option<&'static Encoding> {
    let mut b = [0u8; 128];
    let name = CString::new(MARK).unwrap();
    // SAFETY: the buffer and its length belong together, both names end with a zero.
    let n = unsafe { libc::getxattr(c(path).as_ptr(), name.as_ptr(), b.as_mut_ptr().cast(), b.len(), 0, 0) };
    (n > 0).then(|| encoding::from_mark(&b[..n as usize])).flatten()
}

fn set_mark(path: &Path, e: &Encoding) {
    let (name, v) = (CString::new(MARK).unwrap(), encoding::to_mark(e));
    // SAFETY: as above. A disk without such marks says no, and that is fine.
    unsafe { libc::setxattr(c(path).as_ptr(), name.as_ptr(), v.as_ptr().cast(), v.len(), 0, 0) };
}

pub fn load(path: &Path, encoding: Option<Enc>, order: &[Enc], declared: bool) -> io::Result<Loaded> {
    let meta = fs::metadata(path)?;
    if meta.is_dir() {
        return Err(io::Error::other("It is a folder"));
    }
    if meta.len() > 2 << 30 {
        return Err(io::Error::other("It is larger than 2 GB"));
    }
    let bytes = fs::read(path)?;
    let order: Vec<_> = order.iter().map(|e| e.0).collect();
    let (e, bom) = match encoding {
        Some(Enc(e)) => (e, e.is_unicode() && encoding::detect(&bytes, None, false, &[]).1),
        None => encoding::detect(&bytes, mark_of(path), declared, &order),
    };
    let (text, whole) = e.read(&bytes);
    drop(bytes);
    let rope = Rope::new(&text);
    let eol = extra::eol_of(&rope);
    // SAFETY: the path ends with a zero.
    let readonly = unsafe { libc::access(c(path).as_ptr(), libc::W_OK) } != 0;
    let created = meta.created().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64());
    Ok(Loaded { text: rope, encoding: Enc(e), bom, whole, eol, modified: time_of(&meta), created, size: meta.len(), readonly })
}

unsafe extern "C" {
    fn copyfile(from: *const libc::c_char, to: *const libc::c_char, state: *mut libc::c_void, flags: u32) -> libc::c_int;
}
/// Rights and the marks on a file, but not what is in it.
const METADATA: u32 = 1 | 2 | 4;

/// Writes beside the file and puts it in its place, with the old one's
/// rights. Where nothing can be made beside it, it is written over.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // A link stays a link: what it points to is written.
    let path = fs::canonicalize(path).unwrap_or(path.to_path_buf());
    let old = fs::metadata(&path).ok();
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let near = path.with_file_name(format!(".{name}.{}.saving", std::process::id()));
    let made = (|| {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&near)?;
        f.write_all(bytes)?;
        f.sync_data()?;
        if let Some(m) = &old {
            // SAFETY: both paths end with a zero; no state is asked for.
            unsafe { copyfile(c(&path).as_ptr(), c(&near).as_ptr(), std::ptr::null_mut(), METADATA) };
            if m.nlink() > 1 {
                // Other names of the same file would lose it.
                return Err(io::Error::other("linked"));
            }
        }
        fs::rename(&near, &path)
    })();
    if made.is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&near);
    fs::write(&path, bytes)
}

fn save(path: &Path, text: &Rope, e: &Encoding, bom: bool, mark: bool) -> io::Result<DiskOut> {
    let (bytes, lost) = e.write(text, bom);
    write(path, &bytes)?;
    if mark {
        set_mark(path, e);
    }
    let meta = fs::metadata(path)?;
    Ok(DiskOut::Saved { modified: time_of(&meta), size: meta.len(), lost })
}

fn list(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = vec![];
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" || name.ends_with(".saving") {
            continue;
        }
        let kind = e.file_type()?;
        let dir = kind.is_dir() || (kind.is_symlink() && e.path().is_dir());
        out.push(Entry { hidden: name.starts_with('.'), name, path: e.path(), dir });
    }
    out.sort_by_cached_key(|e| (!e.dir, Name(e.name.to_lowercase())));
    Ok(out)
}

#[derive(PartialEq, Eq)]
struct Name(String);
impl PartialOrd for Name {
    fn partial_cmp(&self, o: &Name) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Name {
    fn cmp(&self, o: &Name) -> std::cmp::Ordering {
        natural(&self.0, &o.0)
    }
}

/// `10)Sort.^@s.py`: a number for the order, then a shortcut, both not shown.
fn script_name(file: &str) -> (String, String) {
    let stem = file.rsplit_once('.').map_or(file, |s| s.0);
    let stem = match stem.split_once(')') {
        Some((n, rest)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => rest,
        _ => stem,
    };
    if let Some((name, k)) = stem.rsplit_once('.') {
        let letter = k.trim_start_matches(['^', '~', '$', '@']);
        let mods = &k[..k.len() - letter.len()];
        if letter.chars().count() == 1 && mods.contains(['@', '^']) {
            let mut key = String::new();
            for (m, n) in [('^', "ctrl+"), ('~', "alt+"), ('$', "shift+"), ('@', "cmd+")] {
                if mods.contains(m) {
                    key.push_str(n);
                }
            }
            return (name.into(), key + &letter.to_lowercase());
        }
    }
    (stem.into(), String::new())
}

fn scripts(dir: &Path, depth: usize, out: &mut Vec<Script>) {
    for e in list(dir).unwrap_or_default() {
        if e.hidden || out.len() > 500 {
            continue;
        }
        let (name, key) = if e.dir { (e.name.clone(), String::new()) } else { script_name(&e.name) };
        out.push(Script { name, path: e.path.clone(), depth, dir: e.dir, key });
        if e.dir && depth < 5 {
            scripts(&e.path, depth + 1, out);
        }
    }
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    // Everything of it, on the same disk without reading it: ALL, CLONE, RECURSIVE, EXCL.
    let flags = 15 | 1 << 24 | 1 << 15 | 1 << 17;
    // SAFETY: both paths end with a zero.
    if unsafe { copyfile(c(from).as_ptr(), c(to).as_ptr(), std::ptr::null_mut(), flags) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Everything but watching.
pub fn run(op: &DiskOp, support: &Path) -> DiskOut {
    let done = |r: io::Result<()>| r.map_or_else(|e| DiskOut::Failed(said(&e)), |_| DiskOut::Done);
    let free = |p: &Path| if p.symlink_metadata().is_ok() { Err(io::Error::other("There is one of that name")) } else { Ok(()) };
    match op {
        DiskOp::Open { path, encoding, order, declared } => load(path, *encoding, order, *declared).map_or_else(|e| DiskOut::Failed(said(&e)), |l| DiskOut::Loaded(Box::new(l))),
        DiskOp::Save { path, text, encoding, bom, mark } => save(path, text, encoding.0, *bom, *mark).unwrap_or_else(|e| DiskOut::Failed(said(&e))),
        DiskOp::List { dir } => list(dir).map_or_else(|e| DiskOut::Failed(said(&e)), DiskOut::Entries),
        DiskOp::Check { path } => DiskOut::Modified(fs::metadata(path).ok().map(|m| time_of(&m))),
        DiskOp::Keep { name, text } => done(fs::create_dir_all(support).and_then(|_| write(&support.join(name), text.text().as_bytes()))),
        DiskOp::KeepSession { session, texts, all } => done((|| {
            let dir = support.join("Unsaved");
            fs::create_dir_all(&dir)?;
            for (name, text) in texts {
                write(&dir.join(name), text.text().as_bytes())?;
            }
            write(&support.join("session.json"), session.as_bytes())?;
            // Only now nothing needs the others.
            let all: HashSet<&str> = all.iter().map(|a| a.as_str()).collect();
            for e in fs::read_dir(&dir)?.flatten() {
                if !all.contains(e.file_name().to_string_lossy().as_ref()) {
                    let _ = fs::remove_file(e.path());
                }
            }
            Ok(())
        })()),
        DiskOp::ReadText { path } => fs::read_to_string(path).map_or_else(|e| DiskOut::Failed(said(&e)), DiskOut::Text),
        DiskOp::WriteText { path, text } => done(write(path, text.as_bytes())),
        DiskOp::NewFile { path } => done(free(path).and_then(|_| fs::write(path, ""))),
        DiskOp::NewFolder { path } => done(free(path).and_then(|_| fs::create_dir(path))),
        DiskOp::Rename { from, to } => {
            // Only the case of the letters may differ on a disk that ignores it.
            let same = from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
            done(if same { Ok(()) } else { free(to) }.and_then(|_| fs::rename(from, to)))
        }
        DiskOp::Copy { from, to } => done(copy(from, to)),
        DiskOp::Scripts => {
            let mut out = vec![];
            scripts(&support.join("Scripts"), 0, &mut out);
            DiskOut::Scripts(out)
        }
        DiskOp::Watch { .. } => DiskOut::Done,
    }
}

/// The texts that were in no file at the end.
pub fn unsaved(support: &Path) -> std::collections::HashMap<String, String> {
    let read = |e: fs::DirEntry| Some((e.file_name().to_string_lossy().into_owned(), fs::read_to_string(e.path()).ok()?));
    fs::read_dir(support.join("Unsaved")).map(|d| d.flatten().filter_map(read).collect()).unwrap_or_default()
}

/// A person's own languages.
pub fn languages(support: &Path) -> Vec<visionaire_text::lang::LangFile> {
    let of = |p: PathBuf| serde_json::from_str(&fs::read_to_string(p).ok()?).ok();
    fs::read_dir(support.join("Syntaxes")).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).filter_map(of).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_scripts() {
        assert_eq!(script_name("10)Sort it.^@S.py"), ("Sort it".into(), "ctrl+cmd+s".into()));
        assert_eq!(script_name("a.b.sh"), ("a.b".into(), String::new()));
    }

    #[test]
    fn writing_keeps_what_a_file_is() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let (f, l) = (d.path().join("a.sh"), d.path().join("link"));
        fs::write(&f, "old").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o750)).unwrap();
        std::os::unix::fs::symlink(&f, &l).unwrap();
        write(&l, b"new").unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "new");
        assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o750);
        assert!(fs::symlink_metadata(&l).unwrap().is_symlink());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
        let e = encoding::named("koi8-r").unwrap();
        save(&f, &Rope::new("мир"), e, false, true).unwrap();
        let l = load(&f, None, &[], true).unwrap();
        assert_eq!((l.text.text().as_str(), l.encoding.0.id), ("мир", "koi8-r"));
    }
}
