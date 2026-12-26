//! Space Lens (packed bubbles) + large/old file finder.
use crate::walk;
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub struct Node { pub name: String, pub path: PathBuf, pub bytes: u64, pub is_dir: bool }

/// Sizes of the immediate children of `dir`, largest first.
pub fn children(dir: &Path) -> Vec<Node> {
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    let ents: Vec<_> = rd.flatten().collect();
    let mut v: Vec<Node> = ents.par_iter().filter_map(|e| {
        let md = e.metadata().ok()?;
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        // pseudo filesystems at the root are not disk usage (and /proc is a bottomless pit)
        let pseudo = dir == Path::new("/") && matches!(name.as_str(), "proc" | "sys" | "dev" | "run");
        let bytes = if pseudo { 0 } else if md.is_dir() { walk::usage(&p).bytes } else { md.blocks() * 512 };
        #[cfg(target_os = "macos")]
        let is_dir = md.is_dir() && !crate::mac::package::is(&p); // an app is one thing here too
        #[cfg(not(target_os = "macos"))]
        let is_dir = md.is_dir();
        Some(Node { name, path: p, bytes, is_dir })
    }).collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

/// May this be moved away from here? A quick look at the name and the place; moving it checks everything inside.
/// A whole folder is held to more than a single file, because nobody sees all that is in it.
pub fn may_move(n: &Node) -> Result<(), String> {
    let home = crate::paths::home();
    let rel = n.path.strip_prefix(&home).map_err(|_| "Only things in your home folder can be moved")?;
    let top = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
    let whole = fs::symlink_metadata(&n.path).map_err(|e| e.to_string())?.is_dir();
    if whole || cfg!(target_os = "macos") {
        let apps = if cfg!(target_os = "macos") { "library" } else { "snap" };
        if top == apps || top.starts_with('.') { return Err("This belongs to your apps. Use System Junk or the Uninstaller".into()); }
    }
    if whole && standard().iter().any(|d| d.starts_with(&n.path)) { return Err("This is one of the standard folders. Open it and pick what is inside".into()); }
    if crate::guard::protected(&n.path) { return Err("This is protected".into()); }
    #[cfg(target_os = "macos")]
    crate::mac::left_alone(&n.path, &crate::ignore::now()).map_err(|e| format!("This {e}"))?;
    Ok(())
}

/// Documents, Downloads and the like, under the names this computer uses.
fn standard() -> Vec<PathBuf> {
    let home = crate::paths::home();
    let mut v: Vec<PathBuf> = ["Desktop", "Documents", "Downloads", "Music", "Pictures", "Public", "Templates", "Videos", "Movies", "Applications", "Library", "Sites"].iter().map(|d| home.join(d)).collect();
    v.extend([("DESKTOP", "Desktop"), ("DOCUMENTS", "Documents"), ("DOWNLOAD", "Downloads"), ("MUSIC", "Music"), ("PICTURES", "Pictures"), ("PUBLICSHARE", "Public"), ("TEMPLATES", "Templates"), ("VIDEOS", "Videos")]
        .iter().map(|(k, f)| crate::paths::user_dir(k, f)));
    v
}

/// The full look at a folder before it moves: nothing in it may be open, and none of it may be kept in a cloud, where
/// moving it here removes it everywhere. DocMac has its own, see `mac::vet`.
#[cfg(not(target_os = "macos"))]
pub fn idle(dir: &Path) -> Result<(), String> {
    const SIGNS: &[&str] = &[".dropbox", ".dropbox.cache", ".stfolder", ".megaignore", ".sync", ".tmp.drivedownload", ".seafile-data", ".owncloudsync.log", ".nextcloudsync.log"];
    let sign = |n: &str| { let n = n.to_lowercase(); SIGNS.contains(&n.as_str()) || (n.starts_with(".sync_") && n.contains(".db")) };
    fn any(d: &Path, f: &dyn Fn(&str) -> bool) -> Result<bool, String> {
        for e in fs::read_dir(d).map_err(|e| format!("{}: {e}", d.display()))? {
            let e = e.map_err(|e| e.to_string())?;
            if f(&e.file_name().to_string_lossy()) || (e.file_type().is_ok_and(|t| t.is_dir()) && any(&e.path(), f)?) { return Ok(true); }
        }
        Ok(false)
    }
    // the folder that a sync program looks after can also be one of those above
    let above = dir.ancestors().skip(1).take_while(|a| *a != crate::paths::home() && a.starts_with(crate::paths::home()));
    for a in above { if fs::read_dir(a).is_ok_and(|rd| rd.flatten().any(|e| sign(&e.file_name().to_string_lossy()))) { return Err("belongs to a cloud drive".into()); } }
    if any(dir, &sign)? { return Err("belongs to a cloud drive".into()); }
    let real = fs::canonicalize(dir).map_err(|e| e.to_string())?;
    if !crate::scan::open_paths(|p| p.starts_with(&real)).is_empty() { return Err("is in use".into()); }
    Ok(())
}

/// A circle on the packed canvas: centre relative to the middle of the canvas, and radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle { pub x: f32, pub y: f32, pub r: f32 }

/// Pack one circle per value without overlaps, around a common centre. Areas follow the values, except that
/// very small ones keep a clickable minimum. `values` must be sorted descending; `aspect` is the wanted
/// width / height of the cluster. Returns the circles with the size of the canvas that just holds them.
pub fn pack(values: &[f32], aspect: f32) -> (Vec<Circle>, f32, f32) {
    const GAP: f32 = 0.045;
    const MIN_R: f32 = 0.2;
    let max = values.first().copied().unwrap_or(0.0).max(f32::MIN_POSITIVE);
    let mut out: Vec<Circle> = Vec::with_capacity(values.len());
    let score = |x: f32, y: f32| (x / aspect).powi(2) + y * y;
    for v in values {
        let r = (v / max).max(0.0).sqrt().max(MIN_R);
        let fits = |x: f32, y: f32| out.iter().all(|c| (c.x - x).hypot(c.y - y) >= c.r + r + GAP - 1e-4);
        let mut best: Option<(f32, f32, f32)> = None;
        let mut offer = |x: f32, y: f32| { let s = score(x, y); if best.map_or(true, |b| s < b.0) && fits(x, y) { best = Some((s, x, y)); } };
        match out.len() {
            0 => offer(0.0, 0.0),
            1 => offer(out[0].r + r + GAP, 0.0),
            // touch two placed circles: the two points at the right distance from both centres
            n => for i in 0..n { for j in i + 1..n {
                let (a, b) = (out[i], out[j]);
                let (ra, rb) = (a.r + r + GAP, b.r + r + GAP);
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let d = dx.hypot(dy);
                if d > ra + rb || d < 1e-6 { continue; }
                let t = (ra * ra - rb * rb + d * d) / (2.0 * d);
                let h = (ra * ra - t * t).max(0.0).sqrt();
                let (mx, my) = (a.x + dx * t / d, a.y + dy * t / d);
                offer(mx - dy * h / d, my + dx * h / d);
                offer(mx + dy * h / d, my - dx * h / d);
            } },
        }
        let (_, x, y) = best.unwrap_or((0.0, 0.0, 0.0));
        out.push(Circle { x, y, r });
    }
    let edge = |f: fn(&Circle) -> f32, init: f32, pick: fn(f32, f32) -> f32| out.iter().map(f).fold(init, pick);
    let (x0, x1) = (edge(|c| c.x - c.r, f32::MAX, f32::min), edge(|c| c.x + c.r, f32::MIN, f32::max));
    let (y0, y1) = (edge(|c| c.y - c.r, f32::MAX, f32::min), edge(|c| c.y + c.r, f32::MIN, f32::max));
    if out.is_empty() { return (out, 1.0, 1.0); }
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    for c in &mut out { c.x -= mx; c.y -= my; }
    (out, x1 - x0, y1 - y0)
}

#[derive(Clone, Debug)]
pub struct Big { pub path: PathBuf, pub bytes: u64, pub atime_days: f32, pub mtime_days: f32 }

/// Top-N biggest files under `roots` (bounded min-heap, parallel).
pub fn largest(roots: &[PathBuf], min_bytes: u64, n: usize, now: i64) -> Vec<Big> {
    let heap: Mutex<BinaryHeap<Reverse<(u64, PathBuf, i64, i64)>>> = Mutex::new(BinaryHeap::new());
    let skip = |name: &str| matches!(name, "proc" | "sys" | "dev" | "Trash" | "node_modules")
        // what apps keep for themselves is not a forgotten file
        || (cfg!(target_os = "macos") && (name == "Library" || name.starts_with('.')));
    // what waits in Quarantine is on its way out already
    let held = crate::quarantine::dir();
    for r in roots {
        walk::for_each_file(r, &skip, &|p, md| {
            if p.starts_with(&held) { return; }
            // a folder here is an app or a library, which counts as one file
            let b = if md.is_dir() { walk::usage(p).bytes } else { md.blocks() * 512 };
            if b < min_bytes { return; }
            let mut h = heap.lock().unwrap();
            if h.len() < n { h.push(Reverse((b, p.to_path_buf(), md.atime(), md.mtime()))); }
            else if h.peek().map_or(false, |t| t.0 .0 < b) { h.pop(); h.push(Reverse((b, p.to_path_buf(), md.atime(), md.mtime()))); }
        });
    }
    let mut v: Vec<Big> = heap.into_inner().unwrap().into_iter().map(|Reverse((b, p, a, m))| Big {
        path: p, bytes: b, atime_days: ((now - a).max(0) as f32) / 86400.0, mtime_days: ((now - m).max(0) as f32) / 86400.0 }).collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

pub fn disk(path: &Path) -> (u64, u64) {
    use std::ffi::CString;
    let c = CString::new(path.as_os_str().as_encoded_bytes()).unwrap_or_default();
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) == 0 {
            let total = s.f_blocks as u64 * s.f_frsize as u64;
            let free = s.f_bavail as u64 * s.f_frsize as u64;
            (total, total.saturating_sub(free))
        } else { (0, 0) }
    }
}
