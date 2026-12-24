//! Uninstaller: the apps in Applications, and what they leave in ~/Library.
use super::mac::{self, live, package, sys};
use super::{clean::Report, config::Config, distro::{which, Distro}, guard, paths, quarantine, walk};
use rayon::prelude::*;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    App,
    /// Installed with Homebrew, so Homebrew has to remove it. `id` is the name of the cask.
    Cask,
    /// Needs an administrator password, which DocMac never asks for.
    Admin,
}

#[derive(Clone, Debug)]
pub struct App { pub name: String, pub id: String, pub kind: Kind, pub bytes: u64, pub desc: String, pub path: PathBuf, pub bundle: String }

fn dirs() -> Vec<PathBuf> { vec![PathBuf::from("/Applications"), paths::home().join("Applications")] }

/// Every app in `dirs`, and one folder deeper (/Applications/Utilities, /Applications/Adobe …). Nothing inside an app.
fn find(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut v = vec![];
    let list = |d: &Path| -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect() };
    for d in dirs {
        for p in list(d) {
            if p.extension().is_some_and(|e| e == "app") { v.push(p); }
            else if !package::is(&p) { v.extend(list(&p).into_iter().filter(|p| p.extension().is_some_and(|e| e == "app"))); }
        }
    }
    v
}

/// App in Applications -> cask. Homebrew leaves a link to each app it put there.
fn casks() -> HashMap<PathBuf, String> {
    let mut m = HashMap::new();
    for room in ["/opt/homebrew/Caskroom", "/usr/local/Caskroom"] {
        for cask in std::fs::read_dir(room).into_iter().flatten().flatten() {
            let token = cask.file_name().to_string_lossy().into_owned();
            for f in std::fs::read_dir(cask.path()).into_iter().flatten().flatten().flat_map(|v| std::fs::read_dir(v.path()).into_iter().flatten().flatten()) {
                if let Ok(to) = std::fs::read_link(f.path()) { m.insert(to, token.clone()); }
            }
        }
    }
    m
}

/// Can this user move the app away? The folder it is in must be ours to write, and the app itself must be ours.
fn ours(p: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let writable = |d: &Path| std::ffi::CString::new(d.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 });
    p.parent().is_some_and(writable) && std::fs::symlink_metadata(p).is_ok_and(|m| m.uid() == paths::uid() && !sys::locked(&m))
}

pub fn list(_: &Distro) -> Vec<App> { list_in(&dirs()) }

pub fn list_in(dirs: &[PathBuf]) -> Vec<App> {
    let casks = casks();
    let mut v: Vec<App> = find(dirs).into_par_iter().filter_map(|p| describe(p, &casks)).map(|a| App { bytes: walk::usage(&a.path).bytes, ..a }).collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

/// The app at `p`, without its size. `None` for DocMac itself and for what belongs to macOS.
pub fn describe(p: PathBuf, casks: &HashMap<PathBuf, String>) -> Option<App> {
    let bundle = mac::bundle_id(&p).unwrap_or_default();
    if bundle == crate::BUNDLE_ID { return None; }
    // Safari and the like belong to macOS
    if std::fs::symlink_metadata(&p).map_or(true, |m| sys::locked(&m)) && bundle.starts_with("com.apple.") { return None; }
    let info = mac::plist(&p.join("Contents/Info.plist")).unwrap_or_default();
    let text = |k: &str| info.get(k).and_then(|v| v.as_string()).unwrap_or("").to_string();
    let version = text("CFBundleShortVersionString");
    let (kind, id) = match casks.get(&p) { Some(t) => (Kind::Cask, t.clone()), None if ours(&p) => (Kind::App, bundle.clone()), None => (Kind::Admin, bundle.clone()) };
    let desc = [version.as_str(), bundle.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
    Some(App { name: p.file_stem()?.to_string_lossy().into_owned(), id, kind, bytes: 0, desc, path: p, bundle })
}

/// What the app keeps in ~/Library, found by its identifier. Only the exact identifier counts: a near match
/// (com.example.app and com.example.app2) would throw away another app's data.
pub fn leftovers(a: &App) -> Vec<(PathBuf, u64)> {
    let id = &a.bundle;
    // no identifier, or one that could mean a folder of macOS
    if id.split('.').filter(|p| !p.is_empty()).count() < 2 || id.contains('/') || id.starts_with("com.apple.") { return vec![]; }
    let lib = paths::home().join("Library");
    let mut v: Vec<PathBuf> = ["Application Scripts", "Application Support", "Caches", "Containers", "HTTPStorages", "Logs", "WebKit"].iter().map(|d| lib.join(d).join(id)).collect();
    v.push(lib.join(format!("HTTPStorages/{id}.binarycookies")));
    v.push(lib.join(format!("LaunchAgents/{id}.plist")));
    v.push(lib.join(format!("Preferences/{id}.plist")));
    v.push(lib.join(format!("Saved Application State/{id}.savedState")));
    // settings for this Mac only are called com.example.app.<id of the Mac>.plist
    let host = format!("{id}.");
    v.extend(std::fs::read_dir(lib.join("Preferences/ByHost")).into_iter().flatten().flatten().filter(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        n.strip_prefix(&host).and_then(|r| r.strip_suffix(".plist")).is_some_and(|r| r.len() == 36 && r.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
    }).map(|e| e.path()));
    v.into_iter().filter(|p| mac::access::may_enter(p) && std::fs::symlink_metadata(p).is_ok() && !guard::protected(p)).map(|p| { let b = walk::usage(&p).bytes; (p, b) }).collect()
}

/// Does another copy of this app stay behind? Then its files stay too.
fn other_copy(a: &App, dirs: &[PathBuf]) -> bool { find(dirs).iter().any(|p| *p != a.path && mac::bundle_id(p).is_some_and(|b| b.eq_ignore_ascii_case(&a.bundle))) }

pub fn uninstall(a: &App, left: bool, cfg: &Config) -> Result<Report, String> { uninstall_in(a, left, cfg, &dirs()) }

/// Move the app to Quarantine together with its leftovers. A cask goes through Homebrew, and only its leftovers go to Quarantine.
pub fn uninstall_in(a: &App, left: bool, cfg: &Config, dirs: &[PathBuf]) -> Result<Report, String> {
    if a.kind == Kind::Admin { return Err("this app needs an administrator password. Move it to the Trash in Finder".into()); }
    if a.path.extension().map_or(true, |e| e != "app") || !dirs.iter().any(|d| a.path.starts_with(d) && a.path != *d) || a.bundle == crate::BUNDLE_ID { return Err("not an app DocMac may remove".into()); }
    // what is there now must still be the app that was picked
    if mac::bundle_id(&a.path).unwrap_or_default() != a.bundle { return Err("the app changed since the list was made".into()); }
    let gate = mac::Gate::new();
    let running = live::running().ok_or("cannot tell which apps are open")?;
    if running.contains(&a.bundle.to_lowercase()) || running.contains(&a.name.to_lowercase()) { return Err(format!("{} is open. Quit it first", a.name)); }
    let keep = !left || other_copy(a, dirs);
    let rest = if keep { vec![] } else { leftovers(a) };
    let mut rep = Report { dry_run: cfg.dry_run, ..Default::default() };
    gate.app(&a.path)?;
    // Homebrew removes everything the cask brought, and the question named one app
    if a.kind == Kind::Cask && casks().iter().filter(|(p, t)| **t == a.id && p.extension().is_some_and(|e| e == "app")).count() > 1 {
        return Err(format!("Homebrew would remove other apps with it. Remove them in Terminal: brew uninstall --cask {}", a.id));
    }
    if cfg.dry_run {
        rep.freed = a.bytes + rest.iter().map(|x| x.1).sum::<u64>();
        rep.removed = 1 + rest.len();
        return Ok(rep);
    }
    let mut b = quarantine::new_batch(&a.name);
    if a.kind == Kind::Cask { brew_uninstall(&a.id)?; rep.freed += a.bytes; }
    else {
        quarantine::stash(&mut b, &a.path, a.bytes).map_err(|e| if e.starts_with("macOS") { "macOS does not allow it. Turn on DocMac in System Settings > Privacy & Security > App Management".into() } else { e })?;
        rep.freed += a.bytes; rep.quarantined += a.bytes;
    }
    rep.removed = 1;
    for (p, bytes) in rest {
        match gate.leftover(&p).and_then(|_| quarantine::stash(&mut b, &p, bytes)) {
            Ok(()) => { rep.freed += bytes; rep.quarantined += bytes; rep.removed += 1; }
            Err(e) => rep.errors.push(format!("{}: {e}", p.display())),
        }
    }
    quarantine::commit(&b);
    Ok(rep)
}

fn brew_uninstall(cask: &str) -> Result<(), String> {
    if cask.is_empty() || !cask.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'@' | b'.' | b'_' | b'+')) || cask.starts_with('-') { return Err("unknown cask".into()); }
    let brew = which("brew").ok_or("Homebrew was not found")?;
    // without a terminal, a cask that needs a password fails instead of asking for one
    let o = std::process::Command::new(brew).args(["uninstall", "--cask", cask]).env("HOMEBREW_NO_AUTO_UPDATE", "1").env("HOMEBREW_NO_ENV_HINTS", "1").env("SUDO_ASKPASS", "/usr/bin/false")
        .stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if o.status.success() { return Ok(()); }
    let e = String::from_utf8_lossy(&o.stderr).into_owned();
    Err(if e.contains("sudo") || e.contains("password") { "Homebrew needs your password for this app. Remove it in Terminal: brew uninstall --cask ".to_string() + cask }
        else { e.lines().find(|l| l.starts_with("Error")).unwrap_or("Homebrew could not remove it").to_string() })
}
