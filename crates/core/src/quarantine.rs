//! Undoable deletion: items are moved into a quarantine batch and purged after N days.
//!
//! Every move is written to `journal.jsonl` *before* it happens, so files stay restorable even if the
//! app is killed half way or the disk is too full to write the final `manifest.json`.
use crate::{fmt, guard, paths, walk};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{self, Write};
#[cfg(not(target_os = "macos"))]
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry { pub orig: PathBuf, pub stored: String, pub bytes: u64 }

/// Where a batch waits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Store {
    /// In your home folder.
    #[default]
    Own,
    /// DocMac: what only an administrator may move, in a folder that only an administrator can change or open.
    Locked,
}
impl Store {
    pub fn dir(self) -> PathBuf {
        match self { Store::Own => paths::app_data().join("quarantine"), Store::Locked => PathBuf::from("/Library/DocMac/Quarantine") }
    }
    pub fn batch(self, id: i64) -> PathBuf { self.dir().join(id.to_string()) }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Batch {
    #[serde(skip)]
    pub store: Store,
    pub id: i64,
    pub label: String,
    pub entries: Vec<Entry>,
    /// Number given to the next stored item. Never reused within a batch.
    #[serde(skip)]
    next: usize,
    /// Set while the batch is being filled, see `hold`.
    #[serde(skip)]
    held: Option<Arc<std::fs::File>>,
}

/// What a restore did. `kept` items stay in quarantine, usually because a newer file took their place.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restored { pub done: usize, pub kept: usize }

pub fn dir() -> PathBuf { Store::Own.dir() }

pub fn new_batch(label: &str) -> Batch { new_batch_in(Store::Own, label) }
pub fn new_batch_in(store: Store, label: &str) -> Batch { Batch { store, id: fmt::now(), label: label.into(), entries: vec![], next: 0, held: None } }
impl Batch {
    fn dir(&self) -> PathBuf { self.store.batch(self.id) }
}

fn exists(p: &Path) -> bool { std::fs::symlink_metadata(p).is_ok() }

/// Keep a batch to yourself while it is filled, restored or deleted, so that none of these ever meet, not even when one of
/// them runs in a terminal. Fails while someone else has it. The system lets go of it when the program ends.
fn hold(d: &Path) -> Result<Option<Arc<std::fs::File>>, String> {
    let Some(f) = lock_file(d) else { return Ok(None) };
    // someone who only looks lets go of it at once
    for _ in 0..50 {
        if lock(&f, libc::LOCK_EX) { return Ok(Some(Arc::new(f))); }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Err("a cleanup is still using this batch".into())
}

fn lock_file(d: &Path) -> Option<std::fs::File> {
    // everyone can open the journal of a locked batch, and could keep it that way. Its `items` are the administrator's
    std::fs::File::open(d.join(if d.starts_with(Store::Locked.dir()) { "items" } else { "journal.jsonl" })).ok()
}

fn lock(f: &std::fs::File, how: libc::c_int) -> bool {
    use std::os::fd::AsRawFd;
    unsafe { libc::flock(f.as_raw_fd(), how | libc::LOCK_NB) == 0 || io::Error::last_os_error().kind() != io::ErrorKind::WouldBlock }
}

/// Give the batch a directory of its own. Ids are timestamps, so two batches started in the same second
/// would otherwise share one and overwrite each other's files.
fn claim(b: &mut Batch) -> Result<(), String> {
    // everyone may read the list of a locked batch, so that DocMac can show it, but nobody can reach the files
    let mode = if b.store == Store::Locked { 0o755 } else { 0o700 };
    let mut private = std::fs::DirBuilder::new();
    private.recursive(true).mode(mode);
    private.create(b.store.dir()).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(b.store.dir(), std::fs::Permissions::from_mode(mode));
    private.recursive(false);
    for _ in 0..1000 {
        match private.create(b.dir()) {
            Ok(()) => {
                if b.store == Store::Locked { private.mode(0o700).create(b.dir().join("items")).map_err(|e| e.to_string())?; }
                journal(b, &serde_json::json!({ "label": b.label })).map_err(|e| e.to_string())?;
                b.held = hold(&b.dir())?;
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => b.id += 1,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("no free quarantine slot".into())
}

fn journal(b: &Batch, line: &impl Serialize) -> io::Result<()> {
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(b.dir().join("journal.jsonl"))?;
    let mut s = serde_json::to_string(line)?;
    s.push('\n');
    f.write_all(s.as_bytes())?;
    // the line has to reach the disk before the file moves, or a power cut leaves a file that nobody knows the place of
    #[cfg(target_os = "macos")]
    if unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&f), libc::F_BARRIERFSYNC) } == -1 { f.sync_all()?; }
    Ok(())
}

/// Move `path` into the batch. On error the original is untouched, or (when only part of it could be
/// removed) the complete copy stays listed in the batch.
pub fn stash(b: &mut Batch, path: &Path, bytes: u64) -> Result<(), String> {
    guard::no_mounts(path)?;
    if !exists(path) { return Err("no longer exists".into()); }
    if b.next == 0 { claim(b)?; }
    let e = Entry { orig: path.to_path_buf(), stored: if b.store == Store::Locked { format!("items/{}", b.next) } else { b.next.to_string() }, bytes };
    b.next += 1;
    let dest = b.dir().join(&e.stored);
    journal(b, &e).map_err(|e| e.to_string())?;
    match rename(path, &dest) {
        Ok(()) => { b.entries.push(e); Ok(()) }
        // a copy can lose what makes an app or a library work, so DocMac only ever moves
        #[cfg(target_os = "macos")]
        Err(x) if x.raw_os_error() == Some(libc::EXDEV) => Err("is on another disk".into()),
        #[cfg(target_os = "macos")]
        Err(x) if x.raw_os_error() == Some(libc::EPERM) => Err("macOS does not allow it".into()),
        #[cfg(not(target_os = "macos"))]
        Err(x) if x.raw_os_error() == Some(libc::EXDEV) => {
            // different filesystem (e.g. tmpfs /tmp): copy, then remove the original
            if let Err(x) = copy_tree(path, &dest) { let _ = guard::remove(&dest); return Err(x.to_string()); }
            b.entries.push(e);
            guard::remove(path).map_err(|e| e.to_string())
        }
        Err(x) => Err(x.to_string()),
    }
}

/// Put one thing back at once, when the rest of its batch cannot go. It stays in the batch if that fails.
#[cfg(target_os = "macos")]
pub fn unstash(b: &mut Batch, path: &Path) -> Result<(), String> {
    let Some(i) = b.entries.iter().position(|e| e.orig == path) else { return Ok(()) };
    put_back(&b.dir().join(&b.entries[i].stored), path).map_err(|e| e.to_string())?;
    b.entries.remove(i);
    Ok(())
}

#[cfg(target_os = "macos")]
use crate::mac::sys::rename_new as rename;
#[cfg(not(target_os = "macos"))]
use std::fs::rename;

pub fn commit(b: &Batch) {
    if b.next == 0 { return; }
    let d = b.dir();
    if b.entries.is_empty() {
        if cfg!(target_os = "macos") { tidy(&d); } else { let _ = std::fs::remove_dir_all(&d); }
        return;
    }
    if let Ok(s) = serde_json::to_string(b) { let _ = paths::write_atomic(&d.join("manifest.json"), s.as_bytes()); }
    // from here on it can be restored
    if let Some(f) = &b.held { unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&**f), libc::LOCK_UN); } }
}

/// Remove the folder of a batch that has no files left, and never more than that: a file that no list mentions stays.
fn tidy(d: &Path) -> bool {
    const OURS: &[&str] = &["manifest.json", "manifest.tmp", "journal.jsonl", "expires", "keep"];
    let _ = std::fs::remove_dir(d.join("items")); // fails while something is in it
    if !std::fs::read_dir(d).is_ok_and(|rd| rd.into_iter().all(|e| e.is_ok_and(|e| OURS.iter().any(|o| e.file_name() == *o)))) { return false; }
    for n in OURS { let _ = std::fs::remove_file(d.join(n)); }
    std::fs::remove_dir(d).is_ok()
}

fn load(store: Store, d: &Path) -> Option<Batch> {
    let id = d.file_name()?.to_str()?.parse::<i64>().ok()?;
    if let Some(b) = std::fs::read_to_string(d.join("manifest.json")).ok().and_then(|s| serde_json::from_str::<Batch>(&s).ok()) {
        return Some(Batch { store, id, ..b });
    }
    // interrupted before the manifest was written: rebuild it from the journal
    let s = std::fs::read_to_string(d.join("journal.jsonl")).ok()?;
    let label = s.lines().next().and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .and_then(|v| v["label"].as_str().map(String::from)).unwrap_or_else(|| "Interrupted cleanup".into());
    let entries: Vec<Entry> = s.lines().filter_map(|l| serde_json::from_str(l).ok())
        // without the password nobody can look whether it is there
        .filter(|e: &Entry| (store == Store::Locked && paths::uid() != 0) || exists(&d.join(&e.stored))).collect();
    (!entries.is_empty()).then_some(Batch { store, id, label, entries, next: 0, held: None })
}

/// Every batch that can be restored. One that is still being filled is not listed yet.
pub fn list() -> Vec<Batch> { list_in(Store::Own) }
pub fn list_in(store: Store) -> Vec<Batch> {
    let mut v: Vec<Batch> = std::fs::read_dir(store.dir()).into_iter().flatten().flatten().filter_map(|e| {
        // any number may look at the same time, but not while it is filled, restored or deleted
        let f = lock_file(&e.path());
        if !f.as_ref().is_none_or(|f| lock(f, libc::LOCK_SH)) { return None; }
        load(store, &e.path())
    }).collect();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

/// Put everything back where it was. Never overwrites: items whose place is taken stay in quarantine.
pub fn restore(id: i64) -> Result<Restored, String> { restore_in(Store::Own, id) }
pub fn restore_in(store: Store, id: i64) -> Result<Restored, String> {
    let d = store.batch(id);
    let _held = hold(&d)?;
    let mut b = load(store, &d).ok_or("this quarantine batch cannot be read")?;
    let mut r = Restored::default();
    let mut left = vec![];
    let mut all = std::mem::take(&mut b.entries);
    // A service of the whole Mac comes last, and only when all it may run is back. Otherwise the system would start
    // whatever stands in the place of its program now
    let service = |e: &Entry| store == Store::Locked && e.orig.starts_with("/Library/LaunchDaemons");
    // and a file that belongs to a database after that
    all.sort_by_key(|e| (service(e), crate::sqlite::of(&e.orig).is_some()));
    let of: HashSet<PathBuf> = all.iter().filter(|e| exists(&d.join(&e.stored))).map(|e| e.orig.clone()).collect();
    let mut back = HashSet::new();
    for e in all {
        let src = d.join(&e.stored);
        if !exists(&src) { continue; }
        if !(service(&e) && left.iter().any(|l| !service(l))) && crate::sqlite::fits(&e.orig, &src, &of, &back) && put_back(&src, &e.orig).is_ok() { r.done += 1; back.insert(e.orig); } else { r.kept += 1; left.push(e); }
    }
    if left.is_empty() && tidy(&d) { return Ok(r); }
    // what could not go back must not expire: it may be the only copy
    if cfg!(target_os = "macos") && !left.is_empty() { std::fs::write(d.join("keep"), "").map_err(|e| e.to_string())?; }
    b.entries = left;
    if let Ok(s) = serde_json::to_string(&b) { paths::write_atomic(&d.join("manifest.json"), s.as_bytes()).map_err(|e| e.to_string())?; }
    Ok(r)
}

fn put_back(src: &Path, orig: &Path) -> io::Result<()> {
    if exists(orig) { return Err(io::ErrorKind::AlreadyExists.into()); }
    if let Some(p) = orig.parent() {
        // an administrator makes no folders behind a link that someone else may have put there
        #[cfg(target_os = "macos")]
        if paths::uid() == 0 { crate::mac::sys::make_dirs(p)?; }
        std::fs::create_dir_all(p)?;
    }
    match rename(src, orig) {
        #[cfg(not(target_os = "macos"))]
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            if let Err(e) = copy_tree(src, orig) { let _ = guard::remove(orig); return Err(e); }
            let _ = guard::remove(src);
            Ok(())
        }
        r => r,
    }
}

/// Delete a batch for good. `Err` while a cleanup still uses it, or when something of it is still there afterwards.
pub fn purge(id: i64) -> Result<(), String> { purge_in(Store::Own, id) }
pub fn purge_in(store: Store, id: i64) -> Result<(), String> {
    let d = store.batch(id);
    let Ok(_held) = hold(&d) else { return Err("a cleanup is still using this batch".into()) };
    let r = guard::remove(&d);
    if exists(&d) { Err(format!("could not be deleted completely{}", r.err().map_or(String::new(), |e| format!(": {e}")))) } else { Ok(()) }
}

pub fn purge_old(days: u32) -> u64 { purge_old_at(days, fmt::now()) }

/// `purge_old`, with the clock as a parameter for tests. What is in Quarantine although it is turned off, such as a
/// folder from Space Lens, stays for a day.
pub fn purge_old_at(days: u32, now: i64) -> u64 {
    let cutoff = now - days.max(1) as i64 * 86400;
    let mut freed = 0;
    for b in list() {
        if b.id >= cutoff { if cfg!(target_os = "macos") { let _ = std::fs::remove_file(b.dir().join("expires")); } continue; }
        if cfg!(target_os = "macos") && !due(&b.dir(), now) { continue; }
        if purge(b.id).is_ok() { freed += b.entries.iter().map(|e| e.bytes).sum::<u64>(); }
    }
    freed
}

/// May a batch that is past its limit go now? When the clock is wrong, or the limit was just lowered, everything is
/// suddenly old. So the first look only writes down the date, and the batch goes a day later at the earliest.
fn due(d: &Path, now: i64) -> bool {
    if d.join("keep").exists() { return false; }
    let note = d.join("expires");
    match std::fs::read_to_string(&note).ok().and_then(|s| s.trim().parse::<i64>().ok()) {
        Some(t) if t <= now => now - t >= 86400,
        _ => { let _ = std::fs::write(&note, now.to_string()); false }
    }
}

pub fn size() -> u64 { walk::usage(&dir()).bytes }

/// Copy with permissions and modification times. Sockets and fifos are skipped.
#[cfg(not(target_os = "macos"))]
fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    let md = std::fs::symlink_metadata(src)?;
    if md.file_type().is_symlink() { return std::os::unix::fs::symlink(std::fs::read_link(src)?, dst); }
    if md.is_dir() {
        std::fs::DirBuilder::new().mode(0o700).create(dst)?;
        for e in std::fs::read_dir(src)? { let e = e?; copy_tree(&e.path(), &dst.join(e.file_name()))?; }
    } else if md.is_file() {
        std::fs::copy(src, dst)?;
    } else { return Ok(()); }
    if let (Ok(f), Ok(t)) = (std::fs::File::open(dst), md.modified()) { let _ = f.set_modified(t); }
    let _ = std::os::unix::fs::lchown(dst, None, Some(md.gid()));
    std::fs::set_permissions(dst, md.permissions())
}
