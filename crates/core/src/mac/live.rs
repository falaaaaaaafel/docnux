//! Which programs run right now, and what they have open. `None` anywhere means "cannot tell", and that counts as in use.
use super::{bundle_id, sys};
use crate::paths::home;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Names of the running programs in lower case: the program itself, and the identifier and the name of every bundle
/// around it, so that a helper deep inside Slack.app counts as Slack.
pub fn running() -> Option<HashSet<String>> {
    static IDS: Mutex<Option<HashMap<PathBuf, Option<String>>>> = Mutex::new(None);
    let mut cache = IDS.lock().unwrap_or_else(|e| e.into_inner());
    let ids = cache.get_or_insert_with(HashMap::new);
    let mut s = HashSet::new();
    for p in sys::processes()? {
        s.extend(p.exe.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        for a in p.exe.ancestors().skip(1).filter(|a| a.extension().is_some_and(|e| e == "app" || e == "xpc" || e == "appex")) {
            s.extend(a.file_stem().map(|n| n.to_string_lossy().to_lowercase()));
            s.extend(ids.entry(a.to_path_buf()).or_insert_with(|| bundle_id(a)).clone().map(|i| i.to_lowercase()));
        }
    }
    Some(s)
}

/// Does one of the programs in `want` run? "python*" stands for every name that starts with python.
pub fn any(want: &[String], running: &Option<HashSet<String>>) -> bool {
    let Some(r) = running else { return !want.is_empty() };
    want.iter().any(|w| match w.strip_suffix('*') { Some(p) => r.iter().any(|x| x.starts_with(p)), None => r.contains(w.as_str()) })
}

/// The app a folder in ~/Library or /Library belongs to, taken from its name: `Caches/com.example.app` is com.example.app's.
pub fn owner(p: &Path) -> Option<String> {
    let rel = p.strip_prefix(home()).or_else(|_| p.strip_prefix("/")).ok()?;
    const AT: &[&str] = &["Library/Application Scripts", "Library/Application Support", "Library/Caches", "Library/Containers", "Library/Cookies", "Library/Group Containers", "Library/HTTPStorages",
        "Library/LaunchAgents", "Library/LaunchDaemons", "Library/Logs", "Library/Preferences", "Library/PrivilegedHelperTools", "Library/Saved Application State", "Library/WebKit"];
    let name = AT.iter().find_map(|a| rel.strip_prefix(a).ok())?.components().next()?.as_os_str().to_string_lossy().to_lowercase();
    let mut n = name.as_str();
    for end in [".savedstate", ".binarycookies", ".plist"] { n = n.strip_suffix(end).unwrap_or(n); }
    // group containers are called TEAMID.group.com.example, or group.com.example
    if let Some((team, rest)) = n.split_once('.') { if team.len() == 10 && team.bytes().all(|b| b.is_ascii_alphanumeric()) { n = rest; } }
    Some(n.strip_prefix("group.").unwrap_or(n).to_string())
}

/// Does the app that owns `p` run?
pub fn owner_runs(p: &Path, running: &Option<HashSet<String>>) -> bool { owner(p).is_some_and(|o| name_runs(&o, running)) }

/// Does an app of that name run? One identifier may be the start of the other: com.example.app and com.example.app.helper.
pub fn name_runs(name: &str, running: &Option<HashSet<String>>) -> bool {
    let o = name.to_lowercase();
    let Some(r) = running else { return true };
    let below = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|x| x.is_empty() || (x.starts_with('.') && b.matches('.').count() >= 2));
    r.iter().any(|x| below(x, &o) || below(&o, x))
}

pub struct Now { pub at: Instant, pub running: Option<HashSet<String>>, pub open: Option<Vec<sys::Use>> }
impl Now { pub fn look() -> Now { Now { running: running(), open: sys::open_paths(), at: Instant::now() } } }

/// A picture of the running programs that is never more than a moment old. A cleanup can take minutes, and an app that
/// was closed when it began may be open by the time its files are due.
pub struct Live(Mutex<Now>);
impl Live {
    pub fn new() -> Live { Live(Mutex::new(Now::look())) }
    pub fn with<T>(&self, f: impl FnOnce(&Now) -> T) -> T {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if g.at.elapsed() > Duration::from_millis(1000) { *g = Now::look(); }
        f(&g)
    }
    /// Look anew at once.
    pub fn again(&self) { *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Now::look(); }
}
impl Default for Live { fn default() -> Self { Live::new() } }
