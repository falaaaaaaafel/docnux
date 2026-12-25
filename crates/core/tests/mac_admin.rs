//! What DocMac does as administrator, tried on the real /Applications and /Library of a Mac that is thrown away afterwards.
//! Only the runners of GitHub set DOCMAC_ROOT_TEST; do not set it on a Mac that you use.
#![cfg(target_os = "macos")]
use docnux_core::mac::{access, admin::{self, Answer, Request, Want}, care, plugins, system};
use docnux_core::quarantine::{self, Store};
use docnux_core::uninstall::{By, Job};
use docnux_core::{apps, config::Config, startup};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

const APP: &str = "/Applications/DocMac Trial.app";
const ID: &str = "org.docmactrial.app";
const HELPER: &str = "org.docmactrial.app.helper";

/// Not a test of its own: the administrator part, in a process that sudo started.
#[test]
#[ignore]
fn root_side() { println!("\nANSWER:{}", admin::serve(&std::env::var("DOCMAC_ROOT_REQUEST").unwrap())); }
/// Not a test of its own: what the trial programs do while they run.
#[test]
#[ignore]
fn sleeper() { std::thread::sleep(std::time::Duration::from_secs(600)); }

fn sudo(args: &[&str]) -> String {
    let o = Command::new("sudo").arg("-n").args(args).output().unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}
/// Instead of the question for a password, which nobody can answer here.
fn ask(r: &Request, _: &str) -> Result<Answer, String> {
    let t = std::time::Instant::now();
    let a = ask_root(r);
    println!("{:>6.1} s for {}", t.elapsed().as_secs_f32(), serde_json::to_string(r).unwrap().chars().take(150).collect::<String>());
    a
}
fn ask_root(r: &Request) -> Result<Answer, String> {
    let json = format!("DOCMAC_ROOT_REQUEST={}", serde_json::to_string(r).unwrap());
    let me = std::env::current_exe().unwrap();
    let later = format!("DOCMAC_LATER={}", std::env::var("DOCMAC_LATER").unwrap_or_default());
    let o = sudo(&["env", "HOME=/private/var/root", &later, &json, me.to_str().unwrap(), "--ignored", "--exact", "root_side", "--nocapture"]);
    admin::answer(o.lines().find_map(|l| l.strip_prefix("ANSWER:")).unwrap_or_else(|| panic!("{o}")))
}
fn batches(r: Request) -> Vec<(i64, Result<quarantine::Restored, String>)> { match ask(&r, "") { Ok(Answer::Batches(v)) => v, x => panic!("{x:?}") } }
fn runs(label: &str) -> bool { Command::new("sudo").args(["-n", "launchctl", "print", &format!("system/{label}")]).output().unwrap().status.success() }
fn there(p: &str) -> bool { fs::symlink_metadata(p).is_ok() }

/// An app with a service, a command, a library folder and settings, all in one package, as many real ones are.
fn install(work: &Path) {
    let root = work.join("root");
    let _ = fs::remove_dir_all(work);
    let put = |p: &str, s: &str| { let p = root.join(p); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, s).unwrap(); };
    let a = APP.trim_start_matches('/');
    put(&format!("{a}/Contents/Info.plist"), &format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{ID}</string><key>CFBundleExecutable</key><string>run</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleShortVersionString</key><string>1.0</string></dict></plist>"#));
    put(&format!("{a}/Contents/MacOS/run"), "#!/bin/sh\nsleep 1\n");
    put(&format!("{a}/Contents/MacOS/tool"), "");
    fs::copy(std::env::current_exe().unwrap(), root.join(format!("{a}/Contents/MacOS/tool"))).unwrap();
    put(&format!("Library/LaunchDaemons/{HELPER}.plist"), &format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>{HELPER}</string><key>ProgramArguments</key><array><string>/Library/PrivilegedHelperTools/{HELPER}</string><string>--ignored</string><string>--exact</string><string>sleeper</string></array><key>RunAtLoad</key><true/><key>KeepAlive</key><true/></dict></plist>"#));
    put(&format!("Library/PrivilegedHelperTools/{HELPER}"), "");
    fs::copy(std::env::current_exe().unwrap(), root.join(format!("Library/PrivilegedHelperTools/{HELPER}"))).unwrap();
    put("Library/Application Support/DocMac Trial Data/deep/x", "x");
    put("usr/local/bin/docmactrial", "#!/bin/sh\n");
    put("usr/local/docmactrial/share/x", "x");
    for p in [format!("{a}/Contents/MacOS/run"), format!("{a}/Contents/MacOS/tool"), format!("Library/PrivilegedHelperTools/{HELPER}"), "usr/local/bin/docmactrial".into()] { fs::set_permissions(root.join(p), fs::Permissions::from_mode(0o755)).unwrap(); }
    let pkg = work.join("trial.pkg");
    // without this, macOS may put the app over another copy of it somewhere else
    let parts = work.join("parts.plist");
    assert!(Command::new("pkgbuild").args(["--analyze", "--root"]).arg(&root).arg(&parts).status().unwrap().success());
    assert!(Command::new("plutil").args(["-replace", "0.BundleIsRelocatable", "-bool", "NO"]).arg(&parts).status().unwrap().success());
    assert!(Command::new("pkgbuild").arg("--root").arg(&root).arg("--component-plist").arg(&parts).args(["--identifier", "org.docmactrial.pkg", "--version", "1", "--ownership", "recommended"]).arg(&pkg).status().unwrap().success());
    sudo(&["installer", "-pkg", pkg.to_str().unwrap(), "-target", "/"]);
    sudo(&["launchctl", "bootstrap", "system", &format!("/Library/LaunchDaemons/{HELPER}.plist")]);
    // not from the package: made later by the app
    sudo(&["mkdir", "-p", &format!("/Library/Application Support/{ID}"), "/Library/Application Support/DocMac Trial"]);
    sudo(&["touch", &format!("/Library/Preferences/{ID}.plist")]);
}

#[test]
fn as_administrator() {
    if std::env::var_os("DOCMAC_ROOT_TEST").is_none() { eprintln!("skipped: DOCMAC_ROOT_TEST is not set"); return; }
    let h = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("docmac-root-{}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    fs::create_dir_all(h.join("Library/Caches").join(ID)).unwrap();
    std::env::set_var("HOME", &h);
    access::force(true);
    let work = h.join("work");
    install(&work);
    assert!(runs(HELPER), "the trial service did not start");
    let dirs = [PathBuf::from("/Applications")];
    let app = apps::describe(APP.into(), &Default::default()).unwrap();
    assert_eq!(app.kind, apps::Kind::Admin);

    // ---- everything is found, and only what is certain is ticked
    let t = std::time::Instant::now();
    let parts = apps::parts_in(&app, &dirs);
    println!("{:>6.1} s for the list of files", t.elapsed().as_secs_f32());
    let own = h.join("Library/Caches").join(ID);
    let (daemon, tool, prefs, support) = (format!("/Library/LaunchDaemons/{HELPER}.plist"), format!("/Library/PrivilegedHelperTools/{HELPER}"), format!("/Library/Preferences/{ID}.plist"), format!("/Library/Application Support/{ID}"));
    let mut got: Vec<(String, By, bool, bool)> = parts.iter().map(|p| (p.path.to_string_lossy().into_owned(), p.by, p.admin, p.on)).collect();
    got.sort_by(|a, b| a.0.cmp(&b.0));
    let mut want = vec![(daemon.clone(), By::Service, true, true), (tool.clone(), By::Service, true, true), (prefs.clone(), By::Id, true, true), (support.clone(), By::Id, true, true), (own.to_string_lossy().into_owned(), By::Id, false, true),
        ("/Library/Application Support/DocMac Trial".into(), By::Name, true, false), ("/Library/Application Support/DocMac Trial Data".into(), By::Installer, true, true),
        ("/usr/local/bin/docmactrial".into(), By::Installer, true, true), ("/usr/local/docmactrial".into(), By::Installer, true, true)];
    want.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(got, want);
    let job = Job { app: app.clone(), parts: parts.iter().filter(|p| p.on).cloned().collect(), reset: false };
    let all: Vec<&str> = [APP, &daemon, &tool, &prefs, &support, "/Library/Application Support/DocMac Trial Data/deep/x", "/usr/local/bin/docmactrial", "/usr/local/docmactrial/share/x", "/private/var/db/receipts/org.docmactrial.pkg.plist"].into();

    // ---- switch the service off and on
    let e = startup::list().into_iter().find(|e| e.id == HELPER).expect("the service is not on the Startup page");
    assert!(e.kind == startup::Kind::Daemon && e.enabled);
    for on in [false, true] {
        assert!(matches!(ask(&Request::Service { label: HELPER.into(), on }, ""), Ok(Answer::Done)));
        assert_eq!(startup::list().into_iter().find(|e| e.id == HELPER).unwrap().enabled, on);
    }
    for l in ["com.apple.mDNSResponder", "org.docmactrial.unknown", "-w", ""] { assert!(ask(&Request::Service { label: l.into(), on: false }, "").is_err(), "{l}"); }

    // ---- the administrator believes nothing it is told
    let me = docnux_core::paths::uid();
    let try_want = |w: Want| match ask(&Request::Remove { uid: me, wants: vec![w] }, "") { Ok(Answer::Moved(v)) => v[0].clone(), x => panic!("{x:?}") };
    let base = Want { label: "t".into(), app: APP.into(), bundle: ID.into(), take: false, paths: vec![], pkgs: vec!["org.docmactrial.pkg".into()], stop: vec![] };
    // a folder of someone who is no administrator, with a link in it that leads into the system
    fs::create_dir_all(h.join("trap")).unwrap();
    fs::write(h.join("trap/x"), "x").unwrap();
    sudo(&["mkdir", "-p", "/Library/Application Support/DocMac Trial Vendor"]);
    sudo(&["ln", "-s", "/Library/Preferences", "/Library/Application Support/DocMac Trial Vendor/link"]);
    for p in ["/Library/Preferences/com.apple.loginwindow.plist", "/private/etc/hosts", "/etc/hosts", "/Library/Keychains/System.keychain", "/usr/local/bin", "/usr/local", "/Library/Application Support", "/usr/bin/true", "/bin/ls",
        h.join("trap/x").to_str().unwrap(), "/Library/Application Support/DocMac Trial Vendor/link/x.plist", "/Library/Application Support/DOCMAC Trial Vendor", "/Library/Application Support/../Keychains/System.keychain", "/Applications/Safari.app", "/usr/local/share", "/Library/Application Support/com.apple.TCC/TCC.db"] {
        let before = there(p);
        let m = try_want(Want { paths: vec![p.into()], ..base.clone() });
        assert!(!m.ok && m.stayed.len() == 1 && there(p) == before, "{p}: {m:?}");
    }
    for w in [Want { take: true, bundle: "org.other".into(), ..base.clone() }, Want { app: PathBuf::new(), paths: vec![daemon.clone().into()], ..base.clone() }, Want { take: true, app: h.join("Applications/X.app"), ..base.clone() }, Want { take: true, app: "/System/Applications/Mail.app".into(), bundle: "com.apple.mail".into(), ..base.clone() }] {
        let m = try_want(w);
        assert!(!m.ok && m.bytes == 0, "{m:?}");
    }
    // a link to another place, in which something would be stopped before anyone looks
    sudo(&["ln", "-s", "/Applications", "/Applications/DocMac Trial Link"]);
    let m = try_want(Want { take: true, app: "/Applications/DocMac Trial Link/DocMac Trial.app".into(), ..base.clone() });
    assert!(!m.ok && m.note == "leads through a link" && there(APP), "{m:?}");
    sudo(&["rm", "/Applications/DocMac Trial Link"]);
    // a service that runs something from the app has to go with it, and the service of another app does not go at all
    sudo(&["cp", &daemon, "/Library/LaunchDaemons/net.docmacother.tool.plist"]);
    sudo(&["plutil", "-replace", "Label", "-string", "net.docmacother.tool", "/Library/LaunchDaemons/net.docmacother.tool.plist"]);
    let other = "/Library/LaunchDaemons/net.docmacother.tool.plist";
    let m = try_want(Want { paths: vec![other.into()], ..base.clone() });
    assert!(!m.ok && m.stayed[0].contains("does not say") && there(other), "{m:?}");
    let m = try_want(Want { paths: vec![tool.clone().into(), daemon.clone().into()], ..base.clone() });
    assert!(m.ok && m.stayed.len() == 1 && m.stayed[0].contains("net.docmacother.tool needs it") && there(&tool) && !there(&daemon), "{m:?}");
    let v = batches(Request::Restore { ids: vec![quarantine::list_in(Store::Locked)[0].id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 0) && there(&daemon) && runs(HELPER), "{v:?}");
    sudo(&["plutil", "-replace", "ProgramArguments", "-json", &format!(r#"["/bin/sh","-c","exec '{APP}/Contents/MacOS/run'"]"#), other]);
    let m = try_want(Want { take: true, ..base.clone() });
    assert!(!m.ok && m.note.contains("net.docmacother.tool has to go with it") && there(APP), "{m:?}");
    let r = apps::remove_in(&[job.clone()], &Config::default(), &dirs, &ask).remove(0);
    assert!(!r.ok && r.note.contains("net.docmacother.tool"), "{r:?}");
    // a service that cannot go keeps the program it runs, and the app goes without it
    let hold = fs::File::open(&daemon).unwrap();
    sudo(&["plutil", "-replace", "AssociatedBundleIdentifiers", "-string", ID, other]);
    let m = try_want(Want { take: true, paths: vec![daemon.clone().into(), other.into(), tool.clone().into()], ..base.clone() });
    assert!(m.ok && m.stayed.len() == 2 && there(&daemon) && there(&tool) && runs(HELPER) && !there(other) && !there(APP), "{m:?}");
    drop(hold);
    let v = batches(Request::Restore { ids: vec![quarantine::list_in(Store::Locked)[0].id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 0) && there(other) && there(APP), "{v:?}");
    // but when that service runs the app itself, nothing goes
    let hold = fs::File::open(other).unwrap();
    let m = try_want(Want { take: true, paths: vec![daemon.clone().into(), other.into(), tool.clone().into()], ..base.clone() });
    assert!(!m.ok && m.note.contains("in use") && there(&daemon) && there(&tool) && there(other) && there(APP) && runs(HELPER), "{m:?}");
    drop(hold);
    let _ = Command::new("sudo").args(["-n", "launchctl", "bootout", "system/net.docmacother.tool"]).output();
    sudo(&["rm", other]);
    assert!(all.iter().all(|p| there(p)) && quarantine::list_in(Store::Locked).is_empty());

    // ---- not while it is open
    let hold = fs::File::open(format!("{APP}/Contents/Info.plist")).unwrap();
    let r = apps::remove_in(&[job.clone()], &Config::default(), &dirs, &ask).remove(0);
    assert!(!r.ok && r.note.contains("in use") && all.iter().all(|p| there(p)) && own.exists(), "{r:?}");
    assert!(runs(HELPER), "the service has to start again when its app stays");
    drop(hold);

    // ---- its helpers are stopped, also one that belongs to the system, but only those that the user's side saw
    let tool_in = format!("{APP}/Contents/MacOS/tool");
    let mut mine = Command::new(&tool_in).args(["--ignored", "--exact", "sleeper"]).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let m = try_want(Want { take: true, paths: vec![daemon.clone().into(), tool.clone().into()], ..base.clone() });
    assert!(!m.ok && m.note.contains("is open") && there(APP) && runs(HELPER) && mine.try_wait().unwrap().is_none(), "{m:?}");
    let inner = work.join("org.docmactrial.app.inner.plist");
    fs::write(&inner, format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>org.docmactrial.app.inner</string><key>ProgramArguments</key><array><string>{tool_in}</string><string>--ignored</string><string>--exact</string><string>sleeper</string></array><key>RunAtLoad</key><true/><key>KeepAlive</key><true/></dict></plist>"#)).unwrap();
    sudo(&["chown", "root:wheel", inner.to_str().unwrap()]);
    sudo(&["launchctl", "bootstrap", "system", inner.to_str().unwrap()]);
    std::thread::sleep(std::time::Duration::from_secs(1));
    let s = apps::state(&job).unwrap();
    assert!(!s.open && s.admin && s.helpers.len() == 1, "{s:?}");
    let r = apps::remove_in(&[job.clone()], &Config::default(), &dirs, &ask).remove(0);
    assert!(r.ok && !there(APP) && !runs("org.docmactrial.app.inner") && mine.wait().is_ok(), "{r:?}");
    let v = batches(Request::Restore { ids: vec![quarantine::list_in(Store::Locked)[0].id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 0) && all.iter().all(|p| there(p)), "{v:?}");
    // the cache went into the other Quarantine, and is needed again below
    let id = quarantine::list()[0].id;
    assert!(quarantine::restore(id).is_ok_and(|r| r.kept == 0) && own.exists() && quarantine::list().is_empty());

    // ---- all of it goes, into a place that only an administrator can open
    let owner = fs::metadata(&tool).unwrap().uid();
    let r = apps::remove_in(&[job.clone()], &Config::default(), &dirs, &ask).remove(0);
    assert!(r.ok && !r.note.contains("stayed"), "{r:?}");
    for p in &all { assert!(!there(p), "{p} is still there"); }
    assert!(!own.exists() && !runs(HELPER) && there("/Library/Application Support/DocMac Trial"));
    let q = quarantine::list_in(Store::Locked);
    assert!(q.len() == 1 && q[0].label == "DocMac Trial" && q[0].entries.iter().any(|e| e.orig == Path::new(APP)), "{q:?}");
    let dir = Store::Locked.dir().join(q[0].id.to_string());
    assert!(fs::read_dir(dir.join("items")).is_err() && fs::write(dir.join("journal.jsonl"), "x").is_err() && fs::write(dir.join("x"), "x").is_err());
    assert_eq!(quarantine::list().len(), 1);

    // ---- and back, also when someone tries to keep the batch for themselves
    let list = fs::File::open(dir.join("journal.jsonl")).unwrap();
    assert_eq!(unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&list), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    let v = batches(Request::Restore { ids: vec![q[0].id] });
    assert!(v.len() == 1 && v[0].1.as_ref().is_ok_and(|r| r.kept == 0), "{v:?}");
    for p in &all { assert!(there(p), "{p} did not come back"); }
    assert!(fs::metadata(&tool).unwrap().uid() == owner && quarantine::list_in(Store::Locked).is_empty() && runs(HELPER));
    assert_eq!(fs::read_dir(Store::Locked.dir()).unwrap().count(), 0);

    // ---- the service stays away while something else stands in the place of its app
    assert!(apps::remove_in(&[job.clone()], &Config::default(), &dirs, &ask)[0].ok);
    sudo(&["mkdir", "-p", &format!("{APP}/Contents/MacOS")]);
    let id = quarantine::list_in(Store::Locked)[0].id;
    let v = batches(Request::Restore { ids: vec![id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 2) && there(&tool) && !there(&daemon) && !runs(HELPER), "{v:?}");
    sudo(&["rm", "-r", APP]);
    let v = batches(Request::Restore { ids: vec![id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 0 && r.done == 2) && all.iter().all(|p| there(p)) && runs(HELPER), "{v:?}");

    // ---- an app of your own goes the same way when it has a service of the whole Mac, because one without the other is not safe
    sudo(&["chown", "-R", &me.to_string(), APP]);
    let app = apps::describe(APP.into(), &Default::default()).unwrap();
    assert_eq!(app.kind, apps::Kind::App);
    let parts = apps::parts_in(&app, &dirs).into_iter().filter(|p| p.on).collect();
    let r = apps::remove_in(&[Job { app, parts, reset: false }], &Config::default(), &dirs, &ask).remove(0);
    let q = quarantine::list_in(Store::Locked);
    assert!(r.ok && !there(APP) && !there(&daemon) && !runs(HELPER) && q.len() == 1 && q[0].entries.iter().any(|e| e.orig == Path::new(APP)), "{r:?}");
    let v = batches(Request::Restore { ids: vec![q[0].id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 0) && all.iter().all(|p| there(p)) && runs(HELPER), "{v:?}");
    sudo(&["chown", "-R", "root", APP]);

    // ---- a taken place is not overwritten, and nothing is followed on the way back
    let vendor = "/Library/Application Support/DocMac Trial Vendor";
    sudo(&["touch", &format!("{vendor}/file")]);
    assert!(try_want(Want { paths: vec![format!("{vendor}/file").into()], ..base.clone() }).ok);
    let id = quarantine::list_in(Store::Locked)[0].id;
    sudo(&["mv", vendor, "/Library/DocMacTrialMoved"]);
    sudo(&["mkdir", "/Library/DocMacTrialTarget"]);
    sudo(&["ln", "-s", "/Library/DocMacTrialTarget", vendor]);
    let v = batches(Request::Restore { ids: vec![id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 1 && r.done == 0) && fs::read_dir("/Library/DocMacTrialTarget").unwrap().count() == 0, "{v:?}");
    sudo(&["rm", vendor]);

    // ---- deleted for good, and only in the Quarantine
    let v = batches(Request::Purge { ids: vec![id, 12345] });
    assert!(v[0].1.is_ok() && quarantine::list_in(Store::Locked).is_empty() && !Store::Locked.dir().join(id.to_string()).exists(), "{v:?}");

    // ---- a Quarantine that others can change is not used
    sudo(&["chmod", "777", "/Library/DocMac"]);
    assert!(ask(&Request::Remove { uid: me, wants: vec![Want { take: true, ..base }] }, "").unwrap_err().contains("changed by others") && there(APP));
    sudo(&["chmod", "755", "/Library/DocMac"]);

    // ---- system junk: only what is old, in one of a few places, and not in use
    let sys = |p: &str, s: &str| { sudo(&["mkdir", "-p", Path::new(p).parent().unwrap().to_str().unwrap()]); sudo(&["sh", "-c", "printf %s \"$1\" > \"$2\"", "sh", s, p]); };
    let (cache, log, report, old, dead) = ("/Library/Caches/org.docmactrial.junk", "/Library/Logs/DocMacTrial.log", "/Library/Logs/DiagnosticReports/docmactrial-2026.ips", "/private/var/log/docmactrial.log.0.gz", "/Library/LaunchDaemons/org.docmactrial.dead.plist");
    sys(&format!("{cache}/a/b"), "x");
    for p in [log, report, old, "/Library/Logs/DiagnosticReports/docmactrial.txt", "/private/var/log/docmactrial.log"] { sys(p, "x"); }
    sys(dead, r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>org.docmactrial.dead</string><key>ProgramArguments</key><array><string>/Library/PrivilegedHelperTools/org.docmactrial.not.there</string></array><key>KeepAlive</key><true/></dict></plist>"#);
    let all = [cache, log, report, old, dead];
    let sweep = |v: &[&str]| match ask(&Request::Sweep { uid: me, paths: v.iter().map(PathBuf::from).collect() }, "") { Ok(Answer::Moved(v)) => v[0].clone(), x => panic!("{x:?}") };
    // all of it is new
    let m = sweep(&all);
    assert!(!m.ok && m.stayed.len() == all.len() && all.iter().all(|p| there(p)), "{m:?}");
    std::env::set_var("DOCMAC_LATER", "9");
    let not = ["/Library/Logs/DiagnosticReports/docmactrial.txt", "/private/var/log/docmactrial.log", daemon.as_str(), "/Library/Caches", "/Library/Logs/DiagnosticReports", "/private/etc/hosts", "/Library/Caches/../Preferences/com.apple.loginwindow.plist", APP];
    let m = sweep(&not);
    assert!(!m.ok && m.stayed.len() == not.len() && not.iter().all(|p| there(p)), "{m:?}");
    // the list for the user has the same things on it, and one question is enough
    let of = |v: Vec<PathBuf>, p: &str| v.iter().any(|x| x == Path::new(p));
    assert!(of(system::caches(), cache) && of(system::logs(), log) && of(system::logs(), old) && of(system::reports(), report) && of(system::services(), dead));
    assert!(!of(system::services(), &daemon) && !of(system::logs(), "/private/var/log/docmactrial.log"));
    let mut rep = docnux_core::clean::Report::default();
    system::clean_with(all.iter().map(|p| (p.into(), 1)).collect(), &Config::default(), &mut rep, &ask);
    assert!(rep.errors.is_empty() && rep.removed == all.len() && !all.iter().any(|p| there(p)), "{rep:?}");
    let id = quarantine::list_in(Store::Locked)[0].id;
    let v = batches(Request::Restore { ids: vec![id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 0 && r.done == all.len()) && all.iter().all(|p| there(p)), "{v:?}");
    // ---- plug-ins for everyone on this Mac: only the plug-in itself, and no drivers
    let (pane, driver) = ("/Library/PreferencePanes/DocMacTrial.prefPane", "/Library/Audio/Plug-Ins/HAL/DocMacTrial.driver");
    let info = |id: &str| format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string></dict></plist>"#);
    for (p, id) in [(pane, "org.docmactrial.pane"), (driver, "org.docmactrial.driver")] { sys(&format!("{p}/Contents/Info.plist"), &info(id)); }
    let v = plugins::list();
    println!("plug-ins of this Mac: {:?}", v.iter().map(|(a, _)| a.path.clone()).collect::<Vec<_>>());
    assert!(!v.iter().any(|(a, _)| a.path == Path::new(driver)));
    let (app, parts) = v.into_iter().find(|(a, _)| a.path == Path::new(pane)).unwrap();
    assert!(parts.len() == 1 && parts[0].admin);
    let r = apps::remove_in(&[Job { app, parts, reset: true }], &Config::default(), &dirs, &ask).remove(0);
    assert!(r.ok && !there(pane), "{r:?}");
    let id = quarantine::list_in(Store::Locked)[0].id;
    let v = batches(Request::Restore { ids: vec![id] });
    assert!(v[0].1.as_ref().is_ok_and(|r| r.kept == 0) && there(pane), "{v:?}");
    let alone = |p: &str| Want { label: "x".into(), app: PathBuf::new(), bundle: String::new(), take: false, paths: vec![p.into()], pkgs: vec![], stop: vec![] };
    for p in [driver, "/Library/PreferencePanes", "/Library/PreferencePanes/DocMacTrial.prefPane/Contents", "/Library/PreferencePanes/../LaunchDaemons/x.prefPane"] { let m = try_want(alone(p)); assert!(!m.ok, "{p}: {m:?}"); }
    sys(&format!("{pane}/Contents/Info.plist"), &info("com.apple.preference.x"));
    assert!(!try_want(alone(pane)).ok && there(pane));
    for p in [pane, driver] { sudo(&["rm", "-rf", p]); }
    // ---- maintenance: the real commands, with whatever this Mac answers
    let r = care::go_with(&care::Task::ALL, &ask).unwrap();
    println!("maintenance: {r:?}, snapshots: {:?}", care::snapshots());
    assert!(r.len() == 3 && r[0].1.is_ok() && care::done().contains_key(&care::Task::Dns), "{r:?}");
    assert!(r[1].1.is_ok() || r[1].1.as_ref().unwrap_err().contains("switched off"), "{r:?}");
    // what this Mac really has
    let real = [system::caches(), system::logs(), system::reports(), system::services()].concat();
    println!("system junk of this Mac: {} items, such as {:?}", real.len(), real.iter().take(12).collect::<Vec<_>>());
    std::env::remove_var("DOCMAC_LATER");
    let _ = Command::new("sudo").args(["-n", "launchctl", "bootout", "system/org.docmactrial.dead"]).output();
    for p in all.iter().chain(&not[..2]) { sudo(&["rm", "-rf", p]); }
    let _ = fs::remove_dir_all(&h);
}

/// Real apps that keep something running after they were quit. DOCMAC_REAL_APPS names them, separated by commas.
#[test]
fn real_apps() {
    let Ok(names) = std::env::var("DOCMAC_REAL_APPS") else { return };
    let mut bad = vec![];
    for n in names.split(',') {
        let path = PathBuf::from(format!("/Applications/{n}.app"));
        let app = apps::describe(path.clone(), &Default::default()).unwrap_or_else(|| panic!("{n} is not here"));
        let parts = apps::parts(&app).into_iter().filter(|p| p.on).collect();
        let job = Job { app, parts, reset: false };
        println!("== {n}: {:?}, {} files, needs a password: {}", job.app.kind, job.parts.len(), apps::needs_admin(&job));
        assert!(Command::new("open").arg("-g").arg(&path).status().unwrap().success());
        std::thread::sleep(std::time::Duration::from_secs(20));
        println!("   open:    {:?}", apps::state(&job));
        let t = std::time::Instant::now();
        while apps::state(&job).is_some_and(|s| s.open) && t.elapsed().as_secs() < 40 { apps::quit(&job); std::thread::sleep(std::time::Duration::from_secs(4)); }
        println!("   quit after {:.0} s: {:?}", t.elapsed().as_secs_f32(), apps::state(&job));
        let r = apps::remove_in(&[job.clone()], &Config::default(), &[PathBuf::from("/Applications")], &ask).remove(0);
        println!("   {:.0} s: {r:?}", t.elapsed().as_secs_f32());
        if !r.ok || there(path.to_str().unwrap()) { bad.push(n.to_string()); }
        std::thread::sleep(std::time::Duration::from_secs(3));
        let left = Command::new("ps").args(["-axo", "comm="]).output().unwrap();
        for l in String::from_utf8_lossy(&left.stdout).lines().filter(|l| l.starts_with(&*path.to_string_lossy())) { println!("   still runs: {l}"); }
    }
    assert!(bad.is_empty(), "these did not go: {bad:?}");
}
