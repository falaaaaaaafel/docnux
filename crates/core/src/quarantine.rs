//! Undoable deletion: items are renamed into a quarantine batch and purged after N days.
use crate::{fmt, paths, walk};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry { pub orig: PathBuf, pub stored: String, pub bytes: u64 }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Batch { pub id: i64, pub label: String, pub entries: Vec<Entry> }

pub fn dir() -> PathBuf { paths::app_data().join("quarantine") }

pub fn new_batch(label: &str) -> Batch { Batch { id: fmt::now(), label: label.into(), entries: vec![] } }

/// Move `path` into the batch. Err if it cannot be renamed (e.g. different filesystem).
pub fn stash(b: &mut Batch, path: &Path, bytes: u64) -> Result<(), String> {
    let d = dir().join(b.id.to_string());
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let stored = format!("{}", b.entries.len());
    let dest = d.join(&stored);
    match std::fs::rename(path, &dest) {
        Ok(()) => {}
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            // different filesystem (e.g. tmpfs /tmp): copy, then remove the original
            if let Err(e) = copy_tree(path, &dest) { let _ = crate::guard::remove(&dest); return Err(e.to_string()); }
            crate::guard::remove(path).map_err(|e| e.to_string())?;
        }
        Err(e) => return Err(e.to_string()),
    }
    b.entries.push(Entry { orig: path.to_path_buf(), stored, bytes });
    Ok(())
}

pub fn commit(b: &Batch) {
    if b.entries.is_empty() { return; }
    let d = dir().join(b.id.to_string());
    if let Ok(s) = serde_json::to_string(b) { let _ = std::fs::write(d.join("manifest.json"), s); }
}

pub fn list() -> Vec<Batch> {
    let mut v: Vec<Batch> = vec![];
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.flatten() {
            if let Ok(s) = std::fs::read_to_string(e.path().join("manifest.json")) {
                if let Ok(b) = serde_json::from_str::<Batch>(&s) { v.push(b); }
            }
        }
    }
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

pub fn restore(id: i64) -> Result<usize, String> {
    let d = dir().join(id.to_string());
    let b: Batch = serde_json::from_str(&std::fs::read_to_string(d.join("manifest.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut n = 0;
    for e in &b.entries {
        let src = d.join(&e.stored);
        if !src.exists() || e.orig.exists() { continue; }
        if let Some(p) = e.orig.parent() { let _ = std::fs::create_dir_all(p); }
        if std::fs::rename(&src, &e.orig).is_ok() { n += 1; }
    }
    if n == b.entries.len() || std::fs::read_dir(&d).map(|r| r.count() <= 1).unwrap_or(true) { let _ = std::fs::remove_dir_all(&d); }
    Ok(n)
}

pub fn purge(id: i64) { let _ = std::fs::remove_dir_all(dir().join(id.to_string())); }

pub fn purge_old(days: u32) -> u64 {
    let cutoff = fmt::now() - days as i64 * 86400;
    let mut freed = 0;
    for b in list() { if b.id < cutoff { freed += b.entries.iter().map(|e| e.bytes).sum::<u64>(); purge(b.id); } }
    freed
}

pub fn size() -> u64 { walk::usage(&dir()).bytes }

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    let md = std::fs::symlink_metadata(src)?;
    if md.file_type().is_symlink() {
        std::os::unix::fs::symlink(std::fs::read_link(src)?, dst)
    } else if md.is_dir() {
        std::fs::create_dir(dst)?;
        for e in std::fs::read_dir(src)? { let e = e?; copy_tree(&e.path(), &dst.join(e.file_name()))?; }
        Ok(())
    } else if md.is_file() {
        std::fs::copy(src, dst).map(|_| ())
    } else { Ok(()) } // sockets/fifos are skipped
}
