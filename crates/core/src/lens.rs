//! Space Lens (squarified treemap) + large/old file finder.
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
        Some(Node { name, path: p, bytes, is_dir: md.is_dir() })
    }).collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

#[derive(Clone, Copy, Debug)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

fn worst(row: &[f32], side: f32) -> f32 {
    let s: f32 = row.iter().sum();
    let (mx, mn) = (row.iter().cloned().fold(0.0, f32::max), row.iter().cloned().fold(f32::MAX, f32::min));
    let s2 = s * s; let w2 = side * side;
    (w2 * mx / s2).max(s2 / (w2 * mn))
}

/// Squarified treemap (Bruls et al.). `values` must be sorted descending. Returns one Rect per value.
pub fn squarify(values: &[f32], area: Rect) -> Vec<Rect> {
    let total: f32 = values.iter().sum();
    let mut out = Vec::with_capacity(values.len());
    if total <= 0.0 { return vec![Rect { x: area.x, y: area.y, w: 0.0, h: 0.0 }; values.len()]; }
    let scale = area.w * area.h / total;
    let areas: Vec<f32> = values.iter().map(|v| v * scale).collect();
    let mut r = area;
    let mut i = 0;
    while i < areas.len() {
        let side = r.w.min(r.h);
        let mut row = vec![areas[i]];
        let mut j = i + 1;
        while j < areas.len() {
            let mut next = row.clone(); next.push(areas[j]);
            if worst(&next, side) <= worst(&row, side) { row = next; j += 1; } else { break; }
        }
        let s: f32 = row.iter().sum();
        if r.w >= r.h {
            let cw = s / r.h; let mut y = r.y;
            for a in &row { let h = a / cw; out.push(Rect { x: r.x, y, w: cw, h }); y += h; }
            r.x += cw; r.w -= cw;
        } else {
            let ch = s / r.w; let mut x = r.x;
            for a in &row { let w = a / ch; out.push(Rect { x, y: r.y, w, h: ch }); x += w; }
            r.y += ch; r.h -= ch;
        }
        i = j;
    }
    out
}

#[derive(Clone, Debug)]
pub struct Big { pub path: PathBuf, pub bytes: u64, pub atime_days: f32, pub mtime_days: f32 }

/// Top-N biggest files under `roots` (bounded min-heap, parallel).
pub fn largest(roots: &[PathBuf], min_bytes: u64, n: usize, now: i64) -> Vec<Big> {
    let heap: Mutex<BinaryHeap<Reverse<(u64, PathBuf, i64, i64)>>> = Mutex::new(BinaryHeap::new());
    let skip = |name: &str| matches!(name, "proc" | "sys" | "dev" | "Trash" | "node_modules") ;
    for r in roots {
        walk::for_each_file(r, &skip, &|p, md| {
            let b = md.blocks() * 512;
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
