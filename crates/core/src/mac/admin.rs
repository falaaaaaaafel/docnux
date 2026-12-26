//! What only an administrator may do. macOS asks for the password in its own window, once for each cleanup, and DocMac
//! never sees it. What moves goes to a Quarantine that only an administrator can open.
//!
//! There is no program that stays behind with these rights. `call` starts a copy of DocMac for one request, and `serve`
//! is what that copy does. It believes nothing that it is told: it looks at every place and every file again by itself.
use super::live::Live;
use super::service::{self, Stopped};
use super::care::{self, Task};
use super::{bundle_id, family, halt, pkg, plugins, sys, system, vet};
use crate::quarantine::{self, Restored, Store};
use crate::{apps, paths, sqlite, walk};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// One app, or what is left of it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Want {
    pub label: String, pub app: PathBuf, pub bundle: String,
    /// Take the app as well, not only `paths`.
    pub take: bool,
    pub paths: Vec<PathBuf>,
    /// Packages whose files may be among `paths`.
    pub pkgs: Vec<String>,
    /// Helpers of the app that may be stopped. Only the user's side can see whether a program has windows.
    #[serde(default)]
    pub stop: Vec<PathBuf>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Remove { uid: u32, wants: Vec<Want> },
    Restore { ids: Vec<i64> },
    Purge { ids: Vec<i64> },
    /// Old caches, logs and reports of the whole Mac, see `system`.
    Sweep { uid: u32, paths: Vec<PathBuf> },
    /// See `care`.
    Care { tasks: Vec<Task> },
    /// Switch a service of the whole Mac on or off. It counts from the next start.
    Service { label: String, on: bool },
}
/// What became of one `Want`. When `ok` is false nothing of it moved.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Moved { pub ok: bool, pub note: String, pub bytes: u64, pub stayed: Vec<String> }
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Answer { Moved(Vec<Moved>), Batches(Vec<(i64, Result<Restored, String>)>), Care(Vec<(Task, Result<String, String>)>), Done, No(String) }

pub const CANCELLED: &str = "Skipped because no password was given";

// ---- what may be taken from where

/// Folders in /Library whose contents belong to one app each.
const APP_DIRS: &[&str] = &["application support", "caches", "logs", "preferences", "launchagents", "launchdaemons", "privilegedhelpertools"];
/// Where installers put more than that.
const PKG_DIRS: &[&str] = &["audio", "colorpickers", "components", "coremediaio", "documentation", "fonts", "frameworks", "input methods", "internet plug-ins", "java", "keyboard layouts", "preferencepanes",
    "printers", "quicklook", "quicktime", "screen savers", "scripting additions", "services", "spotlight", "startupitems", "widgets"];
/// Folders that many programs share.
const COMMON: &[&str] = &["bin", "sbin", "lib", "lib64", "libexec", "include", "share", "etc", "var", "opt", "src", "doc", "docs", "info", "locale", "pkgconfig", "completions", "zsh", "site-functions", "bash-completion",
    "bash_completion.d", "fish", "vendor_completions.d", "vendor_functions.d", "homebrew", "cellar", "caskroom", "frameworks", "games", "applications", "icons", "python", "perl5", "ruby", "node_modules",
    "plug-ins", "plugins", "components", "hal", "dal", "vst", "vst3", "aax", "mas", "digidesign", "avid", "javavirtualmachines", "extensions", "midi drivers", "midi devices", "presets", "impulse responses", "apple loops",
    "ppds", "contents", "resources", "cups", "profiles", "diagnosticreports", "crashreporter"];
/// Names in /Library that macOS or many apps use.
const SHARED: &[&str] = &["apple", "docmac", "crashreporter", "diagnosticreports", "tokend", "script editor", "systempreferences", "colorsync", "iphoneos", "networkextension", "applepcs", "btserver", "ilifemediabrowser",
    "macos", "objective-c", "screentimeagent", "xsan", "loginwindow.plist", "alf", "systemconfiguration", "audio", "opendirectory", "directoryservice", "fsck_hfs.log", "wifi", "colorsync profiles", "homebrew", "caps", "itunes", "ibooks", "garageband", "logic", "logging", "org.cups.printers.plist"];

/// May this place be emptied by an administrator? `installed` for what a package put there. Nothing here looks at the disk.
pub fn place(p: &Path, installed: bool) -> bool {
    if !p.is_absolute() || !p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_))) { return false; }
    let s = p.to_string_lossy().to_lowercase();
    let c: Vec<&str> = s.split('/').filter(|x| !x.is_empty()).collect();
    let Some(last) = c.last() else { return false };
    if c.iter().any(|x| *x == "apple" || x.starts_with("com.apple.") || x.starts_with("apple") && c[0] == "library" && c.len() == 3) || vet::secret(&c) || vet::secret_name(p) { return false; }
    let manual = last.len() == 4 && last.starts_with("man") && last.as_bytes()[3].is_ascii_digit();
    match c[..] {
        ["library", dir, name, ..] if APP_DIRS.contains(&dir) => {
            if SHARED.contains(&name) || name.starts_with('.') { return false; }
            // a file next to others, or a folder of a vendor and one below it
            match c.len() { 3 => true, 4 => dir == "application support" || installed, _ => installed }
        }
        ["library", dir, _, ..] => installed && PKG_DIRS.contains(&dir) && !COMMON.contains(last),
        ["usr", "local", _, ..] => installed && !["homebrew", "cellar", "caskroom"].contains(&c[2]) && !COMMON.contains(last) && last != &"man" && !manual,
        ["opt", vendor, ..] => installed && !["homebrew", "local"].contains(&vendor) && (c.len() == 2 || !COMMON.contains(last)),
        ["private", "etc", "paths.d" | "manpaths.d", _] => installed,
        _ => false,
    }
}

/// An app in Applications, or in a folder there, as `apps::find` lists them.
pub fn app_place(p: &Path) -> bool {
    let Ok(rel) = p.strip_prefix("/Applications") else { return false };
    let c: Vec<Component> = rel.components().collect();
    let app = |c: &Component| Path::new(c.as_os_str()).extension().is_some_and(|e| e == "app");
    c.iter().all(|c| matches!(c, Component::Normal(_))) && match c[..] { [a] => app(&a), [d, a] => !app(&d) && app(&a), _ => false }
}

// ---- asking for it

/// Run `req` as administrator. macOS shows `why` in its question for the password.
pub fn call(req: &Request, why: &str) -> Result<Answer, String> {
    let script = script(req)?;
    let o = Command::new("/usr/bin/osascript").args([
        "-e", "on run argv", "-e", "with timeout of 7200 seconds",
        "-e", "return do shell script (item 1 of argv) with prompt (item 2 of argv) with administrator privileges without altering line endings",
        "-e", "end timeout", "-e", "end run", "--", &script, why,
    ]).output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        let e = String::from_utf8_lossy(&o.stderr).into_owned();
        // userCanceledErr: Cancel was pressed, or the password was wrong three times
        if e.contains("(-128)") { return Err(CANCELLED.into()); }
        return Err(e.lines().next().map(|l| l.rsplit("execution error: ").next().unwrap_or(l).to_string()).unwrap_or("macOS did not run it".into()));
    }
    answer(&String::from_utf8_lossy(&o.stdout))
}

pub fn answer(out: &str) -> Result<Answer, String> {
    match serde_json::from_str(out.trim()) { Ok(Answer::No(e)) => Err(e), Ok(a) => Ok(a), Err(_) => Err("DocMac could not read what the administrator part answered".into()) }
}

fn quoted(s: &str) -> String { format!("'{}'", s.replace('\'', r"'\''")) }

/// What runs as administrator: a copy of this app that nobody else can change, once it is proven to be the program that
/// is running now, and not something that was put in its place.
pub fn script(req: &Request) -> Result<String, String> {
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).map_err(|e| e.to_string())?;
    let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app") && a.join("Contents/MacOS/docmac") == exe).ok_or("this works only from DocMac.app")?;
    let hash = sys::code_hash().ok_or("DocMac is not signed, so it cannot ask for an administrator")?;
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x86_64" };
    let json = serde_json::to_string(req).map_err(|e| e.to_string())?;
    // far below the limit of the system for one command
    if json.len() > 200_000 { return Err("too much at once. Pick less".into()); }
    Ok(format!(r#"set -eu
PATH=/usr/bin:/bin:/usr/sbin:/sbin; export PATH
umask 077
d=$(mktemp -d /private/var/root/docmac.XXXXXXXXXX)
trap 'rm -rf "$d"' EXIT
cp -RX {app} "$d/DocMac.app"
[ -d "$d/DocMac.app" ] && [ -z "$(find "$d" -type l)" ] || {{ echo "DocMac.app is not complete" >&2; exit 1; }}
codesign --verify --strict -a {arch} -R '=cdhash H"{hash}"' "$d/DocMac.app" || {{ echo "DocMac changed while it was open. Quit it and open it again" >&2; exit 1; }}
cd /
env -i PATH="$PATH" HOME=/private/var/root arch -{arch} "$d/DocMac.app/Contents/MacOS/docmac" --admin {json}
"#, app = quoted(&app.to_string_lossy()), json = quoted(&json)))
}

/// `script`, for a request that is written out already.
pub fn script_for(json: &str) -> Result<String, String> { script(&serde_json::from_str(json).map_err(|e| e.to_string())?) }

// ---- doing it

/// The answer to one request, as one line. Runs as administrator.
pub fn serve(json: &str) -> String {
    let a = run(json).unwrap_or_else(Answer::No);
    serde_json::to_string(&a).unwrap_or_else(|_| r#"{"no":"no answer"}"#.into())
}

fn run(json: &str) -> Result<Answer, String> {
    if paths::uid() != 0 || unsafe { libc::setgid(0) != 0 || libc::setuid(0) != 0 } { return Err("not an administrator".into()); }
    unsafe { libc::umask(0o022) };
    super::init();
    let req: Request = serde_json::from_str(json).map_err(|_| "unknown request")?;
    Ok(match req {
        Request::Remove { uid, wants } => {
            store()?;
            let all = if wants.iter().any(|w| !w.pkgs.is_empty()) { pkg::all().unwrap_or_default() } else { Default::default() };
            let live = Live::new();
            Answer::Moved(wants.iter().map(|w| remove(w, uid, &all, &live)).collect())
        }
        Request::Sweep { uid, paths } => { store()?; Answer::Moved(vec![sweep(&paths, uid)]) }
        Request::Care { tasks } => Answer::Care(tasks.into_iter().map(|t| (t, care::perform(t))).collect()),
        Request::Restore { ids } => { store()?; Answer::Batches(ids.into_iter().map(|id| (id, restore(id))).collect()) }
        Request::Purge { ids } => { store()?; Answer::Batches(ids.into_iter().map(|id| (id, purge(id))).collect()) }
        Request::Service { label, on } => {
            if !service::valid(&label) || !service::list(Path::new(service::DAEMONS)).iter().any(|s| s.label == label) { return Err("not a service that DocMac may switch".into()); }
            service::launchctl(&[if on { "enable" } else { "disable" }, &format!("system/{label}")])?;
            Answer::Done
        }
    })
}

/// Everything that `system` allows. One that cannot go does not hold up the others.
fn sweep(paths: &[PathBuf], uid: u32) -> Moved {
    let (live, mut m, mut b) = (Live::new(), Moved::default(), quarantine::new_batch_in(Store::Locked, "System junk"));
    let ok = |p: &Path| live.with(|now| system::may(p, now));
    // what belongs to a database goes after it, and only when that went
    let mut paths = paths.to_vec();
    paths.sort_by_key(|p| sqlite::of(p).is_some());
    let held = |p: &Path| if sqlite::of(p).is_some_and(|d| sqlite::there(&d)) { Err("belongs to a database that stays".to_string()) } else { Ok(()) };
    let services: Vec<PathBuf> = paths.iter().filter(|p| ok(p) == Ok(system::Sort::Broken) && direct(p).is_ok()).cloned().collect();
    // launchd would go on trying to start them
    let mut stopped = Stopped::new(&services, uid);
    for p in &paths {
        let n = walk::usage(p).bytes;
        match ok(p).and_then(|_| held(p)).and_then(|_| direct(p)).and_then(|_| vet::foreign(p, false, &live)).and_then(|_| quarantine::stash(&mut b, p, n)) {
            Ok(()) => m.bytes += n,
            Err(e) => m.stayed.push(format!("{}: {e}", p.display())),
        }
    }
    quarantine::commit(&b);
    stopped.restart();
    m.ok = !b.entries.is_empty();
    if !m.ok { m.note = m.stayed.first().cloned().unwrap_or_default(); }
    m
}

/// Services that come back run again, as they did before.
fn restore(id: i64) -> Result<Restored, String> {
    let files: Vec<PathBuf> = quarantine::list_in(Store::Locked).into_iter().filter(|b| b.id == id).flat_map(|b| b.entries).map(|e| e.orig).filter(|p| p.starts_with(service::DAEMONS) && !p.exists()).collect();
    let r = quarantine::restore_in(Store::Locked, id)?;
    let off = service::disabled("system");
    for f in files { if service::read(&f).is_some_and(|s| !off.contains(&s.label)) { service::start(&f, 0); } }
    Ok(r)
}

fn purge(id: i64) -> Result<Restored, String> { quarantine::purge_in(Store::Locked, id).map(|_| Restored::default()) }

/// The locked Quarantine, and every folder above it, can only be changed by an administrator. Otherwise someone could
/// put a link in its place and have files moved to wherever they like.
fn store() -> Result<(), String> {
    let d = Store::Locked.dir();
    std::fs::DirBuilder::new().recursive(true).mode(0o755).create(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    for a in d.ancestors() {
        let m = std::fs::symlink_metadata(a).map_err(|e| e.to_string())?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 { return Err(format!("{} can be changed by others, so nothing was moved", a.display())); }
    }
    Ok(())
}

/// `p` is what it says it is: no part of the way there is a link, and every name is written as the disk has it. The disk
/// takes other spellings as well, and what is protected is known by its name.
fn direct(p: &Path) -> Result<(), String> {
    let d = p.parent().ok_or("no parent folder")?;
    if std::fs::canonicalize(d).map_err(|e| e.to_string())? != d { return Err("leads through a link".into()); }
    let link = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?.file_type().is_symlink();
    if link || std::fs::canonicalize(p).map_err(|e| e.to_string())? == p { Ok(()) } else { Err("has another name on the disk".into()) }
}

/// Look at all of `p`, and wait a moment for programs that are just ending.
fn vet(p: &Path, app: bool, live: &Live) -> Result<(), String> {
    direct(p)?;
    let link = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?.file_type().is_symlink();
    if link { return Ok(()); } // the link itself moves, never what it points at
    let mut r = Ok(());
    for i in 0..6 {
        if i > 0 { std::thread::sleep(Duration::from_millis(1100)); }
        r = vet::foreign(p, app, live);
        if !r.as_ref().is_err_and(|e: &String| vet::busy(e)) { break; }
    }
    r
}

fn remove(w: &Want, uid: u32, all: &[pkg::Pkg], live: &Live) -> Moved {
    let no = |note: &str| Moved { note: note.into(), ..Default::default() };
    let here = std::fs::symlink_metadata(&w.app).is_ok_and(|m| m.is_dir());
    if w.take || here {
        if !app_place(&w.app) || w.bundle.eq_ignore_ascii_case(crate::BUNDLE_ID) { return no("not an app DocMac may remove"); }
        if !here { return no("no longer exists"); }
        // before anything is stopped, because that would be another app
        if let Err(e) = direct(&w.app) { return no(&e); }
        if bundle_id(&w.app).unwrap_or_default() != w.bundle { return no("the app changed since the list was made"); }
    } else if !w.bundle.is_empty() && apps::find(&["/Applications".into()]).iter().filter_map(|p| bundle_id(p)).any(|i| i.eq_ignore_ascii_case(&w.bundle)) {
        return no("its app is on this Mac, so these files stay");
    }
    if w.take && halt::extension(&w.app) { return no("has a system extension that only Finder can remove"); }
    // only what the receipts say now, whatever the request says
    let mine: Vec<&pkg::Pkg> = pkg::of(&w.app, &w.bundle, all).into_iter().filter(|p| w.pkgs.contains(&p.id)).collect();
    let installed = pkg::payload(&mine, all);
    let daemon = |p: &Path| p.starts_with(service::DAEMONS);
    let services: Vec<service::Service> = w.paths.iter().filter(|p| daemon(p) || p.starts_with(service::AGENTS)).filter_map(|p| service::read(p)).collect();
    let own = |s: &service::Service| family::starts_for(s, &w.app, &w.bundle) || family::same_maker(&s.label, &w.bundle);
    let mut m = Moved::default();
    let mut go: Vec<PathBuf> = vec![];
    for p in &w.paths {
        let known = installed.contains(p);
        // what runs as administrator has to say itself that it is of this app
        let fits = known || if p.starts_with(service::HELPERS) { p.file_name().is_some_and(|n| family::same_maker(&n.to_string_lossy(), &w.bundle)) || services.iter().any(|s| own(s) && s.uses(p)) }
            else if daemon(p) || p.starts_with(service::AGENTS) { services.iter().any(|s| s.file == *p && own(s)) } else { true };
        if !known && !place(p, false) && !plugins::system(p) { m.stayed.push(format!("{}: protected", p.display())); }
        else if !fits { m.stayed.push(format!("{}: does not say that it belongs to this app", p.display())); }
        else { go.push(p.clone()); }
    }
    // A service of the whole Mac must never outlive the program it runs: whoever puts a file in that place later would
    // have it started by the system. So the service goes first, and without it the program stays.
    let every = service::every(Path::new(service::DAEMONS));
    let runs = |p: &Path, go: &[PathBuf]| every.iter().filter(|s| s.file != p && s.uses(p)).find(|s| !go.contains(&s.file)).map(|s| s.label.clone());
    if w.take { if let Some(l) = runs(&w.app, &go) { return no(&format!("its background service {l} has to go with it. Tick that too")); } }
    let held: Vec<(PathBuf, String)> = go.iter().filter_map(|p| Some((p.clone(), runs(p, &go)?))).collect();
    for (p, l) in held { m.stayed.push(format!("{}: the background service {l} needs it", p.display())); go.retain(|x| *x != p); }

    let files: Vec<PathBuf> = go.iter().filter(|p| daemon(p) || p.starts_with(service::AGENTS)).cloned().collect();
    let mut stopped = Stopped::new(&files, uid);
    // the user's side has stopped the helpers of an app that it moves itself
    let mut halted = halt::Halted::default();
    if w.take {
        match halt::stop(&w.app, &w.bundle, uid, &w.stop, true) {
            Ok(h) => { halted = h; live.again(); }
            Err(e) => { let off = stopped.restart(); return no(&(e + &later(&off))); }
        }
    }
    let mut b = quarantine::new_batch_in(Store::Locked, &w.label);
    let take = |b: &mut quarantine::Batch, p: &Path| -> Result<u64, String> {
        vet(p, w.take && p == w.app, live)?;
        let n = walk::usage(p).bytes;
        quarantine::stash(b, p, n).map(|_| n)
    };
    let mut fail = None;
    let (first, rest): (Vec<PathBuf>, Vec<PathBuf>) = go.into_iter().partition(|p| daemon(p));
    // without its service a program can go, so one that stays keeps what it runs
    let mut kept: Vec<&service::Service> = vec![];
    for p in &first {
        match take(&mut b, p) {
            Ok(n) => m.bytes += n,
            Err(e) => { kept.extend(every.iter().filter(|s| s.file == *p)); if w.take && kept.iter().any(|s| s.uses(&w.app)) { fail = Some(e); break; } m.stayed.push(format!("{}: {e}", p.display())); }
        }
    }
    if w.take && fail.is_none() { match take(&mut b, &w.app) { Ok(n) => m.bytes += n, Err(e) => fail = Some(e) } }
    if let Some(e) = fail {
        // all as it was: the services back in their places, and running
        for p in &first { let _ = quarantine::unstash(&mut b, p); }
        quarantine::commit(&b);
        let mut e = e + &later(&stopped.restart()) + &halted.restart(true);
        if !b.entries.is_empty() { e += ". Its background service is in the locked Quarantine, restore it there"; }
        return no(&e);
    }
    for p in &rest {
        if let Some(s) = kept.iter().find(|s| s.uses(p)) { m.stayed.push(format!("{}: the background service {} needs it", p.display(), s.label)); continue; }
        match take(&mut b, p) { Ok(n) => m.bytes += n, Err(e) => m.stayed.push(format!("{}: {e}", p.display())) }
    }
    // macOS should no longer think that it is installed, once nothing of it is. This is not worth a word when it fails
    if w.take {
        for p in mine.iter().filter(|p| pkg::done(p)) { for e in ["plist", "bom"] { let f = Path::new(pkg::RECEIPTS).join(format!("{}.{e}", p.id)); if f.is_file() && direct(&f).is_ok() { let _ = quarantine::stash(&mut b, &f, 0); } } }
    }
    quarantine::commit(&b);
    m.stayed.extend(stopped.restart().into_iter().map(|l| format!("{l}: starts again after a restart")));
    m.ok = w.take || b.entries.iter().any(|e| go_any(&w.paths, &e.orig)) || w.paths.is_empty();
    if !m.ok { m.note = m.stayed.first().cloned().unwrap_or_default(); }
    m
}
fn later(off: &[String]) -> String { if off.is_empty() { String::new() } else { format!(". {} starts again after a restart", off.join(", ")) } }
fn go_any(paths: &[PathBuf], p: &Path) -> bool { paths.iter().any(|x| x == p) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        let ok = |s: &str| place(Path::new(s), false);
        let pkg = |s: &str| place(Path::new(s), true);
        for s in ["/Library/Application Support/com.example.app", "/Library/Application Support/Example/Tool", "/Library/LaunchDaemons/com.example.helper.plist", "/Library/PrivilegedHelperTools/com.example.helper",
            "/Library/Preferences/com.example.app.plist", "/Library/Caches/com.example.app", "/Library/Logs/Example"] { assert!(ok(s) && pkg(s), "{s}"); }
        for s in ["/usr/local/bin/ex", "/usr/local/example", "/usr/local/share/man/man1/ex.1", "/opt/example", "/private/etc/paths.d/example", "/Library/Audio/Plug-Ins/Components/Ex.component", "/Library/Fonts/Ex.ttf",
            "/Library/Application Support/Example/a/b", "/Library/PreferencePanes/Ex.prefPane"] { assert!(!ok(s) && pkg(s), "{s}"); }
        for s in ["/", "/Library", "/Library/Application Support", "/Library/LaunchDaemons", "/Library/Keychains/System.keychain", "/Library/Application Support/Apple", "/Library/Application Support/com.apple.TCC", "/Library/Security/x/y",
            "/Library/Preferences/com.apple.loginwindow.plist", "/Library/LaunchDaemons/com.apple.x.plist", "/Library/Extensions/x.kext", "/Library/SystemExtensions/x", "/Library/DocMac/Quarantine", "/Library/Application Support/DocMac",
            "/Library/Application Support/1Password/x", "/System/Library/x/y", "/usr/bin/ls", "/usr/local", "/usr/local/bin", "/usr/local/share/man", "/usr/local/share/man/man1", "/usr/local/Cellar/x", "/usr/local/Homebrew/x",
            "/opt", "/opt/homebrew", "/opt/homebrew/bin/x", "/opt/local/bin/x", "/etc/hosts", "/private/etc/hosts", "/private/etc/sudoers.d/x", "/private/etc/paths.d", "/Users/me/x/y/z", "/Library/../etc/x/y", "Library/Caches/x",
            "/Library/Audio/Plug-Ins/Components", "/Library/Application Support/.x", "/private/var/db/receipts/x.bom", "/Library/Updates/x/y", "/Library/Managed Preferences/x/y"] { assert!(!ok(s) && !pkg(s), "{s}"); }
    }
    #[test]
    fn app_places() {
        let ok = |s: &str| app_place(Path::new(s));
        assert!(ok("/Applications/X.app") && ok("/Applications/Vendor/X.app"));
        for s in ["/Applications", "/Applications/X.app/Contents/Y.app", "/Applications/a/b/X.app", "/Applications/../X.app", "/System/Applications/X.app", "/Applications/x", "/Users/me/Applications/X.app"] { assert!(!ok(s), "{s}"); }
    }
    #[test]
    fn answers() {
        let a = serde_json::to_string(&Answer::Batches(vec![(3, Ok(Restored { done: 1, kept: 0 })), (4, Err("x".into()))])).unwrap();
        assert!(matches!(answer(&(a + "\n")), Ok(Answer::Batches(v)) if v.len() == 2 && v[0].1.as_ref().unwrap().done == 1));
        assert_eq!(answer(r#"{"no":"why"}"#).unwrap_err(), "why");
        assert!(answer("").is_err());
        assert_eq!(quoted("a'b $(c)"), r"'a'\''b $(c)'");
    }
}
