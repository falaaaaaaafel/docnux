//! Duplicate finder: size buckets -> 64 KiB head hash -> full BLAKE3 (inode-aware).
use crate::walk;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub struct DupFile { pub path: PathBuf, pub mtime: i64 }
#[derive(Clone, Debug)]
pub struct Group { pub size: u64, pub files: Vec<DupFile>, pub keep: usize }
impl Group { pub fn wasted(&self) -> u64 { self.size * (self.files.len() as u64 - 1) } }

#[derive(Default)]
pub struct Progress { pub scanned: AtomicU64, pub phase: AtomicU64, pub cancel: AtomicBool }

/// Still a regular file of the size it had during the scan.
pub fn intact(p: &Path, size: u64) -> bool { std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.len() == size) }

fn hash_head(p: &Path, n: usize) -> Option<[u8; 32]> {
    let mut f = File::open(p).ok()?;
    let mut buf = vec![0u8; n];
    let mut got = 0;
    while got < n { let r = f.read(&mut buf[got..]).ok()?; if r == 0 { break; } got += r; }
    Some(*blake3::hash(&buf[..got]).as_bytes())
}
fn hash_full(p: &Path) -> Option<[u8; 32]> {
    let mut f = File::open(p).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop { let r = f.read(&mut buf).ok()?; if r == 0 { break; } h.update(&buf[..r]); }
    Some(*h.finalize().as_bytes())
}

/// Which copy to keep: shallow path, no "copy"-style suffix, oldest mtime. Lower score wins.
fn keep_score(f: &DupFile) -> f64 {
    let s = f.path.to_string_lossy().to_lowercase();
    let depth = f.path.components().count() as f64;
    let copyish = [" (1)", " (2)", "copy", "salinan", "- copy", "_copy", "(copy)"].iter().any(|m| s.contains(m)) as u8 as f64;
    let dl = (s.contains("/downloads/") || s.contains("/tmp/")) as u8 as f64;
    depth + 6.0 * copyish + 2.0 * dl + f.mtime as f64 / 1e11
}

pub fn find(roots: &[PathBuf], min_bytes: u64, pr: &Progress) -> Vec<Group> {
    let by_size: Mutex<HashMap<u64, Vec<(PathBuf, i64, u64, u64)>>> = Mutex::new(HashMap::new());
    let skip = |n: &str| n.starts_with('.') || matches!(n, "node_modules" | "target" | "__pycache__" | "snap" | "Trash");
    for r in roots {
        walk::for_each_file(r, &skip, &|p, md| {
            if !md.is_file() { return; }
            pr.scanned.fetch_add(1, Ordering::Relaxed);
            if md.len() >= min_bytes && !pr.cancel.load(Ordering::Relaxed) {
                by_size.lock().unwrap().entry(md.len()).or_default().push((p.to_path_buf(), md.mtime(), md.dev(), md.ino()));
            }
        });
    }
    pr.phase.store(1, Ordering::Relaxed);
    let buckets: Vec<_> = by_size.into_inner().unwrap().into_iter().filter(|(_, v)| v.len() > 1).collect();
    let mut out: Vec<Group> = buckets.into_par_iter().flat_map(|(size, files)| {
        // drop hardlinks to the same inode
        let mut files = files;
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut seen = std::collections::HashSet::new();
        let files: Vec<_> = files.into_iter().filter(|f| seen.insert((f.2, f.3))).collect();
        if files.len() < 2 { return vec![]; }
        let mut heads: HashMap<[u8; 32], Vec<_>> = HashMap::new();
        for f in files { if let Some(h) = hash_head(&f.0, 65536) { heads.entry(h).or_default().push(f); } }
        let mut groups = vec![];
        for (_, cand) in heads.into_iter().filter(|(_, v)| v.len() > 1) {
            let mut full: HashMap<[u8; 32], Vec<DupFile>> = HashMap::new();
            if size <= 65536 { full.entry([0; 32]).or_default().extend(cand.into_iter().map(|c| DupFile { path: c.0, mtime: c.1 })); }
            else {
                let hashed: Vec<_> = cand.into_par_iter().filter_map(|c| hash_full(&c.0).map(|h| (h, DupFile { path: c.0, mtime: c.1 }))).collect();
                for (h, f) in hashed { full.entry(h).or_default().push(f); }
            }
            for (_, fs) in full.into_iter().filter(|(_, v)| v.len() > 1) {
                let keep = fs.iter().enumerate().min_by(|a, b| keep_score(a.1).partial_cmp(&keep_score(b.1)).unwrap()).map(|x| x.0).unwrap_or(0);
                groups.push(Group { size, files: fs, keep });
            }
        }
        groups
    }).collect();
    out.sort_by(|a, b| b.wasted().cmp(&a.wasted()));
    out
}
