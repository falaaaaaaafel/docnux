//! Uninstaller: the apps in Applications, and what they leave behind.
use super::mac::{self, admin::{self, Answer, Moved, Request, Want}, brew, family::{self, Who}, halt::{self, Halted}, live, package, pkg, plugins, service::{self, Stopped}, sys, trashed, vet, Gate};
use super::uninstall::{By, Done, Job, Part};
use super::{config::Config, distro::Distro, fmt, ignore, paths, quarantine, walk};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    App,
    /// Installed with Homebrew, so Homebrew has to remove it. `id` is the name of the cask.
    Cask,
    /// Not yours to move, so macOS asks for an administrator password.
    Admin,
    /// Not there any more; only its files are.
    Gone,
    /// Something that other programs load, see `plugins`. Its only part is the plug-in itself.
    Plugin(u8),
}

#[derive(Clone, Debug)]
pub struct App {
    pub name: String, pub id: String, pub kind: Kind, pub bytes: u64, pub desc: String, pub path: PathBuf, pub bundle: String,
    /// When it was last opened, as far as macOS knows. 0 is never.
    pub used: i64,
    /// Not opened for half a year.
    pub idle: bool,
    /// Who signed it.
    pub maker: String,
    /// Came from the App Store.
    pub store: bool,
}
impl App {
    /// Tells it apart from every other app in the list.
    /// Is it an app that is there, and can be open?
    fn whole(&self) -> bool { !matches!(self.kind, Kind::Gone | Kind::Plugin(_)) }
    pub fn key(&self) -> String { if self.kind == Kind::Gone { format!("gone:{}", self.bundle) } else { self.path.to_string_lossy().into_owned() } }
}

const IDLE: i64 = 180 * 86400;

pub fn dirs() -> Vec<PathBuf> { vec![PathBuf::from("/Applications"), paths::home().join("Applications")] }

/// Every app in `dirs`, and one folder deeper (/Applications/Utilities, /Applications/Adobe …). Nothing inside an app.
pub fn find(dirs: &[PathBuf]) -> Vec<PathBuf> {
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

/// Every app that can be looked after here.
pub fn all() -> Vec<PathBuf> { find(&dirs()) }

/// Can this user move the app away? The folder it is in must be ours to write, and the app itself must be ours.
fn ours(p: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let writable = |d: &Path| std::ffi::CString::new(d.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 });
    p.parent().is_some_and(writable) && std::fs::symlink_metadata(p).is_ok_and(|m| m.uid() == paths::uid() && !sys::locked(&m))
}

/// Neither the app nor its place is on the ignore list.
pub fn free(a: &App) -> Result<(), String> {
    let l = ignore::now();
    mac::left_alone(&a.path, &l)?;
    if l.app(&a.bundle) { Err("is on your ignore list".into()) } else { Ok(()) }
}

pub fn list(_: &Distro) -> Vec<App> { list_in(&dirs()) }

pub fn list_in(dirs: &[PathBuf]) -> Vec<App> {
    let casks = brew::casks();
    let mut v: Vec<App> = find(dirs).into_par_iter().filter_map(|p| describe(p, &casks)).filter(|a| free(a).is_ok()).map(|a| App { bytes: walk::usage(&a.path).bytes, ..a }).collect();
    let now = fmt::now();
    v.par_iter_mut().for_each(|a| {
        let Some(used) = opened(&a.path) else { return };
        a.used = used;
        // one that was never opened counts from the day it came here
        let since = if used > 0 { used } else { std::fs::symlink_metadata(&a.path).map_or(now, |m| m.ctime()) };
        a.idle = now - since > IDLE;
        // first, because a narrow window cuts the end off
        a.desc = format!("{} · {}", if used > 0 { format!("Opened {}", fmt::age(((now - used).max(0) as f32) / 86400.0)) } else { "Never opened".into() }, a.desc);
    });
    let signed: Vec<(String, String)> = v.par_iter().map(|a| signer(&a.path)).collect();
    // the App Store signs with a name of its own, but the number of the maker stays the same
    let names: HashMap<&str, &str> = signed.iter().filter(|(n, t)| !n.is_empty() && !t.is_empty()).map(|(n, t)| (t.as_str(), n.as_str())).collect();
    for (a, (name, team)) in v.iter_mut().zip(&signed) {
        a.maker = if a.bundle.to_lowercase().starts_with("com.apple.") { "Apple".into() } else if !name.is_empty() { name.clone() } else { names.get(team.as_str()).map_or(String::new(), |n| n.to_string()) };
    }
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

/// Name and number of the maker, from the signature. Only shown, never trusted.
fn signer(app: &Path) -> (String, String) {
    let o = std::process::Command::new("/usr/bin/codesign").args(["-dv", "--verbose=2"]).arg(app).env("LC_ALL", "C").output().map(|o| String::from_utf8_lossy(&o.stderr).into_owned()).unwrap_or_default();
    signed_by(&o)
}
fn signed_by(s: &str) -> (String, String) {
    let of = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
    let team = of("TeamIdentifier=");
    let name = of("Authority=Developer ID Application: ");
    (name.strip_suffix(&format!(" ({team})")).unwrap_or(&name).to_string(), if team == "not set" { String::new() } else { team })
}

/// When the app was last opened, from Spotlight; 0 is never. `None` when Spotlight does not know the app, or does not answer.
fn opened(app: &Path) -> Option<i64> {
    let ask = |what: &str| { let o = std::process::Command::new("/usr/bin/mdls").args(["-raw", "-name", what]).arg(app).env("LC_ALL", "C").output().ok()?; Some(String::from_utf8_lossy(&o.stdout).trim().to_string()) };
    match when(&ask("kMDItemLastUsedDate")?) { None => ask("kMDItemContentType")?.starts_with("com.apple.application").then_some(0), t => t }
}

/// "2026-01-31 09:30:00 +0000" as seconds since 1970.
fn when(s: &str) -> Option<i64> {
    let n: Vec<i64> = s.trim().split([' ', '-', ':', '+']).filter(|x| !x.is_empty()).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [y, m, d, h, min, sec, 0] = n[..] else { return None };
    if !(1970..3000).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
    Some(fmt::days(y, m, d) * 86400 + h * 3600 + min * 60 + sec)
}

/// The app at `p`, without its size. `None` for DocMac itself and for what belongs to macOS.
pub fn describe(p: PathBuf, casks: &HashMap<PathBuf, String>) -> Option<App> {
    let bundle = mac::bundle_id(&p).unwrap_or_default();
    if bundle == crate::BUNDLE_ID { return None; }
    // Safari and the like belong to macOS
    if std::fs::symlink_metadata(&p).map_or(true, |m| sys::locked(&m)) && bundle.starts_with("com.apple.") { return None; }
    let info = mac::plist(&p.join("Contents/Info.plist")).unwrap_or_default();
    let version = info.get("CFBundleShortVersionString").and_then(|v| v.as_string()).unwrap_or("").to_string();
    let (kind, id) = match casks.get(&p) { Some(t) => (Kind::Cask, t.clone()), None if ours(&p) => (Kind::App, bundle.clone()), None => (Kind::Admin, bundle.clone()) };
    let desc = [version.as_str(), bundle.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
    let store = p.join("Contents/_MASReceipt/receipt").is_file();
    Some(App { name: p.file_stem()?.to_string_lossy().into_owned(), id, kind, bytes: 0, desc, path: p, bundle, used: 0, idle: false, maker: String::new(), store })
}

/// Everything that belongs to the app, and why DocMac thinks so. Only what is certain is ticked.
pub fn parts(a: &App) -> Vec<Part> { parts_in(a, &dirs()) }
pub fn parts_in(a: &App, dirs: &[PathBuf]) -> Vec<Part> {
    if !family::usable(&a.bundle) { return vec![]; }
    let rest: Vec<Who> = find(dirs).into_par_iter().filter(|p| *p != a.path).map(|p| family::who(&p)).collect();
    let mut v = family::parts(&family::who(&a.path), &rest);
    v.retain(|p| mac::offered(&p.path));
    v
}

/// Files in ~/Library that belong to no app any more, by the identifier of the app that left them.
pub fn gone(apps: &[App]) -> Vec<(App, Vec<Part>)> { gone_at(apps, fmt::now()) }
/// The same, with the clock as a parameter for tests.
pub fn gone_at(apps: &[App], now: i64) -> Vec<(App, Vec<Part>)> {
    let mut here: HashSet<String> = apps.iter().map(|a| a.bundle.clone()).collect();
    // what runs is here, wherever it is kept
    let Some(running) = live::running() else { return vec![] };
    here.extend(running);
    // an app can be anywhere, so ask Spotlight as well, and look where apps are often left
    let spot = crate::scan::run_cmd("/usr/bin/mdfind", &["kMDItemContentType == 'com.apple.application-bundle'"]).unwrap_or_default();
    let mut places: HashSet<PathBuf> = spot.lines().map(PathBuf::from).collect();
    let h = paths::home();
    places.extend(find(&["/Applications", "/System/Applications", "/System/Library/CoreServices", "/Library", "/opt", "/usr/local"].map(PathBuf::from)));
    places.extend(find(&[h.join("Applications"), h.join("Downloads"), h.join("Desktop"), h.join("Documents")]));
    here.extend(places.into_par_iter().filter_map(|p| mac::bundle_id(&p)).collect::<Vec<_>>());
    for d in [service::own(), service::AGENTS.into(), service::DAEMONS.into()] { here.extend(service::list(&d).into_iter().map(|s| s.label)); }
    let here: Vec<String> = here.into_iter().filter(|i| i.contains('.')).collect();
    family::gone(&here, 30, now).into_iter().filter_map(|(id, mut parts)| {
        parts.retain(|p| mac::offered(&p.path));
        if parts.is_empty() || ignore::now().app(&id) { return None; }
        let newest = parts.iter().map(|p| walk::usage(&p.path).newest).max().unwrap_or(0);
        let desc = format!("{} · last changed {}", match parts.len() { 1 => "1 item".into(), n => format!("{n} items") }, fmt::age(((now - newest).max(0) as f32) / 86400.0));
        Some((App { name: id.clone(), id: id.clone(), kind: Kind::Gone, bytes: parts.iter().map(|p| p.bytes).sum(), desc, path: PathBuf::new(), bundle: id, used: newest, idle: false, maker: String::new(), store: false }, parts))
    }).collect()
}

/// Does removing it need an administrator password?
pub fn needs_admin(j: &Job) -> bool { by_admin(j) || j.parts.iter().any(|p| p.admin) }

/// Does an administrator have to move the app itself? Also when a helper of it runs that only an administrator can stop.
fn by_admin(j: &Job) -> bool { !j.reset && (j.app.kind == Kind::Admin || j.app.kind == Kind::App && state(j).is_some_and(|s| s.admin)) }

/// What the ticked services run. They are stopped before their files move.
fn services(j: &Job) -> Vec<PathBuf> { j.parts.iter().filter(|p| p.by == By::Service).flat_map(|p| [Some(p.path.clone()), service::read(&p.path).and_then(|s| s.program)]).flatten().collect() }
/// What runs of the app right now. `None` when macOS does not say, or when there is no app.
pub fn state(j: &Job) -> Option<halt::State> {
    let (a, s) = (&j.app, services(j));
    if !a.whole() { None } else { halt::look(&a.path, &a.bundle, &a.name, &|exe| s.iter().any(|x| x == exe)) }
}
/// Ask the app to quit, as ⌘Q does.
pub fn quit(j: &Job) {
    let (a, s) = (&j.app, services(j));
    if a.whole() { halt::quit(&a.path, &a.bundle, &a.name, &|exe| s.iter().any(|x| x == exe)); }
}

const FINDER: &str = "Skipped because it has a system extension that only Finder can remove. Move the app to the Trash in Finder, then look for its leftovers here";
/// Can only Finder remove the app completely?
pub fn needs_finder(j: &Job) -> bool { !j.reset && j.app.whole() && halt::extension(&j.app.path) }

const OPEN: &str = "Skipped because it is open. Quit it first";
/// Is it only helpers that run, which DocMac may stop?
fn closed(j: &Job) -> Result<halt::State, String> {
    let s = state(j).ok_or("cannot tell which apps are open")?;
    if s.sync { Err(halt::SYNC.into()) } else if s.open { Err(OPEN.into()) } else { Ok(s) }
}

/// Remove the apps, or only the parts of a job that is a reset. Apps that are open are left alone.
pub fn remove(jobs: Vec<Job>, cfg: &Config, _: &Distro) -> Vec<Done> { remove_in(&jobs, cfg, &dirs(), &|r, why| admin::call(r, why)) }

type Ask<'a> = &'a dyn Fn(&Request, &str) -> Result<Answer, String>;

/// `ask` runs a request as administrator. It is called once at most, and not at all when nothing needs it.
pub fn remove_in(jobs: &[Job], cfg: &Config, dirs: &[PathBuf], ask: Ask) -> Vec<Done> {
    trashed::ours();
    let out = remove_now(jobs, cfg, dirs, ask);
    trashed::ours();
    out
}
fn remove_now(jobs: &[Job], cfg: &Config, dirs: &[PathBuf], ask: Ask) -> Vec<Done> {
    let gate = Gate::new();
    let casks = brew::casks();
    let mut out: Vec<Option<Done>> = jobs.iter().map(|j| check(j, dirs, &casks, &gate).err().map(|e| Done::no(j, e))).collect();
    if cfg.dry_run {
        return jobs.iter().zip(out).map(|(j, o)| o.unwrap_or_else(|| Done { name: j.app.name.clone(), ok: true, note: "Would be removed".into(), freed: j.bytes(), quarantined: 0 })).collect();
    }
    let brewed = |j: &Job| j.app.kind == Kind::Cask && !j.reset;
    // Homebrew first: what it takes along is not left for the administrator. What needs a password there waits for the end
    let mut later = vec![];
    for (i, j) in jobs.iter().enumerate().filter(|(_, j)| brewed(j)) {
        if out[i].is_some() { continue; }
        if brew::asks(&j.app.id) || !ours(&j.app.path) { later.push(i); continue; }
        let mut h = match halt::stop(&j.app.path, &j.app.bundle, paths::uid(), &[], true) { Ok(h) => h, Err(e) => { out[i] = Some(Done::no(j, e)); continue; } };
        match brew::uninstall(&j.app.id) { Ok(()) => {}, Err(e) if e == brew::PASSWORD => later.push(i), Err(e) => out[i] = Some(Done::no(j, e + &h.restart(true))) }
    }
    let now: Vec<usize> = (0..jobs.len()).filter(|i| out[*i].is_none() && !later.contains(i)).collect();
    finish(jobs, &now, &mut out, &gate, ask);
    // these had to wait, so look again, and leave their helpers off until Terminal is done
    let mut halted: Vec<(usize, Halted)> = vec![];
    later.retain(|i| match closed(&jobs[*i]).and_then(|_| halt::stop(&jobs[*i].app.path, &jobs[*i].app.bundle, paths::uid(), &[], true)) {
        Ok(h) => { halted.push((*i, h)); true }
        Err(e) => { out[*i] = Some(Done::no(&jobs[*i], e)); false }
    });
    if !later.is_empty() {
        let names: Vec<String> = later.iter().map(|i| jobs[*i].app.id.clone()).collect();
        let said = brew::in_terminal(&names, Duration::from_secs(900));
        later.retain(|i| {
            let there = std::fs::symlink_metadata(&jobs[*i].app.path).is_ok();
            if there { out[*i] = Some(Done::no(&jobs[*i], said.clone().err().unwrap_or("Homebrew did not remove it".into()))); }
            !there
        });
        for (i, h) in &mut halted { let s = h.restart(true); if let Some(d) = &mut out[*i] { d.note += &s; } }
        finish(jobs, &later, &mut out, &gate, ask);
    }
    jobs.iter().zip(out).map(|(j, o)| o.unwrap_or_else(|| Done::no(j, "not done"))).collect()
}

/// May this job begin?
fn check(j: &Job, dirs: &[PathBuf], casks: &HashMap<PathBuf, String>, gate: &Gate) -> Result<(), String> {
    let a = &j.app;
    free(a)?;
    // the list can have changed since the files were ticked
    if j.parts.iter().any(|p| !mac::offered(&p.path)) { return Err("a file of it is on your ignore list".into()); }
    if let Kind::Plugin(_) = a.kind { return if j.reset { plugins::check(a, &j.parts) } else { Err("not an app DocMac may remove".into()) }; }
    if a.kind == Kind::Gone {
        if !j.reset || j.parts.is_empty() { return Err("there is nothing to remove".into()); }
        let running = live::running().ok_or("cannot tell which apps are open")?;
        // it can have been installed again since the list was made
        if find(dirs).iter().filter_map(|p| mac::bundle_id(p)).any(|i| i.eq_ignore_ascii_case(&a.bundle)) || trashed::copy(&a.bundle) { return Err("its app is on this Mac, so these files stay".into()); }
        return if running.iter().any(|r| family::below(r, &a.bundle)) { Err("Skipped because a program with this name is open".into()) } else { Ok(()) };
    }
    if a.path.extension().map_or(true, |e| e != "app") || !dirs.iter().any(|d| a.path.starts_with(d) && a.path != *d) || a.bundle == crate::BUNDLE_ID { return Err("not an app DocMac may remove".into()); }
    // what is there now must still be the app that was picked
    if std::fs::symlink_metadata(&a.path).is_err() { return Err("no longer exists".into()); }
    if mac::bundle_id(&a.path).unwrap_or_default() != a.bundle { return Err("the app changed since the list was made".into()); }
    if needs_finder(j) { return Err(FINDER.into()); }
    let now = closed(j)?;
    if j.reset { return Ok(()); }
    // Homebrew would delete it under a program that goes on, and the administrator part works only in Applications
    let place = admin::app_place(&a.path);
    if now.admin && (a.kind == Kind::Cask || !place) { return Err("a part of it runs as administrator, and DocMac cannot stop that here. Stop it first, or use the uninstaller of the app".into()); }
    if a.kind == Kind::Admin && !place { return Err("only an administrator can move it, and DocMac does that only in the Applications folder".into()); }
    // whoever puts another program in the place of this app later would have it started by the system
    if let Some(s) = service::every(Path::new(service::DAEMONS)).iter().find(|s| s.uses(&a.path) && !j.parts.iter().any(|p| p.path == s.file)) {
        return Err(format!("its background service {} has to go with it. Tick that too", s.label));
    }
    // Homebrew removes everything the cask brought, and the question named one app
    if a.kind == Kind::Cask && casks.iter().filter(|(p, t)| **t == a.id && p.extension().is_some_and(|e| e == "app")).count() > 1 {
        return Err(format!("Homebrew would remove other apps with it. Remove them in Terminal: brew uninstall --cask {}", a.id));
    }
    // look before anything of it moves, and before anyone types a password. An administrator looks again by itself, and
    // sees more. Its helpers and its ticked services do not count, because they are stopped first
    let real = std::fs::canonicalize(&a.path).map_err(|e| e.to_string())?;
    let services = services(j);
    let but = |exe: &Path| exe.starts_with(&real) || services.iter().any(|s| s == exe);
    if a.kind == Kind::App { gate.app_but(&a.path, &but) } else { gate.app_users(&a.path, &but) }
}

/// Move what is left to move of these jobs: first with the administrator, then the rest. When the administrator part of
/// an app fails, nothing else of that app is touched.
fn finish(jobs: &[Job], some: &[usize], out: &mut [Option<Done>], gate: &Gate, ask: Ask) {
    let brewed = |j: &Job| j.app.kind == Kind::Cask && !j.reset;
    // a service of the whole Mac and its app go together or not at all, so then the administrator moves both
    let daemon = |j: &Job| j.app.kind == Kind::App && !j.reset && admin::app_place(&j.app.path) && j.parts.iter().any(|p| p.admin && p.path.starts_with(service::DAEMONS));
    let root: HashMap<usize, bool> = some.iter().map(|i| (*i, by_admin(&jobs[*i]) || daemon(&jobs[*i]))).collect();
    let need: Vec<usize> = some.iter().copied().filter(|i| {
        let j = &jobs[*i];
        // Homebrew may have taken them already
        root[i] || j.parts.iter().any(|p| p.admin && std::fs::symlink_metadata(&p.path).is_ok())
    }).collect();
    // agents in your own Library stop before their app moves, and start again when it stays
    let agents = |j: &Job| -> Vec<PathBuf> { j.parts.iter().filter(|p| p.path.starts_with(service::own())).map(|p| p.path.clone()).collect() };
    let mut stopped: Vec<(usize, Stopped)> = some.iter().map(|i| (*i, agents(&jobs[*i]))).filter(|(_, v)| !v.is_empty()).map(|(i, v)| (i, Stopped::new(&v, paths::uid()))).collect();
    // An administrator stops the helpers of the apps it moves, once the password is there. The others stop now
    let mut halted: Vec<(usize, Halted)> = vec![];
    for i in some.iter().copied().filter(|i| !root[i]) {
        let j = &jobs[i];
        if !j.app.whole() || brewed(j) { continue; }
        match halt::stop(&j.app.path, &j.app.bundle, paths::uid(), &[], !j.reset) { Ok(h) => halted.push((i, h)), Err(e) => out[i] = Some(Done::no(j, e)) }
    }
    gate.again();
    let some: Vec<usize> = some.iter().copied().filter(|i| out[*i].is_none()).collect();
    let need: Vec<usize> = need.into_iter().filter(|i| out[*i].is_none()).collect();
    let mut moved: HashMap<usize, Moved> = HashMap::new();
    if !need.is_empty() {
        let all = if need.iter().any(|i| jobs[*i].parts.iter().any(|p| p.by == By::Installer || p.by == By::Shared)) || need.iter().any(|i| !jobs[*i].reset) { pkg::all().unwrap_or_default() } else { Default::default() };
        let wants = need.iter().map(|i| {
            let j = &jobs[*i];
            // a plug-in stands for itself; there is no app that it would have to fit
            let (app, bundle) = if let Kind::Plugin(_) = j.app.kind { Default::default() } else { (j.app.path.clone(), j.app.bundle.clone()) };
            Want { label: j.app.name.clone(), app, bundle, take: root[i], stop: if root[i] { halt::helpers(&j.app.path) } else { vec![] }, paths: j.parts.iter().filter(|p| p.admin).map(|p| p.path.clone()).collect(),
                pkgs: if j.reset { vec![] } else { pkg::of(&j.app.path, &j.app.bundle, &all).iter().map(|p| p.id.clone()).collect() } }
        }).collect();
        let names: Vec<&str> = need.iter().map(|i| jobs[*i].app.name.as_str()).collect();
        let why = format!("DocMac wants to move {} to its locked Quarantine.", if names.len() > 4 { format!("{} apps and their files", names.len()) } else { names.join(", ") });
        let r = match ask(&Request::Remove { uid: paths::uid(), wants }, &why) { Ok(Answer::Moved(v)) if v.len() == need.len() => Ok(v), Ok(_) => Err("no answer".to_string()), Err(e) => Err(e) };
        match r {
            Ok(v) => moved.extend(need.iter().copied().zip(v)),
            // it can have moved some of them before it ended
            Err(e) => moved.extend(need.iter().map(|i| { let j = &jobs[*i]; (*i, if root[i] && std::fs::symlink_metadata(&j.app.path).is_err() { Moved { ok: true, bytes: j.app.bytes, stayed: vec![e.clone()], ..Default::default() } } else { Moved { note: e.clone(), ..Default::default() } }) })),
        }
    }
    for i in some.iter().copied() {
        let j = &jobs[i];
        let m = moved.remove(&i);
        if let Some(m) = m.as_ref().filter(|m| !m.ok) {
            // the app itself is gone already when Homebrew removed it, so go on with the rest
            if !brewed(j) { out[i] = Some(Done::no(j, app_management(&m.note))); continue; }
        }
        out[i] = Some(own_part(j, m, root[&i], gate));
    }
    for (i, h) in &mut halted {
        let s = h.restart(out[*i].as_ref().is_some_and(|d| !d.ok));
        if let Some(d) = &mut out[*i] { d.note += &s; }
    }
    for (i, s) in &mut stopped {
        for l in s.restart() { if let Some(d) = &mut out[*i] { d.note += &format!(". {l} starts again after you log in"); } }
    }
}

fn app_management(e: &str) -> String { if e.starts_with("macOS does not allow it") { "macOS does not allow it. Turn on DocMac in System Settings > Privacy & Security > App Management".into() } else { e.into() } }

/// A program that was just stopped can still hold a file for a moment.
fn patient(gate: &Gate, look: impl Fn() -> Result<(), String>) -> Result<(), String> {
    for _ in 0..4 {
        match look() { Err(e) if vet::busy(&e) => { std::thread::sleep(Duration::from_millis(700)); gate.again(); } r => return r }
    }
    look()
}

/// The part that needs no administrator: the app, unless it moved already, and what it keeps in the home folder.
fn own_part(j: &Job, root: Option<Moved>, by_admin: bool, gate: &Gate) -> Done {
    let a = &j.app;
    // typing a password takes a while, and the app may have been opened again
    let no = |e: String| Done::no(j, if root.as_ref().is_some_and(|m| m.ok && m.bytes > 0) { e + ". What it had in /Library is in the locked Quarantine. Restore it there" } else { e });
    if !by_admin && a.whole() && a.path.exists() { if let Err(e) = closed(j) { return no(e); } }
    let mut stayed: Vec<String> = vec![];
    let (mut freed, mut held) = (0, 0);
    if let Some(m) = &root { stayed.extend(m.stayed.iter().cloned()); if !m.ok && m.stayed.is_empty() { stayed.push(m.note.clone()); } freed += m.bytes; held += m.bytes; }
    let mut b = quarantine::new_batch(&a.name);
    match a.kind {
        _ if j.reset => {}
        Kind::Cask => freed += a.bytes,
        Kind::App if !by_admin => {
            if let Err(e) = patient(gate, || gate.app(&a.path)).and_then(|_| quarantine::stash(&mut b, &a.path, a.bytes)) { quarantine::commit(&b); return no(app_management(&e)); }
            freed += a.bytes; held += a.bytes;
        }
        _ => {}
    }
    for p in j.parts.iter().filter(|p| !p.admin && std::fs::symlink_metadata(&p.path).is_ok()) {
        match patient(gate, || gate.leftover(&p.path)).and_then(|_| quarantine::stash(&mut b, &p.path, p.bytes)) {
            Ok(()) => { freed += p.bytes; held += p.bytes; }
            Err(e) => stayed.push(format!("{}: {e}", p.path.display())),
        }
    }
    quarantine::commit(&b);
    // macOS remembers settings, and would write the old ones again when the app starts
    if j.reset && a.whole() { let _ = std::process::Command::new("/usr/bin/killall").args(["-u", &paths::uid().to_string(), "cfprefsd"]).stderr(std::process::Stdio::null()).status(); }
    let mut note: String = match a.kind { _ if j.reset => "Moved to Quarantine", Kind::Cask if held > 0 => "Removed by Homebrew, its files moved to Quarantine", Kind::Cask => "Removed by Homebrew", _ => "Moved to Quarantine" }.into();
    if j.reset && held == 0 && !stayed.is_empty() { return no(stayed.remove(0)); }
    if let Some(first) = stayed.first() { note += &format!(". {} stayed: {first}", if stayed.len() == 1 { "1 item".into() } else { format!("{} items", stayed.len()) }); }
    Done { name: a.name.clone(), ok: true, note, freed, quarantined: held }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn makers() {
        assert_eq!(signed_by("Executable=/x\nAuthority=Developer ID Application: Mozilla Corporation (43AQ936H96)\nAuthority=Apple Root CA\nTeamIdentifier=43AQ936H96\n"), ("Mozilla Corporation".into(), "43AQ936H96".into()));
        assert_eq!(signed_by("Authority=Apple Mac OS Application Signing\nTeamIdentifier=BQR82RBBHL\n"), (String::new(), "BQR82RBBHL".into()));
        assert_eq!(signed_by("Signature=adhoc\nTeamIdentifier=not set\n"), Default::default());
    }
    #[test]
    fn dates() {
        assert_eq!(when("1970-01-01 00:00:00 +0000"), Some(0));
        assert_eq!(when("2024-02-29 12:30:05 +0000"), Some(1709209805));
        assert_eq!(when("2026-12-24 00:00:00 +0000"), Some(1798070400));
        assert_eq!(when("(null)"), None);
    }
}
