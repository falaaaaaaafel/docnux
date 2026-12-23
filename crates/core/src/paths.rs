use std::path::PathBuf;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/root"))
}
fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() && PathBuf::from(&v).is_absolute() => PathBuf::from(v),
        _ => home().join(fallback),
    }
}
pub fn cache() -> PathBuf { xdg("XDG_CACHE_HOME", ".cache") }
pub fn data() -> PathBuf { xdg("XDG_DATA_HOME", ".local/share") }
pub fn config() -> PathBuf { xdg("XDG_CONFIG_HOME", ".config") }
pub fn app_data() -> PathBuf { data().join("docnux") }
pub fn app_config() -> PathBuf { config().join("docnux") }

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

/// XDG user dir (localized names); `key` like "DOWNLOAD". Falls back to ~/`fallback`.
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
