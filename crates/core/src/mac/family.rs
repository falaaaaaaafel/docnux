//! Everything that belongs to one app, wherever it keeps it, and everything that belongs to no app any more.
//!
//! Only what carries the app's own identifier is ticked for the user. A file that merely has the same name can be
//! another program's, so it is shown and left to the user.
use super::service::{self, Service};
use super::{access, admin, bundle_id, pkg, plist, sys};
use crate::uninstall::{By, Part};
use crate::{guard, paths, walk};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// An app as its bundle describes it.
#[derive(Clone, Debug, Default)]
pub struct Who {
    pub path: PathBuf, pub id: String,
    /// Identifiers of its extensions and helpers, when they start with its own.
    pub inner: Vec<String>,
    pub names: Vec<String>,
    /// Programs that it runs as administrator, by label.
    pub helpers: Vec<String>,
}

/// An identifier that can only mean one app, and nothing of macOS.
pub fn usable(id: &str) -> bool {
    id.split('.').filter(|p| !p.is_empty()).count() >= 2 && !id.contains(['/', ' ']) && !id.starts_with('.') && !id.to_lowercase().starts_with("com.apple.")
}
/// `id` itself, or something named below it: com.example.app.helper.
pub fn below(x: &str, id: &str) -> bool { let (x, id) = (x.to_lowercase(), id.to_lowercase()); x.strip_prefix(&id).is_some_and(|r| r.is_empty() || r.starts_with('.')) }

/// `below`, for what belongs to an app. An identifier of two parts can be the name of a company, with other programs below it.
fn part_of(x: &str, id: &str) -> bool { if id.matches('.').count() >= 2 { below(x, id) } else { x.eq_ignore_ascii_case(id) } }

/// The first two parts are the same: com.example.app and com.example.helper. On sites that host the code of many people,
/// the third has to be the same as well.
pub fn same_maker(a: &str, b: &str) -> bool {
    const HOSTS: &[&str] = &["com.github", "io.github", "com.gitlab", "io.gitlab", "org.gitlab", "net.sourceforge", "org.sourceforge", "com.googlecode", "com.electron", "org.electron", "com.wixtoolset", "com.google.code"];
    let maker = |id: &str| -> Option<String> {
        let c: Vec<String> = id.to_lowercase().split('.').map(String::from).collect();
        let n = if HOSTS.contains(&c.get(..2)?.join(".").as_str()) { 3 } else { 2 };
        (c.len() > n || c.len() == n && n == 2).then(|| c[..n].join(".")).filter(|m| usable(m) && m != "com.apple")
    };
    maker(a).is_some_and(|m| maker(b) == Some(m))
}
/// Does launchd start this for the app? It says so itself, in a file that only an administrator can change.
pub fn starts_for(s: &Service, app: &Path, id: &str) -> bool { s.uses(app) || usable(id) && (part_of(&s.label, id) || s.of.iter().any(|i| i.eq_ignore_ascii_case(id))) }

pub fn who(app: &Path) -> Who {
    let info = plist(&app.join("Contents/Info.plist")).unwrap_or_default();
    let text = |k: &str| info.get(k).and_then(|v| v.as_string()).unwrap_or("").trim().to_string();
    let id = text("CFBundleIdentifier");
    let mut names = vec![app.file_stem().unwrap_or_default().to_string_lossy().into_owned(), text("CFBundleDisplayName"), text("CFBundleName"), text("CFBundleExecutable")];
    names.retain(|n| distinct(n));
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by_key(|n| n.to_lowercase());
    let mut inner: Vec<String> = bundles(&app.join("Contents"), 0).iter().filter_map(|b| bundle_id(b)).filter(|i| usable(&id) && part_of(i, &id) && !i.eq_ignore_ascii_case(&id)).collect();
    inner.sort();
    inner.dedup();
    // an app can write here what it likes, also the helper of another one
    let helpers = info.get("SMPrivilegedExecutables").and_then(|v| v.as_dictionary()).map(|d| d.keys().filter(|h| service::valid(h) && same_maker(h, &id)).cloned().collect()).unwrap_or_default();
    Who { path: app.into(), id, inner, names, helpers }
}

/// Apps, extensions and helpers inside an app.
fn bundles(dir: &Path, depth: u8) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        let p = e.path();
        // Apple's rules say where they go, and an app such as Xcode has far too many other folders
        if depth == 0 && !["Applications", "Extensions", "Frameworks", "Helpers", "Library", "MacOS", "PlugIns", "XPCServices"].iter().any(|s| e.file_name() == *s) { continue; }
        if ["Developer", "Headers", "Modules", "Resources", "_CodeSignature"].iter().any(|s| e.file_name() == *s) { continue; }
        if p.extension().is_some_and(|x| ["app", "appex", "xpc", "systemextension"].iter().any(|k| x == *k)) { v.push(p); }
        else if depth < 5 { v.extend(bundles(&p, depth + 1)); }
    }
    v
}

/// Names that say nothing about which program a folder belongs to.
const PLAIN: &[&str] = &["app", "apple", "macos", "electron", "java", "python", "python3", "ruby", "node", "bash", "zsh", "fish", "git", "launcher", "helper", "updater", "update", "updates", "install", "installer", "uninstall", "uninstaller",
    "setup", "client", "server", "desktop", "main", "run", "start", "player", "music", "mail", "notes", "photos", "safari", "messages", "calendar", "home", "data", "cache", "caches", "logs", "log", "user", "users", "default", "common",
    "shared", "system", "library", "google", "microsoft", "adobe", "mozilla", "jetbrains", "docmac", "docnux", "crashreporter", "addressbook", "dock", "finder", "preferences", "settings", "config", "local", "documents", "downloads",
    "movies", "pictures", "public", "sites", "applications", "containers", "keychains", "fonts", "terminal", "tools", "utilities", "backup", "backups", "icloud", "cloud", "drive", "store", "applet", "droplet", "test", "demo", "wineskin", "steam_osx", "nwjs", "jarlauncher", "javaapplauncher", "universaljavaapplicationstub", "appstub", "share", "state", "bin", "lib"];
fn distinct(n: &str) -> bool { n.chars().count() >= 3 && !n.starts_with(['.', '-']) && !n.contains(['/', '\0']) && !n.to_lowercase().starts_with("com.apple") && !PLAIN.contains(&n.to_lowercase().as_str()) }

/// Groups of an app and of what is inside it: programs that share a folder. `None` when that cannot be told. Asking
/// takes a moment, so the answer is kept, for as long as it is the same app.
fn groups(app: &Path) -> Option<Vec<String>> {
    static SEEN: Mutex<Option<HashMap<(PathBuf, u64, i64), Vec<String>>>> = Mutex::new(None);
    let key = (app.to_path_buf(), std::fs::metadata(app).ok()?.ino(), std::fs::metadata(app.join("Contents/Info.plist")).map_or(0, |m| m.mtime()));
    if let Some(g) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(&key) { return Some(g.clone()); }
    let sure = AtomicBool::new(true);
    let mut all: Vec<PathBuf> = bundles(&app.join("Contents"), 0);
    all.push(app.into());
    let mut v: Vec<String> = all.par_iter().flat_map_iter(|b| {
        let o = Command::new("/usr/bin/codesign").args(["-d", "--entitlements", "-", "--xml"]).arg(b).output();
        let o = match o { Ok(o) if o.status.success() || String::from_utf8_lossy(&o.stderr).contains("not signed at all") => o.stdout, o => { if b == app { sure.store(false, Ordering::Relaxed); } o.map(|o| o.stdout).unwrap_or_default() } };
        let d = plist::Value::from_reader(std::io::Cursor::new(o)).ok().and_then(|v| v.into_dictionary()).unwrap_or_default();
        d.get("com.apple.security.application-groups").and_then(|g| g.as_array()).into_iter().flatten().filter_map(|g| g.as_string().map(String::from)).collect::<Vec<_>>()
    }).collect();
    v.sort();
    v.dedup();
    // one that is still being copied can say more later
    if sure.into_inner() { SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(key, v.clone()); }
    Some(v)
}

/// In ~/Library, what stands after an identifier in the name of a file, and where.
const ENDS: &[(&str, &str)] = &[("Application Scripts", ""), ("Application Support", ""), ("Caches", ""), ("Containers", ""), ("HTTPStorages", ""), ("HTTPStorages", ".binarycookies"), ("Logs", ""), ("WebKit", ""),
    ("LaunchAgents", ".plist"), ("Preferences", ".plist"), ("Saved Application State", ".savedState"), ("Caches", ".ShipIt"), ("Caches", ".Sparkle")];

/// Everything in ~/Library with exactly this identifier.
pub fn by_id(id: &str) -> Vec<PathBuf> {
    let lib = paths::home().join("Library");
    let mut v: Vec<PathBuf> = ENDS.iter().map(|(d, e)| lib.join(d).join(format!("{id}{e}"))).collect();
    // settings for this Mac only are called com.example.app.<id of the Mac>.plist
    let host = format!("{id}.").to_lowercase();
    v.extend(names(&lib.join("Preferences/ByHost")).into_iter().filter(|p| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        n.strip_prefix(&host).and_then(|r| r.strip_suffix(".plist")).is_some_and(|r| r.len() == 36 && r.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
    }));
    v
}

/// What is in a folder, if DocMac may look there without a question from macOS.
fn names(dir: &Path) -> Vec<PathBuf> { if access::may_enter(dir) { std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect() } else { vec![] } }

/// The identifier in a file name of ~/Library/`dir`.
fn id_of(dir: &str, name: &str) -> Option<String> {
    let mut ends: Vec<&str> = ENDS.iter().filter(|(d, _)| *d == dir).map(|(_, e)| *e).collect();
    ends.sort_by_key(|e| std::cmp::Reverse(e.len()));
    ends.iter().find_map(|e| name.strip_suffix(e)).map(String::from)
}
const DIRS: &[&str] = &["Application Scripts", "Application Support", "Caches", "Containers", "HTTPStorages", "Logs", "WebKit", "LaunchAgents", "Preferences", "Saved Application State"];

/// Everything that belongs to `me`. `rest` are the other apps on this Mac: what they use too is not ticked.
pub fn parts(me: &Who, rest: &[Who]) -> Vec<Part> {
    // no identifier, or one that could mean a folder of macOS. Another copy of the app needs the files as well
    if !usable(&me.id) || rest.iter().any(|o| o.id.eq_ignore_ascii_case(&me.id)) { return vec![]; }
    let lib = paths::home().join("Library");
    let theirs = |id: &str| rest.iter().any(|o| usable(&o.id) && (below(id, &o.id) && o.id.len() > me.id.len() || o.inner.iter().any(|i| i.eq_ignore_ascii_case(id))));
    let mut v: Vec<(PathBuf, By)> = vec![];

    // what launchd starts for it
    let mine = |s: &Service| starts_for(s, &me.path, if theirs(&s.label) { "" } else { &me.id }) || s.of.iter().any(|i| i.eq_ignore_ascii_case(&me.id)) || me.helpers.contains(&s.label);
    let also = |s: &Service| rest.iter().any(|o| s.uses(&o.path) || o.helpers.contains(&s.label) || s.of.iter().any(|i| i.eq_ignore_ascii_case(&o.id)));
    for dir in [service::own(), service::AGENTS.into(), service::DAEMONS.into()] {
        for s in service::list(&dir).iter().filter(|s| mine(s)) {
            let by = if also(s) { By::Shared } else { By::Service };
            v.push((s.file.clone(), by));
            v.extend(s.program.iter().filter(|p| p.starts_with(service::HELPERS)).map(|p| (p.clone(), by)));
        }
    }
    v.extend(me.helpers.iter().map(|h| (Path::new(service::HELPERS).join(h), if rest.iter().any(|o| o.helpers.contains(h)) { By::Shared } else { By::Service })));

    // what carries its identifier
    for id in std::iter::once(&me.id).chain(&me.inner).filter(|i| *i == &me.id || !theirs(i)) {
        v.extend(by_id(id).into_iter().map(|p| (p, By::Id)));
        for d in ["Application Support", "Caches", "Logs"] { v.push((Path::new("/Library").join(d).join(id), By::Id)); }
        v.push((Path::new("/Library/Preferences").join(format!("{id}.plist")), By::Id));
    }
    for dir in DIRS {
        for p in names(&lib.join(dir)) {
            let Some(id) = p.file_name().and_then(|n| id_of(dir, &n.to_string_lossy())) else { continue };
            // com.example.app.beta can be an app of its own that is kept somewhere else
            if part_of(&id, &me.id) && !theirs(&id) { v.push((p, By::Name)); }
        }
    }
    let boxes: Vec<String> = if access::may_enter(&lib.join("Group Containers")) { groups(&me.path).unwrap_or_default() } else { vec![] };
    let boxes: Vec<(PathBuf, String)> = boxes.into_iter().map(|g| (lib.join("Group Containers").join(&g), g)).filter(|(p, _)| p.exists()).collect();
    if !boxes.is_empty() {
        let others: Option<Vec<Vec<String>>> = rest.par_iter().map(|o| groups(&o.path)).collect();
        for (p, g) in boxes {
            let by = if others.as_ref().is_none_or(|v| v.iter().flatten().any(|o| *o == g)) { By::Shared } else { By::Id };
            v.push((lib.join("Application Scripts").join(&g), by));
            v.push((p, by));
        }
    }

    // what its installer wrote down
    let all = pkg::all().unwrap_or_default();
    let mine = pkg::of(&me.path, &me.id, &all);
    let by = if pkg::also(&me.path, &mine) { By::Shared } else { By::Installer };
    v.extend(pkg::payload(&mine, &all).into_iter().map(|p| (p, by)));

    // what is only called the same
    v.extend(by_name(me, rest).into_iter().map(|p| (p, By::Name)));
    finish(v, &me.path)
}

fn by_name(me: &Who, rest: &[Who]) -> Vec<PathBuf> {
    let (h, sys) = (paths::home(), Path::new("/Library"));
    let lib = h.join("Library");
    let taken = |n: &str| rest.iter().any(|o| o.names.iter().any(|x| x.eq_ignore_ascii_case(n)));
    let mut v = vec![];
    for n in me.names.iter().filter(|n| !taken(n)) {
        for l in [lib.as_path(), sys] { for d in ["Application Support", "Caches", "Logs"] { v.push(l.join(d).join(n)); } }
        v.push(lib.join("Preferences").join(format!("{n}.plist")));
        // "Google Chrome" keeps its files in Google/Chrome
        if let Some((vendor, product)) = n.split_once(' ') { if product.chars().count() >= 3 {
            for l in [lib.as_path(), sys] { v.push(l.join("Application Support").join(vendor).join(product)); }
            for d in ["Caches", "Logs"] { v.push(lib.join(d).join(vendor).join(product)); }
        } }
        let low = n.to_lowercase();
        for n in HashSet::from([low.replace(' ', ""), low.replace(' ', "-")]) {
            if !distinct(&n) { continue; }
            v.push(h.join(format!(".{n}")));
            for d in [".config", ".cache", ".local/share", ".local/state"] { v.push(h.join(d).join(&n)); }
        }
        // reports of crashes: Example-2026-01-31-120000.ips and Example_<id of the Mac>.plist
        let dated = |p: &PathBuf, sep: char| p.file_name().is_some_and(|f| f.to_string_lossy().strip_prefix(n.as_str()).and_then(|r| r.strip_prefix(sep)).is_some_and(|r| r.len() >= 10 && r.starts_with(|c: char| c.is_ascii_hexdigit())));
        v.extend(names(&lib.join("Logs/DiagnosticReports")).into_iter().filter(|p| dated(p, '-') || dated(p, '_')).take(100));
        v.extend(names(&lib.join("Application Support/CrashReporter")).into_iter().filter(|p| dated(p, '_')).take(20));
    }
    v
}

/// Keep what is there and may be offered, each thing once, and measure it.
fn finish(v: Vec<(PathBuf, By)>, app: &Path) -> Vec<Part> {
    let h = paths::home();
    let mut kept: BTreeMap<PathBuf, By> = BTreeMap::new();
    let mut seen = HashSet::new();
    for (p, by) in v {
        // as the disk writes it, because an administrator takes no other spelling
        let p = sys::spelled(&p);
        let own = p.starts_with(&h);
        let may = if own { access::may_enter(&p) && !guard::protected(&p) } else { admin::place(&p, by == By::Installer) };
        // the disk does not tell upper from lower case, so two spellings are one file
        if !may || (!app.as_os_str().is_empty() && p.starts_with(app)) || std::fs::symlink_metadata(&p).is_err() || !seen.insert(p.to_string_lossy().to_lowercase()) { continue; }
        kept.insert(p, by);
    }
    let outer: Vec<PathBuf> = kept.keys().filter(|p| !p.ancestors().skip(1).any(|a| kept.contains_key(a))).cloned().collect();
    let mut out: Vec<Part> = outer.into_par_iter().map(|path| {
        let by = kept[&path];
        Part { bytes: walk::usage(&path).bytes, admin: !path.starts_with(&h), by, on: matches!(by, By::Id | By::Service | By::Installer), path }
    }).collect();
    out.sort_by(|a, b| b.on.cmp(&a.on).then(b.bytes.cmp(&a.bytes)).then(a.path.cmp(&b.path)));
    out
}

// ---- files of apps that are gone

/// Identifiers in ~/Library of which no app is left, each with its files. `days` is how long they must be untouched.
pub fn gone(here: &[String], days: i64, now: i64) -> Vec<(String, Vec<Part>)> {
    let lib = paths::home().join("Library");
    let vendor = |id: &str| id.to_lowercase().split('.').take(2).collect::<Vec<_>>().join(".");
    // the same maker still has an app here: its other files may be needed. That spares too much rather than too little
    let vendors: HashSet<String> = here.iter().filter(|i| usable(i)).map(|i| vendor(i)).collect();
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    for dir in DIRS {
        for p in names(&lib.join(dir)) {
            let Some(id) = p.file_name().and_then(|n| id_of(dir, &n.to_string_lossy())) else { continue };
            let real = usable(&id) && id.split('.').filter(|x| !x.is_empty()).count() >= 3 && id.split('.').next().is_some_and(|t| (2..=6).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphabetic()))
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
            if real && !vendors.contains(&vendor(&id)) && !here.iter().any(|h| below(&id, h) || below(h, &id)) { found.insert(id.to_lowercase(), id); }
        }
    }
    // com.example.app.helper goes with com.example.app
    let tops: Vec<&String> = found.keys().filter(|k| !found.keys().any(|o| o != *k && below(k, o))).collect();
    let mut out: Vec<(String, Vec<Part>)> = tops.par_iter().filter_map(|t| {
        let files: Vec<(PathBuf, By)> = found.iter().filter(|(k, _)| below(k, t)).flat_map(|(_, id)| by_id(id)).map(|p| (p, By::Id)).collect();
        let parts = finish(files, Path::new(""));
        let fresh = parts.iter().any(|p| walk::usage(&p.path).newest > now - days * 86400);
        (!parts.is_empty() && !fresh).then(|| (found[*t].clone(), parts))
    }).collect();
    let size = |v: &[Part]| v.iter().map(|p| p.bytes).sum::<u64>();
    out.sort_by_key(|(_, p)| std::cmp::Reverse(size(p)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifiers() {
        assert!(below("com.example.app.helper", "com.example.app") && below("com.Example.App", "com.example.app") && !below("com.example.app2", "com.example.app") && !below("com.example", "com.example.app"));
        assert!(usable("com.example.app") && !usable("example") && !usable("com.apple.mail") && !usable("com.example/../..") && !usable("") && !usable("../../Documents"));
        assert_eq!(id_of("Preferences", "com.example.app.plist").as_deref(), Some("com.example.app"));
        assert_eq!(id_of("Preferences", "com.example.app"), None);
        assert_eq!(id_of("Caches", "com.example.app.ShipIt").as_deref(), Some("com.example.app"));
        assert_eq!(id_of("HTTPStorages", "com.example.app.binarycookies").as_deref(), Some("com.example.app"));
    }
    #[test]
    fn makers() {
        assert!(same_maker("com.Example.app", "com.example.other.helper") && same_maker("com.example", "com.example.helper") && same_maker("com.github.me.app", "com.github.me.helper"));
        for (a, b) in [("com.example.app", "com.other.app"), ("com.github.me.app", "com.github.you.app"), ("com.github.me", "com.github.me"), ("x", "x"), ("", ""), ("com.apple.a", "com.apple.b")] { assert!(!same_maker(a, b), "{a} {b}"); }
    }
    #[test]
    fn names_that_mean_something() {
        assert!(distinct("Slack") && distinct("Google Chrome") && !distinct("VM") && !distinct("Helper") && !distinct(".x") && !distinct("com.apple.x") && !distinct("Google"));
    }
}
