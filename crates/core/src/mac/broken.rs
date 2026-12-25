//! What cannot work any more: a background item whose program is gone, and settings that nobody can read.
use super::service::{self, Service};
use super::cloud;
use crate::paths::home;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Is there nothing at `p`? Only for places where "not there" is certain: not on a disk that may be unplugged, not in the
/// cloud, and not behind a folder that DocMac may not look into.
fn missing(p: &Path) -> bool {
    if !p.is_absolute() || !p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_))) { return false; }
    if !["/Applications", "/Library", "/Users", "/usr/local", "/opt"].iter().any(|r| p.starts_with(r)) && !p.starts_with(home()) { return false; }
    let low = p.to_string_lossy().to_lowercase();
    if low.contains("/library/cloudstorage/") || low.contains("/library/mobile documents/") || (p.starts_with("/Users") && p.components().any(|c| cloud::provider_name(&c.as_os_str().to_string_lossy()))) { return false; }
    // the folder that is still there. One on another disk, in the cloud, or that cannot be opened says nothing
    let Some((dir, Ok(d))) = p.ancestors().skip(1).map(|a| (a, std::fs::metadata(a))).find(|(_, m)| !m.as_ref().is_err_and(|e| e.kind() == ErrorKind::NotFound)) else { return false };
    if cloud::holds(dir, &cloud::known()) { return false; }
    let Ok(top) = std::fs::metadata(home()) else { return false };
    d.dev() == top.dev() && matches!(std::fs::metadata(p), Err(e) if e.kind() == ErrorKind::NotFound)
}

/// Does it start a program that is no longer on this Mac?
pub fn starts_nothing(s: &Service) -> bool {
    !s.label.starts_with("com.apple.") && s.program.as_ref().is_some_and(|p| missing(p))
}

/// The files in `dir` that start nothing.
pub fn services(dir: &Path) -> Vec<PathBuf> { service::list(dir).into_iter().filter(starts_nothing).map(|s| s.file).collect() }
pub fn agents() -> Vec<PathBuf> { services(&service::own()) }

/// Settings that can be read as a file, but that say nothing: not to DocMac, and not to macOS either.
pub fn unreadable(p: &Path) -> bool {
    let Ok(b) = std::fs::read(p) else { return false };
    if plist::Value::from_reader(std::io::Cursor::new(&b)).is_ok() { return false; }
    // 1 is its answer for a bad file, anything else means that it did not look
    Command::new("/usr/bin/plutil").arg("-lint").arg("-s").arg("--").arg(p).output().is_ok_and(|o| o.status.code() == Some(1))
}
pub fn prefs() -> Vec<PathBuf> {
    std::fs::read_dir(home().join("Library/Preferences")).into_iter().flatten().flatten().filter(|e| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        n.ends_with(".plist") && !n.starts_with('.') && !super::rules::apple(&n) && !OF_MACOS.contains(&n.as_str()) && e.metadata().is_ok_and(|m| m.is_file() && m.len() < 64 << 20)
    }).map(|e| e.path()).filter(|p| unreadable(p)).collect()
}
/// Settings of macOS that do not say so in their name.
const OF_MACOS: &[&str] = &["loginwindow.plist", "pbs.plist", "mobilemeaccounts.plist", "systemuiserver.plist", "diagnostics_agent.plist", "sharedfilelistd.plist", "contextstoreagent.plist", "familycircled.plist",
    "knowledge-agent.plist", "siriknowledged.plist", "mbproximityhelper.plist", "nsurlsessiond.plist", "ampdevicediscoveryagent.plist", "ampdevicesagent.plist", "amplibraryagent.plist"];

/// Is it still broken? Asked again right before it moves.
pub fn still(rule: &str, p: &Path) -> bool {
    match rule { "broken-login" => service::read(p).is_some_and(|s| starts_nothing(&s)), "broken-prefs" => unreadable(p), _ => true }
}
