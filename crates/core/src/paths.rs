use std::path::PathBuf;

pub fn home() -> PathBuf {
    match std::env::var_os("HOME").map(PathBuf::from) {
        Some(h) if h.is_absolute() => h,
        // a home folder that is not there offers nothing, instead of someone else's files
        _ => PathBuf::from(if cfg!(target_os = "macos") { "/var/empty" } else { "/root" }),
    }
}
/// An XDG variable that is relative, or that points at the home directory itself or above it, is ignored:
/// treating a whole home directory as "the cache" would offer all of it for deletion.
#[cfg(not(target_os = "macos"))]
fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if PathBuf::from(&v).is_absolute() && !home().starts_with(&v) => PathBuf::from(v),
        _ => home().join(fallback),
    }
}
#[cfg(not(target_os = "macos"))]
mod base {
    use super::*;
    pub fn cache() -> PathBuf { xdg("XDG_CACHE_HOME", ".cache") }
    pub fn data() -> PathBuf { xdg("XDG_DATA_HOME", ".local/share") }
    pub fn config() -> PathBuf { xdg("XDG_CONFIG_HOME", ".config") }
    pub fn app_data() -> PathBuf { data().join("docnux") }
    pub fn app_config() -> PathBuf { config().join("docnux") }
    pub fn app_cache() -> PathBuf { cache().join("docnux") }
}
#[cfg(target_os = "macos")]
mod base {
    use super::*;
    pub fn cache() -> PathBuf { home().join("Library/Caches") }
    pub fn data() -> PathBuf { home().join("Library/Application Support") }
    pub fn config() -> PathBuf { data() }
    pub fn app_data() -> PathBuf { data().join("DocMac") }
    pub fn app_config() -> PathBuf { app_data() }
    pub fn app_cache() -> PathBuf { cache().join(crate::BUNDLE_ID) }
}
pub use base::*;

/// Write a file so that a crash or a full disk leaves the previous version intact.
pub fn write_atomic(p: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = p.with_extension("tmp");
    let r = std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, p));
    if r.is_err() { let _ = std::fs::remove_file(&tmp); }
    r
}

/// Docnux used to be called CleanMyLinux. Carry settings, history and (most importantly) quarantined
/// files over to the new location. Never overwrites: if the new directory exists, the old one is left alone.
pub fn migrate_legacy() {
    move_dir(&config().join("cleanmylinux"), &app_config());
    move_dir(&data().join("cleanmylinux"), &app_data());
}
pub fn move_dir(old: &std::path::Path, new: &std::path::Path) -> bool {
    if !old.is_dir() || new.exists() { return false; }
    if let Some(p) = new.parent() { let _ = std::fs::create_dir_all(p); }
    std::fs::rename(old, new).is_ok()
}
pub fn uid() -> u32 { unsafe { libc::geteuid() } }

/// Finder shows these folders with translated names, but on disk they are always called the same.
#[cfg(target_os = "macos")]
pub fn user_dir(key: &str, fallback: &str) -> PathBuf { home().join(if key == "VIDEOS" { "Movies" } else { fallback }) }

/// XDG user dir (localized names); `key` like "DOWNLOAD". Falls back to ~/`fallback`.
#[cfg(not(target_os = "macos"))]
pub fn user_dir(key: &str, fallback: &str) -> PathBuf {
    let h = home();
    let want = format!("XDG_{key}_DIR=");
    let found = std::fs::read_to_string(config().join("user-dirs.dirs")).ok().and_then(|t| {
        t.lines().find_map(|l| {
            let v = l.trim().strip_prefix(&want)?.trim().trim_matches('"');
            let v = v.strip_prefix("$HOME").map(|r| format!("{}{}", h.display(), r)).unwrap_or_else(|| v.to_string());
            let p = PathBuf::from(v);
            (p.is_absolute() && p != h).then_some(p)
        })
    });
    found.unwrap_or_else(|| h.join(fallback))
}
