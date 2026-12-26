//! Smart media/downloads cleaner: old screenshots, stale downloads, leftover installers & archives.
use crate::{paths, walk};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind { Screenshot, Installer, OldDownload }

impl Kind { pub fn label(self) -> &'static str { match self { Kind::Screenshot => "Old screenshots", Kind::Installer => "Installers & archives", Kind::OldDownload => "Old downloads" } } }

#[derive(Clone, Debug)]
pub struct Item { pub path: PathBuf, pub bytes: u64, pub age_days: f32, pub kind: Kind }

const INSTALLER_EXT: &[&str] = &["appimage", "deb", "rpm", "iso", "exe", "msi", "dmg", "run", "zip", "7z", "rar", "tar", "tgz", "gz", "xz", "zst", "pkg", "apk",
    #[cfg(target_os = "macos")] "mpkg", #[cfg(target_os = "macos")] "xip", #[cfg(target_os = "macos")] "ipsw"];

fn is_screenshot(name: &str) -> bool {
    let n = name.to_lowercase();
    ["screenshot", "screen shot", "cuplikan layar", "tangkapan layar", "screencast", "scrnshot", "grim-"].iter().any(|m| n.contains(m))
        && ["png", "jpg", "jpeg", "webp", "mp4", "webm", "mkv"].iter().any(|e| n.ends_with(e))
        || (cfg!(target_os = "macos") && n.ends_with(".mov") && ["screen recording", "rekaman layar"].iter().any(|m| n.contains(m)))
}

pub fn scan(screenshot_days: f32, installer_days: f32, download_days: f32) -> Vec<Item> {
    let home = paths::home();
    let now = crate::fmt::now();
    let mut out: Vec<Item> = vec![];
    let dl = paths::user_dir("DOWNLOAD", "Downloads");
    let pics = paths::user_dir("PICTURES", "Pictures");
    #[cfg(target_os = "macos")]
    let clouds = crate::mac::cloud::roots();
    #[cfg(target_os = "macos")]
    let here = |p: &PathBuf| p.is_dir() && !crate::mac::cloud::holds(p, &clouds);
    #[cfg(not(target_os = "macos"))]
    let here = |p: &PathBuf| p.is_dir();
    let dl_dirs: Vec<PathBuf> = vec![dl].into_iter().filter(here).collect();
    let shot_dirs: Vec<PathBuf> = [pics.join("Screenshots"), pics.clone(), home.join("Screenshots"), paths::user_dir("VIDEOS", "Videos"), paths::user_dir("DESKTOP", "Desktop")].into_iter().filter(here).collect();
    let mut seen = std::collections::HashSet::new();
    let mut push = |out: &mut Vec<Item>, path: PathBuf, kind: Kind, min_age: f32| {
        if !seen.insert(path.clone()) { return; }
        #[cfg(target_os = "macos")]
        if !crate::mac::offered(&path) || std::fs::symlink_metadata(&path).map_or(true, |m| m.file_type().is_symlink() || crate::mac::sys::dataless(&m)) || crate::mac::cloud::marked(&path) { return; }
        let u = walk::usage(&path);
        let age = u.age_days(now);
        if age >= min_age && u.bytes > 0 { out.push(Item { path, bytes: u.bytes, age_days: age, kind }); }
    };
    for d in &shot_dirs {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if e.file_type().map(|t| t.is_file()).unwrap_or(false) && is_screenshot(&name) { push(&mut out, e.path(), Kind::Screenshot, screenshot_days); }
            }
        }
    }
    for d in dl_dirs.iter().chain(std::iter::once(&paths::user_dir("DESKTOP", "Desktop")).filter(|p| here(p))) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name.ends_with(".part") || name.ends_with(".crdownload") || (cfg!(target_os = "macos") && name.ends_with(".download")) { continue; }
                let ext = name.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).unwrap_or_default();
                let is_file = e.file_type().map(|t| t.is_file()).unwrap_or(false);
                if is_file && INSTALLER_EXT.contains(&ext.as_str()) { push(&mut out, e.path(), Kind::Installer, installer_days); }
                else if dl_dirs.contains(d) { push(&mut out, e.path(), Kind::OldDownload, download_days); }
            }
        }
    }
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    out
}
