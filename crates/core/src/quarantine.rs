//! Undoable deletion: items are moved into a quarantine batch and purged after N days.
//!
//! Every move is written to `journal.jsonl` *before* it happens, so files stay restorable even if the
//! app is killed half way or the disk is too full to write the final `manifest.json`.
use crate::{fmt, guard, paths, walk};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
#[cfg(not(target_os = "macos"))]
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry { pub orig: PathBuf, pub stored: String, pub bytes: u64 }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Batch {
    pub id: i64,
    pub label: String,
    pub entries: Vec<Entry>,
    /// Number given to the next stored item. Never reused within a batch.
    #[serde(skip)]
    next: usize,
}

/// What a restore did. `kept` items stay in quarantine, usually because a newer file took their place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restored { pub done: usize, pub kept: usize }

pub fn dir() -> PathBuf { paths::app_data().join("quarantine") }
fn batch_dir(id: i64) -> PathBuf { dir().join(id.to_string()) }

pub fn new_batch(label: &str) -> Batch { Batch { id: fmt::now(), label: label.into(), entries: vec![], next: 0 } }

fn exists(p: &Path) -> bool { std::fs::symlink_metadata(p).is_ok() }

/// Give the batch a directory of its own. Ids are timestamps, so two batches started in the same second
/// would otherwise share one and overwrite each other's files.
fn claim(b: &mut Batch) -> Result<(), String> {
    let mut private = std::fs::DirBuilder::new();
    private.recursive(true).mode(0o700);
    private.create(dir()).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(dir(), std::fs::Permissions::from_mode(0o700));
    private.recursive(false);
    for _ in 0..1000 {
        match private.create(batch_dir(b.id)) {
            Ok(()) => return journal(b, &serde_json::json!({ "label": b.label })).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => b.id += 1,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("no free quarantine slot".into())
}

fn journal(b: &Batch, line: &impl Serialize) -> io::Result<()> {
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(batch_dir(b.id).join("journal.jsonl"))?;
    let mut s = serde_json::to_string(line)?;
    s.push('\n');
    f.write_all(s.as_bytes())
}

/// Move `path` into the batch. On error the original is untouched, or (when only part of it could be
/// removed) the complete copy stays listed in the batch.
pub fn stash(b: &mut Batch, path: &Path, bytes: u64) -> Result<(), String> {
    guard::no_mounts(path)?;
    if !exists(path) { return Err("no longer exists".into()); }
    if b.next == 0 { claim(b)?; }
    let e = Entry { orig: path.to_path_buf(), stored: b.next.to_string(), bytes };
    b.next += 1;
    let dest = batch_dir(b.id).join(&e.stored);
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

#[cfg(target_os = "macos")]
use crate::mac::sys::rename_new as rename;
#[cfg(not(target_os = "macos"))]
use std::fs::rename;

pub fn commit(b: &Batch) {
    if b.next == 0 { return; }
    let d = batch_dir(b.id);
    if b.entries.is_empty() { let _ = std::fs::remove_dir_all(&d); return; }
    if let Ok(s) = serde_json::to_string(b) { let _ = paths::write_atomic(&d.join("manifest.json"), s.as_bytes()); }
}

fn load(d: &Path) -> Option<Batch> {
    let id = d.file_name()?.to_str()?.parse::<i64>().ok()?;
    if let Some(b) = std::fs::read_to_string(d.join("manifest.json")).ok().and_then(|s| serde_json::from_str::<Batch>(&s).ok()) {
        return Some(Batch { id, ..b });
    }
    // interrupted before the manifest was written: rebuild it from the journal
    let s = std::fs::read_to_string(d.join("journal.jsonl")).ok()?;
    let label = s.lines().next().and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .and_then(|v| v["label"].as_str().map(String::from)).unwrap_or_else(|| "Interrupted cleanup".into());
    let entries: Vec<Entry> = s.lines().filter_map(|l| serde_json::from_str(l).ok()).filter(|e: &Entry| exists(&d.join(&e.stored))).collect();
    (!entries.is_empty()).then_some(Batch { id, label, entries, next: 0 })
}

pub fn list() -> Vec<Batch> {
    let mut v: Vec<Batch> = std::fs::read_dir(dir()).map(|rd| rd.flatten().filter_map(|e| load(&e.path())).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

/// Put everything back where it was. Never overwrites: items whose place is taken stay in quarantine.
pub fn restore(id: i64) -> Result<Restored, String> {
    let d = batch_dir(id);
    let mut b = load(&d).ok_or("this quarantine batch cannot be read")?;
    let mut r = Restored::default();
    let mut left = vec![];
    for e in std::mem::take(&mut b.entries) {
        let src = d.join(&e.stored);
        if !exists(&src) { continue; }
        if put_back(&src, &e.orig).is_ok() { r.done += 1; } else { r.kept += 1; left.push(e); }
    }
    if left.is_empty() { purge(id); return Ok(r); }
    b.entries = left;
    if let Ok(s) = serde_json::to_string(&b) { paths::write_atomic(&d.join("manifest.json"), s.as_bytes()).map_err(|e| e.to_string())?; }
    Ok(r)
}

fn put_back(src: &Path, orig: &Path) -> io::Result<()> {
    if exists(orig) { return Err(io::ErrorKind::AlreadyExists.into()); }
    if let Some(p) = orig.parent() { std::fs::create_dir_all(p)?; }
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

pub fn purge(id: i64) { let _ = guard::remove(&batch_dir(id)); }

pub fn purge_old(days: u32) -> u64 {
    let cutoff = fmt::now() - days as i64 * 86400;
    let mut freed = 0;
    for b in list() { if b.id < cutoff { freed += b.entries.iter().map(|e| e.bytes).sum::<u64>(); purge(b.id); } }
    freed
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
