//! Your own Trash on other disks. It cannot go to Quarantine, because that is on the startup disk, so it is never picked
//! for you, and it is gone for good once you empty it.
use super::live::Live;
use super::{sys, vet};
use crate::paths;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// `/Volumes/<disk>`, and nothing deeper.
fn disk(p: &Path) -> bool { p.strip_prefix("/Volumes").is_ok_and(|r| r.components().count() == 1 && r.components().all(|c| matches!(c, Component::Normal(_)))) }

/// The Trash on `at`, when that is a disk that is plugged in here, that can be written, and that is no backup of Time Machine.
fn trash(d: &sys::Disk) -> Option<PathBuf> {
    // a drive in the cloud can say that it is local, but it does not come from a device
    if !d.local || d.read_only || !disk(&d.at) || !d.from.starts_with("/dev/") || d.from.contains("TimeMachine") || ["Backups.backupdb", "backup_manifest.plist"].iter().any(|f| d.at.join(f).exists()) { return None; }
    Some(d.at.join(".Trashes").join(paths::uid().to_string()))
}
/// Is another disk plugged in? This needs no permission.
pub fn any() -> bool { sys::disks().is_some_and(|v| v.iter().any(|d| d.local && !d.read_only && disk(&d.at))) }
pub fn roots() -> Vec<PathBuf> { sys::disks().unwrap_or_default().iter().filter_map(trash).filter(|t| std::fs::symlink_metadata(t).is_ok_and(|m| m.is_dir())).collect() }

/// What lies in those.
pub fn thrown_away() -> Vec<PathBuf> {
    roots().iter().filter_map(|t| std::fs::read_dir(t).ok()).flatten().flatten().filter(|e| e.file_name() != OsStr::new(".DS_Store")).map(|e| e.path()).filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_symlink())).collect()
}

/// Everything has to be as it was when the list was made: the same disk, no links on the way, and nothing that is open.
pub fn check(p: &Path, live: &Live) -> Result<vet::Newest, String> {
    if !p.is_absolute() || !p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_))) { return Err("abnormal path".into()); }
    let dir = p.parent().ok_or("no parent folder")?;
    if !roots().iter().any(|t| t == dir) { return Err("is not in your Trash on another disk".into()); }
    if std::fs::canonicalize(dir).map_err(|e| e.to_string())? != dir { return Err("leads through a link".into()); }
    vet::thrown_away(p, live)
}

/// Delete it for good. `check` comes first.
pub fn remove(p: &Path) -> Result<(), String> {
    crate::guard::no_mounts(p)?;
    let md = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    // this never follows a link
    if md.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_plain_disks() {
        let d = |at: &str| sys::Disk { at: at.into(), from: "/dev/disk4s1".into(), local: true, read_only: false };
        let uid = paths::uid();
        assert_eq!(trash(&d("/Volumes/USB")), Some(format!("/Volumes/USB/.Trashes/{uid}").into()));
        for at in ["/", "/Volumes", "/System/Volumes/Data", "/Volumes/a/b", "/Users/x"] { assert_eq!(trash(&d(at)), None, "{at}"); }
        assert_eq!(trash(&sys::Disk { local: false, ..d("/Volumes/NAS") }), None);
        assert_eq!(trash(&sys::Disk { from: "drive@cloud".into(), ..d("/Volumes/Drive") }), None);
        assert_eq!(trash(&sys::Disk { read_only: true, ..d("/Volumes/CD") }), None);
        assert_eq!(trash(&sys::Disk { from: "com.apple.TimeMachine.2026-01-01.backup@/dev/disk5s2".into(), ..d("/Volumes/T") }), None);
    }
}
