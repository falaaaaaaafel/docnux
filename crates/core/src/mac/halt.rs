//! The programs of an app that is to be removed: the app itself, and the helpers that stay behind when it was quit.
//!
//! A helper is stopped before its app moves, politely first. The app itself never is: it may hold work that is not
//! saved, so it is only asked to quit. When DocMac cannot tell which of the two a program is, it counts as the app. So
//! does one that shows a window or works in a terminal, and one of another person who is logged in.
use super::sys::{self, Process};
use super::{bundle_id, plist, service};
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Why an app that syncs files is left alone.
pub const SYNC: &str = "Skipped because it syncs files and is still running. Quit it from its menu when it is done";

/// How long a helper may take to end by itself.
const PATIENCE: Duration = Duration::from_secs(10);

/// What runs of an app right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The app itself is open, or a part of it that has windows.
    pub open: bool,
    /// Names of its helpers.
    pub helpers: Vec<String>,
    /// It keeps files the same on several computers, and may not be finished.
    pub sync: bool,
    /// One of its helpers belongs to another user, so only an administrator can stop it.
    pub admin: bool,
}

fn same(a: &Path, b: &Path) -> bool { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() }
fn below(p: &Path, dir: &Path) -> bool { Path::new(&p.to_string_lossy().to_lowercase()).starts_with(dir.to_string_lossy().to_lowercase()) }
fn ext(p: &Path) -> &str { p.extension().and_then(|e| e.to_str()).unwrap_or("") }
/// The bundle that a program is in, no further out than `app`.
fn bundle<'a>(app: &Path, exe: &'a Path) -> Option<&'a Path> { exe.ancestors().skip(1).take_while(|a| !same(a, app)).find(|a| ["app", "appex", "xpc", "systemextension"].contains(&ext(a))) }

/// What the user knows a program as.
pub fn name(exe: &Path) -> String {
    let b = exe.ancestors().skip(1).find(|a| ["app", "appex", "xpc", "systemextension"].contains(&ext(a)));
    b.and_then(|b| b.file_stem()).or(exe.file_name()).unwrap_or_default().to_string_lossy().into_owned()
}

/// The same for a program in `app`, where the name of the app would say nothing about a helper.
fn label(app: &Path, exe: &Path, helper: bool) -> String {
    let b = if helper { bundle(app, exe) } else { Some(bundle(app, exe).unwrap_or(app)) };
    b.and_then(|b| b.file_stem()).or(exe.file_name()).unwrap_or_default().to_string_lossy().into_owned()
}

fn yes(d: &plist::Dictionary, k: &str) -> bool {
    match d.get(k) { Some(v) => v.as_boolean() == Some(true) || v.as_signed_integer() == Some(1) || v.as_string().is_some_and(|s| ["1", "yes", "true"].contains(&s.to_lowercase().as_str())), None => false }
}

/// Do the files of the app say that `exe` works in the background? `None` for the main program means that nothing does.
pub fn background(app: &Path, main: Option<&Path>, exe: &Path) -> bool {
    let Some(main) = main else { return false };
    if same(main, exe) { return false; }
    match bundle(app, exe) {
        Some(b) => match ext(b) {
            // an app inside the app, such as Instruments in Xcode, unless it says that it has no Dock icon
            "app" => plist(&b.join("Contents/Info.plist")).is_some_and(|d| yes(&d, "LSUIElement") || yes(&d, "LSBackgroundOnly")),
            // looked after by macOS
            "systemextension" => false,
            _ => true,
        },
        None => true,
    }
}

/// Does macOS show the program in the Dock? A plain program in an app can be the real app that its main program started.
fn in_dock(pid: i32) -> bool { NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular) }

fn main_of(app: &Path) -> Option<PathBuf> { Some(app.join("Contents/MacOS").join(plist(&app.join("Contents/Info.plist"))?.get("CFBundleExecutable")?.as_string()?)) }

/// Programs without a window that hold work all the same: virtual machines, and an editor that waits in the background.
const WORK: &[&str] = &["vmware-vmx", "vboxheadless", "prl_vm_app", "qemu", "emacs"];
fn works(exe: &Path) -> bool { let n = exe.file_name().unwrap_or_default().to_string_lossy().to_lowercase(); WORK.iter().any(|w| n.starts_with(w)) }

/// Which programs work in a terminal, or keep one open for something else, as a program does that holds your shells.
fn terminals(ps: &str) -> HashMap<i32, bool> {
    let v: Vec<(i32, i32, bool)> = ps.lines().filter_map(|l| { let mut f = l.split_whitespace(); Some((f.next()?.parse().ok()?, f.next()?.parse().ok()?, !f.next()?.starts_with('?'))) }).collect();
    let mut m: HashMap<i32, bool> = v.iter().map(|x| (x.0, x.2)).collect();
    for x in v.iter().filter(|x| x.2) { m.entry(x.1).and_modify(|t| *t = true); }
    m
}

struct Seen { p: Process, owner: u32, helper: bool }
/// Everything that runs from inside `app`, which is where it really is on the disk. `uid` is the person who removes it.
fn inside(app: &Path, uid: u32) -> Option<Vec<Seen>> {
    let v: Vec<Process> = sys::processes()?.into_iter().filter(|p| below(&p.exe, app)).collect();
    if v.is_empty() { return Some(vec![]); }
    let main = main_of(app);
    let terminals = terminals(&crate::scan::run_cmd("/bin/ps", &["-axo", "pid=,ppid=,tty="]).unwrap_or_default());
    let windows = sys::windows();
    Some(v.into_iter().filter_map(|p| {
        let (owner, terminal) = match (sys::owner(p.pid), terminals.get(&p.pid)) {
            (Some(o), Some(t)) => (o, *t),
            _ if sys::program(p.pid).is_none() => return None, // it has just ended
            (o, _) => (o.unwrap_or(u32::MAX), true),
        };
        // an administrator may not be told, and gets a list from the user's side
        let window = windows.as_ref().map_or(crate::paths::uid() != 0, |w| w.contains(&p.pid));
        let helper = (owner == uid || owner == 0) && !terminal && !window && !works(&p.exe) && background(app, main.as_deref(), &p.exe) && !in_dock(p.pid);
        Some(Seen { p, owner, helper })
    }).collect())
}

/// Apps that keep files in step with other computers: never stopped, because a change may still be on its way.
const SYNCS: &[&str] = &["com.google.drivefs", "com.google.googledrive", "com.getdropbox", "com.dropbox", "com.microsoft.onedrive", "com.microsoft.syncreporter", "com.box.", "com.pcloud", "mega.", "com.mega", "nz.mega", "com.nextcloud",
    "com.owncloud", "ch.protonmail.drive", "ch.proton.drive", "me.proton.drive", "com.synology", "com.seafile", "com.resilio", "com.tresorit", "com.infomaniak", "com.insync", "net.syncthing", "com.github.xor-gate.syncthing",
    "com.sync.", "com.yandex.disk", "ru.yandex.desktop.disk", "com.koofr", "io.filen", "com.idrive", "com.sugarsync", "io.mountainduck", "com.backblaze", "com.egnyte", "com.carbonite", "com.arqbackup", "com.adobe.acc", "com.adobe.ccd"];

fn point(appex: &Path) -> String {
    plist(&appex.join("Contents/Info.plist")).and_then(|d| Some(d.get("NSExtension")?.as_dictionary()?.get("NSExtensionPointIdentifier")?.as_string()?.to_lowercase())).unwrap_or_default()
}
pub fn syncs(app: &Path, id: &str) -> bool {
    let id = id.to_lowercase();
    SYNCS.iter().any(|s| id.starts_with(s)) || std::fs::read_dir(app.join("Contents/PlugIns")).into_iter().flatten().flatten().any(|e| ext(&e.path()) == "appex" && point(&e.path()).starts_with("com.apple.fileprovider"))
}
/// Only shows something in Finder or on the desktop, and sends no files. macOS keeps these running after the app is gone.
fn shows_only(app: &Path, exe: &Path) -> bool {
    bundle(app, exe).is_some_and(|b| ext(b) == "appex" && ["com.apple.findersync", "com.apple.widgetkit-extension", "com.apple.quicklook.preview", "com.apple.quicklook.thumbnail"].contains(&point(b).as_str()))
}

/// Does the program say that it is this app, although it runs from somewhere else? macOS does that with an app that was
/// just downloaded, and there can be a second copy.
fn elsewhere(p: &Process, id: &str, called: &str) -> bool {
    let is = |s: Option<&std::ffi::OsStr>| s.is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(called));
    is(p.exe.file_name()) || p.exe.ancestors().skip(1).filter(|a| ["app", "appex", "xpc"].contains(&ext(a))).any(|a| is(a.file_stem()) || !id.is_empty() && bundle_id(a).is_some_and(|i| i.eq_ignore_ascii_case(id)))
}

/// Programs that `but` names are not in the app, and do not count as it either. `None` when macOS does not say what runs.
pub fn look(app: &Path, id: &str, called: &str, but: &dyn Fn(&Path) -> bool) -> Option<State> {
    let real = std::fs::canonicalize(app).ok()?;
    let me = crate::paths::uid();
    let in_app = inside(&real, me)?;
    let mut s = State { open: in_app.iter().any(|x| !x.helper) || sys::processes()?.iter().any(|p| !below(&p.exe, &real) && elsewhere(p, id, called) && !but(&p.exe)), ..Default::default() };
    s.sync = syncs(&real, id) && (s.open || in_app.iter().any(|x| !shows_only(&real, &x.p.exe)));
    s.admin = me != 0 && in_app.iter().any(|x| x.helper && x.owner != me);
    s.helpers = in_app.iter().filter(|x| x.helper).map(|x| label(&real, &x.p.exe, true)).collect();
    s.helpers.sort();
    s.helpers.dedup();
    Some(s)
}

/// Does macOS use a system extension of the app, such as the network filter of a firewall or a VPN? It goes on without its
/// app, and only Finder can take it out. When macOS does not say, the answer is yes.
pub fn extension(app: &Path) -> bool {
    let ids: Vec<String> = std::fs::read_dir(app.join("Contents/Library/SystemExtensions")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| ext(p) == "systemextension")
        .map(|p| bundle_id(&p).unwrap_or_else(|| p.file_stem().unwrap_or_default().to_string_lossy().into_owned())).collect();
    if ids.is_empty() { return false; }
    let said = std::process::Command::new("/usr/bin/systemextensionsctl").arg("list").env("LC_ALL", "C").output();
    said.map_or(true, |o| !o.status.success() || in_use(&String::from_utf8_lossy(&o.stdout), &ids))
}
/// Lines like `* * TEAM com.example.filter (1.0/1) Name [activated enabled]`. One that waits to go does not count.
fn in_use(list: &str, ids: &[String]) -> bool {
    !list.contains("extension(s)") || list.lines().any(|l| ids.iter().any(|i| l.split_whitespace().any(|w| w.eq_ignore_ascii_case(i))) && !l.contains("[terminated waiting to uninstall"))
}

/// Programs that `stop` may end: the helpers that run now.
pub fn helpers(app: &Path) -> Vec<PathBuf> {
    let Ok(real) = std::fs::canonicalize(app) else { return vec![] };
    let mut v: Vec<PathBuf> = inside(&real, crate::paths::uid()).unwrap_or_default().into_iter().filter(|x| x.helper).map(|x| x.p.exe).collect();
    v.sort();
    v.dedup();
    v
}

/// Ask the app to quit, as ⌘Q does. It can still ask about unsaved work, or refuse. A program that macOS does not know
/// as an app, such as a command with the same name in a terminal, cannot be asked and goes on.
pub fn quit(app: &Path, id: &str, called: &str, but: &dyn Fn(&Path) -> bool) {
    let Ok(real) = std::fs::canonicalize(app) else { return };
    let me = crate::paths::uid();
    let list = inside(&real, me).unwrap_or_default().into_iter().filter(|x| !x.helper).map(|x| x.p).chain(sys::processes().unwrap_or_default().into_iter().filter(|p| !below(&p.exe, &real) && elsewhere(p, id, called) && !but(&p.exe)));
    for p in list.filter(|p| sys::owner(p.pid) == Some(me)) {
        if let Some(a) = NSRunningApplication::runningApplicationWithProcessIdentifier(p.pid) { a.terminate(); }
    }
}

/// The number of a program that ended can belong to another one now, so look once more.
fn signal(p: &Process, sig: i32) -> bool { sys::program(p.pid).as_deref() == Some(&p.exe) && unsafe { libc::kill(p.pid, sig) } == 0 }

/// Helpers that were stopped. Those that launchd looks after start again if the app is still in its place at the end.
#[derive(Default)]
pub struct Halted { app: PathBuf, jobs: Vec<(String, String, Option<PathBuf>)>, ended: Vec<String> }
impl Halted {
    /// What to add to the message about the app: the helpers that did not start again, and with `all` also those that only
    /// the app itself can start.
    pub fn restart(&mut self, all: bool) -> String {
        let (jobs, mut ended) = (std::mem::take(&mut self.jobs), std::mem::take(&mut self.ended));
        if std::fs::symlink_metadata(&self.app).is_err() { return String::new(); }
        let off: Vec<String> = jobs.into_iter().filter(|(d, l, f)| !f.as_ref().is_some_and(|f| { service::unloaded(d, l); service::start_in(d, l, f) })).map(|j| j.1).collect();
        let mut s = if off.is_empty() { String::new() } else { format!(". Starts again after you log in: {}", off.join(", ")) };
        if all && !ended.is_empty() { let now: Vec<String> = inside(&self.app, 0).unwrap_or_default().iter().map(|x| label(&self.app, &x.p.exe, true)).collect(); ended.retain(|n| !now.contains(n)); }
        if all && !ended.is_empty() { s += &format!(". Stopped until you open the app again: {}", ended.join(", ")); }
        s
    }
}
impl Drop for Halted { fn drop(&mut self) { self.restart(false); } }

/// End the helpers of `app`, so that it can move. `only` lists the programs that may be ended, as `helpers` gave them; an
/// administrator gets it from the user's side, where macOS tells what has windows. With `moves` the app itself goes, and
/// then nothing of it may be left. `Err` when the app itself runs, or when something does not end.
pub fn stop(app: &Path, id: &str, uid: u32, only: &[PathBuf], moves: bool) -> Result<Halted, String> {
    let real = std::fs::canonicalize(app).map_err(|e| e.to_string())?;
    if crate::paths::uid() == 0 && real != app { return Err("leads through a link".into()); }
    let mut h = Halted { app: real, jobs: vec![], ended: vec![] };
    match end(&mut h, id, uid, only, moves) { Ok(()) => Ok(h), Err(e) => Err(e + &h.restart(true)) }
}

fn end(h: &mut Halted, id: &str, uid: u32, only: &[PathBuf], moves: bool) -> Result<(), String> {
    let real = h.app.clone();
    let root = crate::paths::uid() == 0;
    let sync = syncs(&real, id);
    // when each was asked, and whether that was with a signal
    let mut asked: HashMap<i32, (Instant, bool)> = HashMap::new();
    let mut looked_after: Vec<i32> = vec![];
    let begin = Instant::now();
    loop {
        let mut all = inside(&real, uid).ok_or("cannot tell which apps are open")?;
        if sync && all.iter().any(|x| !shows_only(&real, &x.p.exe)) { return Err(SYNC.into()); }
        if let Some(x) = all.iter().find(|x| !x.helper || root && x.owner != 0 && !only.contains(&x.p.exe)) {
            let n = label(&real, &x.p.exe, x.helper);
            return Err(if x.owner == uid || x.owner == 0 { format!("{n} is open. Quit it first") } else { format!("{n} is open in another account") });
        }
        // what belongs to the system is for the administrator, and does not matter while the app stays
        if !root && moves { if let Some(x) = all.iter().find(|x| x.owner != uid) { return Err(format!("{} runs as administrator. Stop it first", label(&real, &x.p.exe, true))); } }
        all.retain(|x| root || x.owner == uid);
        if all.is_empty() { return Ok(()); }
        let mut late: Vec<String> = all.iter().filter(|x| begin.elapsed() > PATIENCE * 4 || asked.get(&x.p.pid).is_some_and(|a| a.0.elapsed() > PATIENCE + Duration::from_secs(5))).map(|x| label(&real, &x.p.exe, true)).collect();
        if !late.is_empty() { late.sort(); late.dedup(); return Err(format!("{} does not stop", late.join(", "))); }
        let mut jobs: HashMap<i32, (String, String)> = HashMap::new();
        for d in [Some(format!("gui/{uid}")), root.then(|| "system".to_string())].into_iter().flatten() { jobs.extend(service::running(&d).into_iter().map(|(pid, l)| (pid, (d.clone(), l)))); }
        for p in all.iter().map(|x| &x.p) {
            match asked.get(&p.pid).copied() {
                None => match jobs.get(&p.pid) {
                    // launchd would start its own programs again, so it has to end them itself
                    Some((d, l)) if service::valid(l) && !l.starts_with("application.") && !l.starts_with("com.apple.") => {
                        if !h.jobs.iter().any(|j| j.0 == *d && j.1 == *l) { let file = service::file_of(d, l); h.jobs.push((d.clone(), l.clone(), file)); }
                        looked_after.push(p.pid);
                        asked.insert(p.pid, (Instant::now(), true));
                        let _ = service::launchctl(&["bootout", &format!("{d}/{l}")]);
                    }
                    _ => {
                        let n = label(&real, &p.exe, true);
                        if !h.ended.contains(&n) { h.ended.push(n); }
                        // one that macOS knows as an app may have a question. That is a window, and then it counts as open
                        let app = if root { None } else { NSRunningApplication::runningApplicationWithProcessIdentifier(p.pid) };
                        let kindly = app.is_some_and(|a| a.terminate());
                        asked.insert(p.pid, (Instant::now(), !kindly));
                        if !kindly { signal(p, libc::SIGTERM); }
                    }
                },
                Some((t, false)) if t.elapsed() > PATIENCE / 2 => { asked.insert(p.pid, (t, true)); signal(p, libc::SIGTERM); }
                // by force only what is certain to be a background program. A plain one may still be saving something
                Some((t, _)) if t.elapsed() > PATIENCE && (looked_after.contains(&p.pid) || bundle(&real, &p.exe).is_some()) => { signal(p, libc::SIGKILL); }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn system_extensions() {
        let s = "1 extension(s)\n--- com.apple.system_extension.network_extension\nenabled\tactive\tteamID\tbundleID (version)\tname\t[state]\n*\t*\tABCDE12345\tcom.example.filter (6.1/7171)\tExample Filter\t[activated enabled]\n\t\tABCDE12345\tcom.example.old (1/1)\tOld\t[terminated waiting to uninstall on reboot]\n";
        let has = |id: &str| in_use(s, &[id.to_string()]);
        assert!(has("com.example.filter") && has("com.example.Filter") && !has("com.example") && !has("com.example.old"));
        assert!(!in_use("0 extension(s)\n", &["com.example.filter".into()]) && in_use("", &["com.example.filter".into()]));
    }
    #[test]
    fn terminals_and_work() {
        let t = terminals("    1     0 ??\n  300     1 ??\n  301   300 ttys004\n  302   301 ttys004\n  400     1 ??\n");
        assert!(!t[&1] && t[&300] && t[&301] && t[&302] && !t[&400] && !t.contains_key(&5));
        assert!(works(Path::new("/x/VMware-vmx")) && works(Path::new("/x/Emacs-arm64-11")) && !works(Path::new("/emacs/crashpad")));
    }
    #[test]
    fn helpers_and_the_app() {
        let app = std::env::temp_dir().join(format!("docmac-halt-{}", std::process::id())).join("Ex.app");
        let put = |b: &str, k: &str| { let d = app.join(b).join("Contents"); fs::create_dir_all(&d).unwrap(); fs::write(d.join("Info.plist"), format!(r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Main</string>{k}</dict></plist>"#)).unwrap(); };
        put("", "");
        put("Contents/Helpers/Bar.app", "<key>LSUIElement</key><true/>");
        put("Contents/Helpers/Old.app", "<key>LSBackgroundOnly</key><string>1</string>");
        put("Contents/Applications/Editor.app", "");
        put("Contents/PlugIns/W.appex", "<key>NSExtension</key><dict><key>NSExtensionPointIdentifier</key><string>com.apple.FinderSync</string></dict>");
        let main = main_of(&app).unwrap();
        let is = |s: &str| background(&app, Some(&main), &app.join(s));
        for s in ["Contents/Helpers/Bar.app/Contents/MacOS/Bar", "Contents/Helpers/Old.app/Contents/MacOS/Old", "Contents/PlugIns/W.appex/Contents/MacOS/W", "Contents/XPCServices/S.xpc/Contents/MacOS/S", "Contents/MacOS/crashpad"] { assert!(is(s), "{s}"); }
        // the disk takes upper and lower case for the same
        for s in ["Contents/MacOS/Main", "Contents/MacOS/main", "Contents/Applications/Editor.app/Contents/MacOS/Editor", "Contents/Library/SystemExtensions/n.systemextension/Contents/MacOS/n"] { assert!(!is(s), "{s}"); }
        assert!(!background(&app, None, &app.join("Contents/MacOS/x")), "without a main program everything counts as the app");
        assert!(shows_only(&app, &app.join("Contents/PlugIns/W.appex/Contents/MacOS/W")) && !shows_only(&app, &main) && !syncs(&app, "com.example.ex"));
        put("Contents/PlugIns/F.appex", "<key>NSExtension</key><dict><key>NSExtensionPointIdentifier</key><string>com.apple.fileprovider-nonui</string></dict>");
        assert!(syncs(&app, "com.example.ex") && syncs(Path::new("/x"), "com.google.drivefs") && !syncs(Path::new("/x"), "com.google.Chrome"));
        assert_eq!(name(&app.join("Contents/Helpers/Bar.app/Contents/MacOS/x")), "Bar");
        assert!(label(&app, &app.join("Contents/MacOS/crashpad"), true) == "crashpad" && label(&app, &main, false) == "Ex");
        assert_eq!(name(Path::new("/usr/libexec/tccd")), "tccd");
        fs::remove_dir_all(app.parent().unwrap()).unwrap();
    }
}
