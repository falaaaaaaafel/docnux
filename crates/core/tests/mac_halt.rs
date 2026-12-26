//! Programs of an app that is removed: helpers are stopped, the app itself is only asked. It opens windows and registers
//! background programs, so only the runners of GitHub set DOCMAC_ROOT_TEST.
#![cfg(target_os = "macos")]
use docnux_core::mac::{access, halt};
use docnux_core::uninstall::{By, Job, Part};
use docnux_core::{apps, config::Config};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const LABEL: &str = "org.docmactrial.halt.agent";

/// Not a test of its own: a helper. With DOCMAC_STUBBORN it does not listen.
#[test]
#[ignore]
fn sleeper() {
    if std::env::var_os("DOCMAC_STUBBORN").is_some() { unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN); } }
    std::thread::sleep(Duration::from_secs(600));
}

/// A program with a Dock icon, that refuses to quit as long as the file in its first argument is there. A second argument
/// takes the icon away, and "window" shows a window.
const WINDOWS: &str = r#"
import AppKit
class D: NSObject, NSApplicationDelegate {
    func applicationShouldTerminate(_ s: NSApplication) -> NSApplication.TerminateReply { FileManager.default.fileExists(atPath: CommandLine.arguments[1]) ? .terminateCancel : .terminateNow }
}
let d = D(), a = NSApplication.shared
a.delegate = d
let more = CommandLine.arguments.dropFirst(2).first
a.setActivationPolicy(more == nil ? .regular : .accessory)
let w = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 300, height: 200), styleMask: [.titled], backing: .buffered, defer: false)
if more == "window" { w.orderFrontRegardless() }
a.run()
"#;

struct Run(Child);
impl Run {
    fn new(exe: &Path, stubborn: bool) -> Run { let mut c = Command::new(exe); c.args(["--ignored", "--exact", "sleeper"]); if stubborn { c.env("DOCMAC_STUBBORN", "1"); } Run(c.spawn().unwrap()) }
    fn alive(&mut self) -> bool { self.0.try_wait().unwrap().is_none() }
}
impl Drop for Run { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }

struct Trial { h: PathBuf, app: PathBuf, windows: PathBuf }
impl Trial {
    fn exe(&self, p: &str, from: &Path) -> PathBuf { let p = self.app.join(p); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::copy(from, &p).unwrap(); fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap(); p }
    fn info(&self, b: &str, id: &str, exe: &str, more: &str) {
        let d = self.app.join(b).join("Contents");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("Info.plist"), format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleExecutable</key><string>{exe}</string><key>CFBundlePackageType</key><string>APPL</string>{more}</dict></plist>"#)).unwrap();
    }
    /// An app with a helper in the menu bar and a plain one.
    fn fill(&self, id: &str) {
        let _ = fs::remove_dir_all(&self.app);
        self.info("", id, "Main", "");
        self.exe("Contents/MacOS/Main", &self.windows);
        self.info("Contents/Helpers/Trial Bar.app", "org.docmactrial.halt.bar", "bar", "<key>LSUIElement</key><true/>");
        let me = std::env::current_exe().unwrap();
        self.exe("Contents/Helpers/Trial Bar.app/Contents/MacOS/bar", &me);
        self.exe("Contents/MacOS/reporter", &me);
    }
    fn job(&self, parts: Vec<Part>) -> Job { Job { app: apps::describe(self.app.clone(), &Default::default()).unwrap(), parts, reset: false } }
    fn remove(&self, j: Job) -> docnux_core::uninstall::Done { apps::remove_in(&[j], &Config::default(), &[self.h.join("Applications")], &|_, _| Err("no password here".into())).remove(0) }
}
fn agent(exe: &Path, file: &Path) {
    fs::write(file, format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>{LABEL}</string><key>ProgramArguments</key><array><string>{}</string><string>--ignored</string><string>--exact</string><string>sleeper</string></array><key>RunAtLoad</key><true/><key>KeepAlive</key><true/></dict></plist>"#, exe.display())).unwrap();
    assert!(launchctl(&["bootstrap", &gui(), file.to_str().unwrap()]));
}
fn gui() -> String { format!("gui/{}", docnux_core::paths::uid()) }
fn launchctl(a: &[&str]) -> bool { Command::new("launchctl").args(a).output().unwrap().status.success() }
fn loaded() -> bool { launchctl(&["print", &format!("{}/{LABEL}", gui())]) }
#[track_caller]
fn soon(what: &str, mut ok: impl FnMut() -> bool) { let t = Instant::now(); while !ok() { assert!(t.elapsed() < Duration::from_secs(20), "{what}"); std::thread::sleep(Duration::from_millis(200)); } }

#[test]
fn helpers_go_and_the_app_is_asked() {
    if std::env::var_os("DOCMAC_ROOT_TEST").is_none() { eprintln!("skipped: DOCMAC_ROOT_TEST is not set"); return; }
    let h = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("docmac-halt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    fs::create_dir_all(h.join("Library/Caches")).unwrap();
    std::env::set_var("HOME", &h);
    access::force(true);
    let windows = h.join("windows");
    fs::write(h.join("w.swift"), WINDOWS).unwrap();
    assert!(Command::new("swiftc").arg("-o").arg(&windows).arg(h.join("w.swift")).status().unwrap().success());
    let t = Trial { app: h.join("Applications/DocMac Halt.app"), windows, h: h.clone() };
    t.fill("org.docmactrial.halt");
    let state = |t: &Trial| apps::state(&t.job(vec![])).unwrap();
    assert_eq!(state(&t), halt::State::default());
    let bar = t.app.join("Contents/Helpers/Trial Bar.app/Contents/MacOS/bar");

    // ---- the app itself is never ended, and with it nothing else
    let stay = h.join("unsaved");
    fs::write(&stay, "").unwrap();
    let start = |exe: &str| Run(Command::new(t.app.join(exe)).arg(&stay).spawn().unwrap());
    let mut main = start("Contents/MacOS/Main");
    let mut helper = Run::new(&bar, false);
    soon("the app is not seen", || { let s = state(&t); s.open && s.helpers == ["Trial Bar"] });
    let r = t.remove(t.job(vec![]));
    assert!(!r.ok && r.note.contains("is open") && main.alive() && helper.alive() && t.app.exists(), "{r:?}");
    assert!(halt::stop(&t.app, "org.docmactrial.halt", docnux_core::paths::uid(), &[], true).is_err_and(|e| e.contains("DocMac Halt is open")) && helper.alive());
    // it may refuse to quit, because of unsaved work
    apps::quit(&t.job(vec![]));
    std::thread::sleep(Duration::from_secs(3));
    assert!(main.alive() && helper.alive() && state(&t).open);
    fs::remove_file(&stay).unwrap();
    apps::quit(&t.job(vec![]));
    soon("the app did not quit", || !main.alive());
    assert!(!state(&t).open && helper.alive());

    // ---- a program with a Dock icon counts as the app, whatever it is called
    fs::write(&stay, "").unwrap();
    t.exe("Contents/MacOS/Real", &t.windows);
    let mut real = start("Contents/MacOS/Real");
    soon("the real app is not seen", || state(&t).open);
    let r = t.remove(t.job(vec![]));
    assert!(!r.ok && r.note.contains("is open") && real.alive() && helper.alive(), "{r:?}");
    drop(real);

    // ---- and so does a helper that shows a window, or works in a terminal
    let panel = t.exe("Contents/Helpers/Trial Bar.app/Contents/MacOS/panel", &t.windows);
    let mut p = Run(Command::new(&panel).arg(&stay).arg("window").spawn().unwrap());
    soon("the window is not seen", || state(&t).open);
    let r = t.remove(t.job(vec![]));
    assert!(!r.ok && r.note.contains("is open") && p.alive() && helper.alive(), "{r:?}");
    drop(p);
    soon("the window stays", || !state(&t).open);
    let mut p = Run(Command::new("/usr/bin/script").args(["-q", "/dev/null"]).arg(&bar).args(["--ignored", "--exact", "sleeper"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn().unwrap());
    soon("the terminal is not seen", || state(&t).open);
    assert!(!t.remove(t.job(vec![])).ok && p.alive() && helper.alive());
    drop(p);
    soon("the terminal stays", || !state(&t).open);

    // ---- a command with the same name counts as the app, and is never ended for that
    let twin = h.join("bin/DocMac Halt");
    fs::create_dir_all(h.join("bin")).unwrap();
    fs::copy(std::env::current_exe().unwrap(), &twin).unwrap();
    let mut p = Run::new(&twin, false);
    soon("the command is not seen", || state(&t).open);
    apps::quit(&t.job(vec![]));
    std::thread::sleep(Duration::from_secs(2));
    assert!(p.alive() && state(&t).open);
    drop(p);

    // ---- another program that uses the app is named, before anyone is asked for a password
    let tail = Run(Command::new("/usr/bin/tail").arg("-f").arg(t.app.join("Contents/Info.plist")).spawn().unwrap());
    std::thread::sleep(Duration::from_secs(1));
    let caches = Part { path: "/Library/Caches".into(), bytes: 0, by: By::Id, admin: true, on: true };
    let r = t.remove(t.job(vec![caches.clone()]));
    assert!(!r.ok && r.note == "is in use by tail" && helper.alive() && t.app.exists(), "{r:?}");
    drop(tail);

    // ---- a helper of launchd starts again when its app stays, here because there was no password
    drop(helper);
    agent(&bar, &h.join("agent.plist"));
    soon("the agent does not run", || state(&t).helpers == ["Trial Bar"]);
    let r = t.remove(t.job(vec![caches]));
    assert!(!r.ok && r.note.contains("no password here") && t.app.exists(), "{r:?}");
    soon("the agent did not come back", || loaded() && state(&t).helpers == ["Trial Bar"]);

    // ---- a plain program that does not listen may still be saving something, so it is not ended by force
    let mut stubborn = Run::new(&t.app.join("Contents/MacOS/reporter"), true);
    soon("the reporter does not run", || state(&t).helpers == ["Trial Bar", "reporter"]);
    let r = t.remove(t.job(vec![]));
    assert!(!r.ok && r.note == "reporter does not stop" && stubborn.alive() && t.app.exists(), "{r:?}");
    soon("the agent did not come back", || loaded() && state(&t).helpers == ["Trial Bar", "reporter"]);
    drop(stubborn);

    // ---- all kinds of helper end, one of them by force, and the app goes
    fs::remove_file(&stay).unwrap();
    let mut stubborn = Run::new(&bar, true);
    let mut soft = Run::new(&t.app.join("Contents/MacOS/reporter"), false);
    let mut kind = Run(Command::new(&panel).arg(&stay).arg("hidden").spawn().unwrap());
    soon("the reporters do not run", || state(&t).helpers == ["Trial Bar", "reporter"]);
    std::thread::sleep(Duration::from_secs(2));
    let began = Instant::now();
    let r = t.remove(t.job(vec![]));
    assert!(r.ok && !t.app.exists() && !loaded() && !stubborn.alive() && !soft.alive() && kind.0.wait().unwrap().success(), "{r:?}");
    assert!(began.elapsed() > Duration::from_secs(10), "it had no time to end by itself");

    // ---- what syncs files is left alone, also its helpers
    t.fill("com.getdropbox.dropbox");
    let mut helper = Run::new(&bar, false);
    soon("the helper does not run", || state(&t).sync);
    let r = t.remove(t.job(vec![]));
    assert!(!r.ok && r.note.contains("syncs files") && helper.alive() && t.app.exists(), "{r:?}");
    drop(helper);
    assert!(t.remove(t.job(vec![])).ok && !t.app.exists());
    let _ = fs::remove_dir_all(&h);
}
