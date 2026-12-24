//! Last line of defence: every deletion path is validated here, in the app AND in the helper.
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const ARTIFACT_NAMES: &[&str] = &[
    "node_modules", "target", "__pycache__", ".venv", "venv", ".gradle", ".tox", ".pytest_cache", ".mypy_cache",
];

fn plain(p: &Path) -> bool {
    p.is_absolute() && p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}

#[cfg(target_os = "macos")]
pub use crate::mac::vet::protected;

#[cfg(not(target_os = "macos"))]
pub fn protected(p: &Path) -> bool {
    let home = crate::paths::home();
    // the home directory, anything that contains it, and anything that contains our own data
    if home.starts_with(p) || crate::paths::app_data().starts_with(p) || crate::paths::app_config().starts_with(p) { return true; }
    for sub in [".config", ".local", ".local/share", ".local/state", ".cache", ".mozilla", ".thunderbird"] {
        if p == home.join(sub) { return true; }
    }
    for sub in [".ssh", ".gnupg", ".password-store", ".local/share/keyrings"] {
        if p.starts_with(home.join(sub)) { return true; }
    }
    const TOP: &[&str] = &["/", "/bin", "/boot", "/dev", "/etc", "/home", "/lib", "/lib32", "/lib64", "/opt",
        "/proc", "/root", "/run", "/sbin", "/srv", "/sys", "/usr", "/var", "/tmp", "/mnt", "/media", "/var/log",
        "/var/lib", "/var/cache", "/var/tmp"];
    TOP.iter().any(|t| p == Path::new(t))
}

fn canon_eq(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) { (Ok(x), Ok(y)) => x == y, _ => false }
}

/// `path` must be a direct child of one of `roots` (user rules).
pub fn validate_child(path: &Path, roots: &[PathBuf]) -> Result<(), String> {
    if !plain(path) { return Err("abnormal path".into()); }
    if protected(path) { return Err("protected path".into()); }
    let parent = path.parent().ok_or("no parent")?;
    for r in roots {
        if parent == r.as_path() && canon_eq(parent, r) { return Ok(()); }
    }
    Err("outside allowed roots".into())
}

/// `path` must be strictly below one of `roots`, at any depth (helper / logs).
pub fn validate_under(path: &Path, roots: &[PathBuf]) -> Result<(), String> {
    if !plain(path) { return Err("abnormal path".into()); }
    if protected(path) { return Err("protected path".into()); }
    let parent = path.parent().ok_or("no parent")?;
    let cp = fs::canonicalize(parent).map_err(|e| e.to_string())?;
    for r in roots {
        if path.starts_with(r) && path != r {
            if let Ok(cr) = fs::canonicalize(r) { if cp.starts_with(&cr) { return Ok(()); } }
        }
    }
    Err("outside allowed roots".into())
}

/// Build artifacts: known directory name, somewhere under `base`.
pub fn validate_artifact(path: &Path, base: &Path) -> Result<(), String> {
    let name = path.file_name().and_then(|n| n.to_str()).ok_or("invalid name")?;
    if !ARTIFACT_NAMES.contains(&name) { return Err("not a build artifact".into()); }
    validate_under(path, &[base.to_path_buf()])
}

pub fn system_roots() -> Vec<PathBuf> { crate::proto::SYSTEM_ROOTS.iter().map(PathBuf::from).collect() }

/// Refuse a path that is a mount point or has one below it: deleting it would empty the mounted
/// filesystem (an sshfs share, a bind mount, a phone) instead of freeing space here.
pub fn no_mounts(path: &Path) -> Result<(), String> {
    let real = match (path.parent().map(fs::canonicalize), path.file_name()) { (Some(Ok(p)), Some(n)) => p.join(n), _ => path.to_path_buf() };
    if mounts()?.iter().any(|m| m.starts_with(&real)) { return Err("contains a mounted filesystem".into()); }
    Ok(())
}

#[cfg(target_os = "macos")]
fn mounts() -> Result<Vec<PathBuf>, String> { crate::mac::sys::mounts().ok_or("cannot tell which disks are connected".into()) }
#[cfg(not(target_os = "macos"))]
fn mounts() -> Result<Vec<PathBuf>, String> {
    let table = fs::read("/proc/self/mountinfo").map_err(|e| format!("mount table: {e}"))?;
    Ok(table.split(|b| *b == b'\n').filter_map(|l| l.split(|b| *b == b' ').nth(4)).map(|m| PathBuf::from(unescape(m))).collect())
}

/// mountinfo writes space, tab, newline and backslash as a backslash and three octal digits.
#[cfg(not(target_os = "macos"))]
fn unescape(b: &[u8]) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let code = if b[i] == b'\\' { b.get(i + 1..i + 4).and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| u8::from_str_radix(d, 8).ok()) } else { None };
        match code { Some(c) => { out.push(c); i += 4; } None => { out.push(b[i]); i += 1; } }
    }
    std::ffi::OsString::from_vec(out)
}

/// Remove a path without following symlinks.
pub fn remove(path: &Path) -> std::io::Result<()> {
    // DocMac's own data is protected too, except what is waiting in Quarantine
    #[cfg(target_os = "macos")]
    if protected(path) && !path.parent().is_some_and(|p| p.starts_with(crate::quarantine::dir()) || (crate::paths::uid() == 0 && p.starts_with(crate::quarantine::Store::Locked.dir()))) { return Err(std::io::Error::other("protected")); }
    let md = fs::symlink_metadata(path)?;
    if md.is_dir() {
        no_mounts(path).map_err(std::io::Error::other)?;
        // make sure read-only dirs do not block removal
        fn fix(p: &Path) {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    if let Ok(m) = e.metadata() { if m.is_dir() { let _ = fs::set_permissions(e.path(), fs::Permissions::from_mode(0o700)); fix(&e.path()); } }
                }
            }
        }
        if let Err(e) = fs::remove_dir_all(path) {
            // permissions never stop root, and chmod follows symlinks, so the helper must not try this
            if crate::paths::uid() == 0 { return Err(e); }
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
            fix(path);
            fs::remove_dir_all(path)?;
        }
        Ok(())
    } else {
        fs::remove_file(path)
    }
}
