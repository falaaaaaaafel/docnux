//! Notices when an app leaves Applications without DocMac, mostly because it was dragged to the Trash, and looks for
//! what it left behind. Nothing is touched here.
use super::family::{self, Who};
use super::{live, offered};
use crate::apps::{self, App, Kind};
use crate::uninstall::{By, Part};
use crate::{fmt, ignore, scan};
use rayon::prelude::*;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// An update takes the old app away before it puts the new one there.
const WAIT: i64 = 60;
/// DocMac removed something itself, and has asked about the rest already.
static OWN: AtomicBool = AtomicBool::new(false);
pub fn ours() { OWN.store(true, Ordering::Relaxed); }

/// Which apps are there, and which of them have gone missing since when.
#[derive(Default)]
pub struct Watch { seen: HashMap<PathBuf, Who>, missing: Vec<(Who, i64)>, stamp: Vec<(PathBuf, i64, i64)>,
    /// Apps that do not say yet what they are, because they are still being copied.
    half: Vec<PathBuf> }

/// When something was put into, or taken out of, the folders that hold apps.
fn stamp(dirs: &[PathBuf]) -> Vec<(PathBuf, i64, i64)> {
    let time = |p: &Path| std::fs::metadata(p).ok().map(|m| (p.to_path_buf(), m.mtime(), m.mtime_nsec()));
    let below = |d: &PathBuf| std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && Path::new(&e.file_name()).extension().is_none()).map(|e| e.path()).collect::<Vec<_>>();
    let mut v: Vec<_> = dirs.iter().flat_map(|d| std::iter::once(d.clone()).chain(below(d))).filter_map(|p| time(&p)).collect();
    v.sort();
    v
}

impl Watch {
    /// Look again. Gives back each app that is gone for good, with the files that are certainly its own.
    pub fn look(&mut self) -> Vec<(App, Vec<Part>)> { let dirs = apps::dirs(); self.look_in(&dirs, fmt::now(), &|id| elsewhere(id, &apps::find(&dirs))) }
    /// The same, with the folders, the clock and the search as parameters for tests. The search says `None` when it
    /// cannot tell.
    pub fn look_in(&mut self, dirs: &[PathBuf], now: i64, elsewhere: &dyn Fn(&str) -> Option<bool>) -> Vec<(App, Vec<Part>)> {
        if OWN.swap(false, Ordering::Relaxed) { *self = Watch::default(); }
        let stamp = stamp(dirs);
        if stamp == self.stamp && self.missing.is_empty() && self.half.is_empty() { return vec![]; }
        let first = self.stamp.is_empty();
        self.stamp = stamp;
        let here = apps::find(dirs);
        // a folder that cannot be read says nothing
        if here.is_empty() && !dirs.iter().any(|d| std::fs::read_dir(d).is_ok()) { return vec![]; }
        let new: Vec<(PathBuf, Who)> = here.par_iter().filter(|p| !self.seen.contains_key(*p)).map(|p| (p.clone(), family::who(p))).collect();
        let (whole, half): (Vec<_>, Vec<_>) = new.into_iter().partition(|(_, w)| !w.id.is_empty());
        self.seen.extend(whole);
        self.half = half.into_iter().map(|(p, _)| p).collect();
        let left: Vec<PathBuf> = self.seen.keys().filter(|p| !here.contains(p)).cloned().collect();
        for p in left { if let Some(w) = self.seen.remove(&p) { if !first && family::usable(&w.id) && w.id != crate::BUNDLE_ID { self.missing.push((w, now)); } } }
        // it came back, or it was moved to another folder or renamed
        let seen = &self.seen;
        self.missing.retain(|(w, _)| !seen.values().any(|s| s.id.eq_ignore_ascii_case(&w.id)));
        let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.missing).into_iter().partition(|(_, t)| now - t >= WAIT);
        self.missing = wait;
        if due.is_empty() { return vec![]; }
        let Some(running) = live::running() else { self.missing.extend(due); return vec![] };
        let rest: Vec<Who> = self.seen.values().cloned().collect();
        let left_alone = ignore::now();
        let mut out = vec![];
        for (w, t) in due {
            // it goes on running from the Trash until it is quit
            if running.iter().any(|r| family::below(r, &w.id)) { self.missing.push((w, t)); continue; }
            if left_alone.app(&w.id) { continue; }
            // this may be the app, on its way back
            if self.half.iter().any(|p| p.file_name() == w.path.file_name()) { self.missing.push((w, t)); continue; }
            match elsewhere(&w.id) { Some(false) => {}, Some(true) => continue, None => { self.missing.push((w, now)); continue; } }
            // what an installer spread over the disk needs the app itself to prove that it is of it
            let parts: Vec<Part> = family::parts(&w, &rest).into_iter().filter(|p| p.on && p.by != By::Installer && offered(&p.path)).collect();
            if parts.is_empty() { continue; }
            let name = w.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let desc = format!("{} · not in Applications any more", match parts.len() { 1 => "1 item".into(), n => format!("{n} items") });
            out.push((App { name, id: w.id.clone(), kind: Kind::Gone, bytes: parts.iter().map(|p| p.bytes).sum(), desc, path: PathBuf::new(), bundle: w.id, used: now, idle: false, maker: String::new(), store: false }, parts));
        }
        out
    }
}

/// Is there another copy on this Mac? Spotlight has to know the apps that are certainly `here` before its no counts:
/// it knows little while it makes its list anew, and nothing when it is off.
fn elsewhere(id: &str, here: &[PathBuf]) -> Option<bool> {
    if copy(id) { return Some(true); }
    let all = scan::run_cmd("/usr/bin/mdfind", &["kMDItemContentType == 'com.apple.application-bundle'"])?;
    let all: std::collections::HashSet<&Path> = all.lines().map(Path::new).collect();
    let known = here.iter().filter(|p| all.contains(p.as_path())).count();
    (known > 0 && known * 10 >= here.len() * 9).then_some(false)
}
/// Does Spotlight know an app with this identifier that is not in a Trash?
pub fn copy(id: &str) -> bool {
    if !family::usable(id) || id.contains('\'') { return false; }
    let q = format!("kMDItemCFBundleIdentifier == '{id}'c");
    scan::run_cmd("/usr/bin/mdfind", &[&q]).unwrap_or_default().lines().map(Path::new).any(|p| !p.components().any(|c| c.as_os_str() == ".Trash" || c.as_os_str() == ".Trashes") && p.exists())
}
