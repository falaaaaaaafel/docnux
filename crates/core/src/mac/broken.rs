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
    // The folder that is still there. One on another disk, in the cloud, or that cannot be opened says nothing. Neither
    // does a link that leads nowhere right now: its disk may be unplugged
    let Some((dir, Ok(_))) = p.ancestors().map(|a| (a, std::fs::symlink_metadata(a))).find(|(_, m)| !m.as_ref().is_err_and(|e| e.kind() == ErrorKind::NotFound)) else { return false };
    if dir == p || cloud::holds(dir, &cloud::known()) { return false; }
    let (Ok(d), Ok(top)) = (std::fs::metadata(dir), std::fs::metadata(home())) else { return false };
    d.dev() == top.dev()
}

/// Does it start a program that is no longer on this Mac?
pub fn starts_nothing(s: &Service) -> bool {
    !s.label.starts_with("com.apple.") && s.program.as_ref().is_some_and(|p| missing(p))
}

/// The files in `dir` that start nothing.
pub fn services(dir: &Path) -> Vec<PathBuf> { service::list(dir).into_iter().filter(starts_nothing).map(|s| s.file).collect() }
pub fn agents() -> Vec<PathBuf> { services(&service::own()) }

/// Settings that nobody can read: an empty file, or one that begins like a property list and is damaged. What an app
/// keeps in a format of its own is none of that.
pub fn unreadable(p: &Path) -> bool {
    let Ok(b) = std::fs::read(p) else { return false };
    let text = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b).trim_ascii_start();
    if !(b.is_empty() || b.starts_with(b"bplist") || text.starts_with(b"<?xml") && text.windows(6).any(|w| w == b"<plist") || text.starts_with(b"<plist")) { return false; }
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
