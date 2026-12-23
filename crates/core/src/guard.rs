//! Last line of defence: every deletion path is validated here, in the app AND in the helper.
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const ARTIFACT_NAMES: &[&str] = &[
    "node_modules", "target", "__pycache__", ".venv", "venv", ".gradle", ".tox", ".pytest_cache", ".mypy_cache",
];

fn plain(p: &Path) -> bool {
    p.is_absolute() && p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}

pub fn protected(p: &Path) -> bool {
    let home = crate::paths::home();
    if p == home { return true; }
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

/// Remove a path without following symlinks. Returns bytes freed (best effort).
pub fn remove(path: &Path) -> std::io::Result<()> {
    let md = fs::symlink_metadata(path)?;
    if md.is_dir() {
        // make sure read-only dirs do not block removal
        fn fix(p: &Path) {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    if let Ok(m) = e.metadata() { if m.is_dir() { let _ = fs::set_permissions(e.path(), fs::Permissions::from_mode(0o700)); fix(&e.path()); } }
                }
            }
        }
        if fs::remove_dir_all(path).is_err() {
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
