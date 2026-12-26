//! Folders that live in the cloud: iCloud Drive, and the folders of Dropbox, Google Drive, OneDrive and others. A file
//! deleted there is deleted on every other device too, so DocMac never touches them and never reads what is inside.
//!
//! No single sign is reliable (the links in iCloud Drive that stand for Desktop and Documents are sometimes missing), so
//! any one of them is enough.
use super::sys;
use crate::paths::home;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Attributes that iCloud and File Provider leave on the folders they look after.
const MARKS: &[&str] = &["com.apple.file-provider", "com.apple.fileprovider", "com.apple.icloud", "com.apple.clouddocs", "com.dropbox", "com.google.drivefs", "com.microsoft.onedrive"];

/// Folders that sync programs make, in lower case. The name may go on after it, as in
/// "OneDrive - Contoso" or "Dropbox (Personal)".
const PROVIDERS: &[&str] = &["dropbox", "google drive", "googledrive", "my drive", "onedrive", "icloud", "box sync", "box-box", "pcloud", "mega", "megasync", "nextcloud", "owncloud", "proton drive",
    "protondrive", "creative cloud files", "kdrive", "seafile", "tresorit", "synologydrive", "synology drive", "yandex.disk", "koofr", "sync.com", "filen", "resilio sync", "idrive", "sugarsync", "mountain duck"];

/// Files and folders that sync programs leave in what they look after, wherever that is. Lower case.
const SIGNS: &[&str] = &[".dropbox", ".stfolder", ".megaignore", ".sync", ".tmp.drivedownload", ".tmp.driveupload", ".synologyworkingdirectory", ".seafile-data", ".owncloudsync.log", ".nextcloudsync.log"];

/// Is this the name of something only a sync program makes?
pub fn sign(name: &OsStr) -> bool {
    let n = name.to_string_lossy().to_lowercase();
    SIGNS.contains(&n.as_str()) || n.starts_with(".stfolder") || ((n.starts_with(".sync_") || n.starts_with("._sync_")) && n.contains(".db"))
}

/// Does the folder hold such a sign? Dropbox keeps its settings in ~/.dropbox, so the home folder itself does not count.
fn signed(dir: &Path) -> bool {
    match std::fs::read_dir(dir) { Ok(rd) => rd.into_iter().any(|e| e.map_or(true, |e| sign(&e.file_name()))), Err(_) => true }
}

/// Is this the name of a sync folder? Some are also plain words, and those only count directly below the home folder.
pub fn named(dir: &Path) -> bool { dir.file_name().is_some_and(|n| provider(&n.to_string_lossy().to_lowercase())) }
pub(super) fn provider_name(n: &str) -> bool { let n = n.to_lowercase(); n == "box" || n == "sync" || provider(&n) }
fn provider(n: &str) -> bool {
    PROVIDERS.iter().any(|p| n.strip_prefix(p).is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric())))
}

/// Is this folder marked by a sync program? A folder that does not answer counts as marked.
pub fn marked(dir: &Path) -> bool {
    match sys::xattrs(dir) { Some(v) => v.iter().any(|x| MARKS.iter().any(|m| x.starts_with(m))), None => true }
}

/// Is Desktop or Documents kept in iCloud Drive?
fn in_icloud(name: &str) -> bool {
    let h = home();
    let finder = h.join("Library/Preferences/com.apple.finder.plist");
    let on = match std::fs::symlink_metadata(&finder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
        Ok(_) => match super::plist(&finder) {
            // Finder's settings are there but cannot be read: assume the worst
            None => true,
            Some(d) => [format!("FXICloudDrive{name}"), "FXICloudDriveDesktop".into()].iter().any(|k| match d.get(k) {
                Some(v) => v.as_boolean().unwrap_or(false) || v.as_unsigned_integer().unwrap_or(0) != 0 || v.as_string().is_some_and(|s| s == "1"),
                None => false,
            }),
        },
    };
    on || std::fs::symlink_metadata(h.join("Library/Mobile Documents/com~apple~CloudDocs").join(name)).is_ok()
}

/// Every folder that belongs to a cloud, from what can be seen without opening any of them. They need not exist.
pub fn roots() -> Vec<PathBuf> {
    let h = home();
    let mut v: Vec<PathBuf> = ["Library/Mobile Documents", "Library/CloudStorage", "Library/Application Support/CloudDocs", "Library/Application Support/FileProvider"].iter().map(|s| h.join(s)).collect();
    for n in ["Desktop", "Documents"] { if in_icloud(n) { v.push(h.join(n)); } }
    for e in std::fs::read_dir(&h).into_iter().flatten().flatten() {
        let Ok(md) = e.metadata() else { continue };
        if md.is_file() { continue; }
        if provider_name(&e.file_name().to_string_lossy()) || (md.is_dir() && (sys::dataless(&md) || marked(&e.path()))) { v.push(e.path()); }
    }
    // Dropbox writes down where its folder is
    if let Some(serde_json::Value::Object(all)) = std::fs::read_to_string(h.join(".dropbox/info.json")).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        v.extend(all.values().filter_map(|a| a["path"].as_str()).map(PathBuf::from).filter(|p| *p != h));
    }
    // a folder can be a link into a cloud folder, and the other way round
    let real: Vec<PathBuf> = v.iter().filter_map(|p| std::fs::canonicalize(p).ok()).collect();
    v.extend(real);
    v.sort();
    v.dedup();
    v
}

static LAST: Mutex<Option<(Instant, PathBuf, Arc<Vec<PathBuf>>)>> = Mutex::new(None);

/// Look again. Every scan starts with this.
pub fn refresh() -> Arc<Vec<PathBuf>> {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    known()
}

/// `roots`, remembered for a few seconds: a walk through the home folder asks at every folder.
pub fn known() -> Arc<Vec<PathBuf>> {
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let h = home();
    match &*l {
        Some((t, of, v)) if t.elapsed() < Duration::from_secs(5) && *of == h => v.clone(),
        _ => { let v = Arc::new(roots()); *l = Some((Instant::now(), h, v.clone())); v }
    }
}

/// Is `p` in the cloud? Looks at the path as written, at where it really is, and at every folder on the way.
pub fn holds(p: &Path, roots: &[PathBuf]) -> bool {
    let Some(parent) = p.parent() else { return true };
    let (Ok(rh), Ok(rp)) = (std::fs::canonicalize(home()), std::fs::canonicalize(parent)) else { return true };
    let real = match p.file_name() { Some(n) => rp.join(n), None => return true };
    if roots.iter().any(|r| p.starts_with(r) || real.starts_with(r)) { return true; }
    // names and signs mean nothing in Library, where every sync program also keeps its settings and caches
    let own = real.strip_prefix(&rh).ok().and_then(|r| r.components().next()).is_some_and(|c| { let c = c.as_os_str().to_string_lossy().to_lowercase(); c != "library" && !c.starts_with('.') });
    real.ancestors().take_while(|a| a.starts_with(&rh) && *a != rh).any(|a| match std::fs::symlink_metadata(a) {
        Ok(md) => sys::dataless(&md) || (!md.file_type().is_symlink() && marked(a)) || (own && md.is_dir() && (named(a) || signed(a))),
        Err(_) => true,
    })
}
