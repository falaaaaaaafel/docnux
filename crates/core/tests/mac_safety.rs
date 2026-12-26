//! What DocMac may and may not do to a home folder, tried on real files in a throwaway one.
#![cfg(target_os = "macos")]
use docnux_core::mac::{access, admin, cloud, live, plugins, sys, trashed, vet, Gate};
use docnux_core::uninstall::{By, Done, Job, Part};
use docnux_core::scan::{Finding, GuardMode, Hold, Item, Target};
use docnux_core::{apps, catalog, clean, config::Config, distro, dupes, guard, lens, media, quarantine, risk, scan, schedule, startup};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

struct Home { h: PathBuf, _g: MutexGuard<'static, ()> }
impl Home {
    fn put(&self, p: &str, s: &str) -> PathBuf { let p = self.h.join(p); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(&p, s).unwrap(); p }
    /// A bundle with an identifier, and this test program as its program.
    fn app(&self, p: &str, id: &str) -> PathBuf {
        let a = self.h.join(p);
        fs::create_dir_all(a.join("Contents/MacOS")).unwrap();
        fs::write(a.join("Contents/Info.plist"), format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleShortVersionString</key><string>1.2</string></dict></plist>"#)).unwrap();
        fs::copy(std::env::current_exe().unwrap(), a.join("Contents/MacOS/run")).unwrap();
        a
    }
}
/// A fresh $HOME with Full Disk Access. The tests share the process environment, so they take turns.
fn home() -> Home {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // the real path: /var is a link on macOS
    let h = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("docmac-{}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    fs::create_dir_all(h.join("Library/Caches")).unwrap();
    std::env::set_var("HOME", &h);
    access::force(true);
    Home { h, _g: g }
}

/// Findings as they would look `days` from now.
/// Without what lies outside the made-up home folder, because that is real.
fn scan_later(days: i64) -> Vec<Finding> { scan_with(days, |r| r.scope == catalog::Scope::User && r.id != "trash-disks") }
fn scan_with(days: i64, want: impl Fn(&catalog::Rule) -> bool) -> Vec<Finding> {
    let d = distro::detect();
    let rules: Vec<catalog::Rule> = catalog::build(&d).into_iter().filter(want).collect();
    scan::scan_at(&rules, &d, &scan::ScanOpts { artifact_days: 45.0 }, &scan::Progress::default(), docnux_core::fmt::now() + days * 86400)
}
fn clean_all(f: &[Finding]) -> clean::Report { clean::clean(&f.iter().collect::<Vec<_>>(), &Config::default(), &distro::detect(), "t", &|_| {}) }
fn trash(p: &Path) -> clean::Report { clean::trash_files(&[(p.to_path_buf(), 1)], &Config::default(), "t") }
/// A finding that points straight at `p`, as a broken rule would make it.
fn forged(p: &Path) -> Finding {
    Finding { id: "x".into(), name: "x".into(), desc: "".into(), cat: catalog::Cat::Cache, scope: catalog::Scope::User, regen: 1.0, sens: 0.0, roots: vec![p.parent().unwrap().into()], guard: GuardMode::Child,
        items: vec![Item { target: Target::Path(p.into()), name: "x".into(), bytes: 1, files: 1, age_days: 99.0, risk: 0.0 }], bytes: 1, files: 1, risk: 0.0, in_use: false, hold: Hold::None, direct: true, manual: false, procs: vec![], seen: i64::MAX }
}
#[track_caller]
fn refused(r: clean::Report, p: &Path) {
    assert!(r.removed == 0 && r.freed == 0 && r.errors.len() == 1, "{} was not refused: {r:?}", p.display());
    assert!(fs::symlink_metadata(p).is_ok(), "{} is gone", p.display());
}

struct Running(Child);
impl Drop for Running { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
/// Not a test of its own: what the fake apps do while they run.
#[test]
#[ignore]
fn sleeper() { std::thread::sleep(std::time::Duration::from_secs(60)); }
fn start(app: &Path) -> Running {
    let c = Command::new(app.join("Contents/MacOS/run")).args(["--ignored", "--exact", "sleeper"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    Running(c)
}

#[test]
fn macos_answers() {
    let _h = home();
    assert!(sys::never_download());
    assert!(sys::mounts().unwrap().contains(&PathBuf::from("/")));
    assert!(sys::processes().unwrap().iter().any(|p| p.exe == std::env::current_exe().unwrap()));
    assert!(sys::open_paths().is_some());
    assert!(live::running().is_some());
    // what Finder shows as one document
    let ask = |p: &str| { let p = _h.h.join(p); fs::create_dir_all(&p).unwrap(); sys::is_package(&p) };
    assert_eq!((ask("a.app"), ask("a.rtfd"), ask("plain"), ask("tool.unknown-kind")), (Some(true), Some(true), Some(false), Some(false)));
    assert!(distro::detect().name.starts_with("macOS 1"), "{}", distro::detect().name);
}

#[test]
fn whole_flow_scan_clean_restore() {
    let h = home();
    let known = h.put("Library/Caches/pip/http/wheel", "cache");
    let unknown = h.put("Library/Caches/com.example.tool/data", "who knows");
    let old_log = h.put("Library/Logs/Example/app.log", "log");
    let trashed = h.put(".Trash/photo.jpg", "thrown away");
    let stay = [h.put("Documents/thesis.pdf", "x"), h.put(".ssh/id_ed25519", "x"), h.put("Library/Application Support/Example/save", "x"), h.put("Library/Keychains/login.keychain-db", "x"),
        h.put("Library/Preferences/com.example.tool.plist", "{ a = 1; }"), h.put("Library/Caches/com.apple.finder/x", "x"), h.put("Library/Mail/V10/x.emlx", "x"), h.put("Library/Messages/chat.db", "x")];
    let f = scan_later(100);
    for id in ["pip", "user-cache", "logs", "trash"] { assert!(f.iter().any(|x| x.id == id), "{id} is missing"); }
    // a dry run touches nothing
    let dry = clean::clean(&f.iter().collect::<Vec<_>>(), &Config { dry_run: true, ..Default::default() }, &distro::detect(), "t", &|_| {});
    assert!(dry.freed > 0 && known.exists() && unknown.exists() && quarantine::list().is_empty());
    let rep = clean_all(&f);
    assert!(rep.errors.is_empty(), "{:?}", rep.errors);
    for p in [&known, &unknown, &old_log, &trashed] { assert!(!p.exists(), "{}", p.display()); }
    for p in &stay { assert!(p.exists(), "{}", p.display()); }
    // only the cache on the known list is gone for good
    let b = quarantine::list();
    assert_eq!(b.len(), 1);
    assert!(!b[0].entries.iter().any(|e| e.orig.starts_with(h.h.join("Library/Caches/pip"))));
    assert_eq!(quarantine::restore(b[0].id).unwrap().kept, 0);
    for p in [&unknown, &old_log, &trashed] { assert!(p.exists(), "{}", p.display()); }
    assert_eq!(fs::read_to_string(&trashed).unwrap(), "thrown away");
}

#[test]
fn only_known_rules_delete_at_once() {
    let h = home();
    // one file for each rule; Cargo's is left out, because cargo runs these tests
    for p in ["Library/Caches/Google/Chrome/Default/x", "Library/Caches/Homebrew/downloads/x", "Library/Application Support/Slack/Cache/x", "Library/Developer/Xcode/DerivedData/App-abc/x", "Library/Developer/Xcode/Archives/2024-01-01/App.xcarchive/x",
        "Library/Developer/Xcode/iOS DeviceSupport/17.0/x", "Library/Developer/CoreSimulator/Devices/0A/x", "Library/Containers/com.example.box/Data/Library/Caches/x", "Library/Containers/com.apple.mail/Data/Library/Mail Downloads/A/x.pdf",
        "Library/Saved Application State/com.example.savedState/x", "Library/Caches/JetBrains/Idea/index/x", ".m2/repository/org/x", ".zsh_history", "Library/iTunes/iPhone Software Updates/a.ipsw", "Library/Caches/Unknown/x"] { h.put(p, "x"); }
    let known = ["brew", "xcode-derived", "xcode-cache", "cargo", "npm", "pip", "go", "jvm", "pods", "ccache", "b-chrome", "b-chromium", "b-brave", "b-edge", "b-vivaldi", "b-opera", "b-arc", "b-firefox"];
    let f = scan_later(200);
    assert!(f.len() >= 14, "{:?}", f.iter().map(|x| &x.id).collect::<Vec<_>>());
    for x in &f {
        assert_eq!(x.direct, known.contains(&x.id.as_str()) || x.id.starts_with("app-"), "{}", x.id);
        // whatever deletes at once belongs to a named program that must be closed
        assert!(!x.direct || !x.procs.is_empty(), "{}", x.id);
        for i in &x.items {
            assert!(!matches!(i.target, Target::Pkg(_)) && x.scope == catalog::Scope::User);
            if x.sens >= 0.3 || x.regen < 0.5 { assert_ne!(risk::tier(i.risk), risk::Tier::Safe, "{} {}", x.id, i.name); }
        }
    }
    for id in ["xcode-archives", "simulators", "xcode-support", "mail-downloads", "shellhist"] { assert!(f.iter().find(|x| x.id == id).unwrap_or_else(|| panic!("{id}")).manual, "{id}"); }
    let count: usize = f.iter().filter(|x| !x.direct || risk::tier(x.items[0].risk) != risk::Tier::Safe).map(|x| x.items.len()).sum();
    let rep = clean_all(&f);
    // Mail can be open on the Mac that runs this, and then its file stays
    let mail = live::running().unwrap().iter().any(|r| r.starts_with("com.apple.mail"));
    let stayed = rep.errors.iter().filter(|e| mail && e.contains("/com.apple.mail/") && e.contains("its app is open")).count();
    assert_eq!(rep.errors.len(), stayed, "{:?}", rep.errors);
    assert_eq!(quarantine::list()[0].entries.len() + stayed, count);
}

#[test]
fn backups_and_messages_are_only_shown() {
    let h = home();
    let backup = h.put("Library/Application Support/MobileSync/Backup/0000-1111/Manifest.db", "x");
    h.put("Library/Application Support/MobileSync/Backup/0000-1111/Info.plist", r#"<plist version="1.0"><dict><key>Device Name</key><string>My iPhone</string><key>Product Version</key><string>18.1</string></dict></plist>"#);
    let picture = h.put("Library/Messages/Attachments/0a/10/GUID/IMG_1.heic", "x");
    let f = scan_later(400);
    for id in ["ios-backup", "messages"] {
        let x = f.iter().find(|x| x.id == id).unwrap_or_else(|| panic!("{id}"));
        assert!(x.hold == Hold::ViewOnly && x.manual && !x.direct && x.bytes > 0, "{x:?}");
        // even when the mark is lost
        let forced = Finding { hold: Hold::None, ..x.clone() };
        assert_eq!(clean_all(&[forced]).removed, 0);
    }
    assert_eq!(f.iter().find(|x| x.id == "ios-backup").unwrap().items[0].name, "My iPhone (iOS 18.1)");
    let rep = clean_all(&f);
    assert_eq!(rep.removed, 0, "{rep:?}");
    refused(trash(&backup), &backup);
    refused(trash(&picture), &picture);
    refused(clean_all(&[forged(backup.parent().unwrap())]), &backup);
}

#[test]
fn locked_places_wait_for_the_permission() {
    let h = home();
    let t = h.put(".Trash/x", "x");
    h.put("Library/Caches/com.example/x", "x");
    access::force(false);
    let f = scan_later(100);
    for id in ["trash", "ios-backup", "messages", "mail-downloads", "container-cache", "b-safari"] {
        let x = f.iter().find(|x| x.id == id).unwrap_or_else(|| panic!("{id} is missing"));
        assert!(x.hold == Hold::Locked && x.items.is_empty() && x.roots.is_empty(), "{x:?}");
    }
    assert!(f.iter().any(|x| x.id == "user-cache" && x.hold == Hold::None));
    assert!(!clean_all(&f).errors.iter().any(|e| e.contains(".Trash")) && t.exists());
    assert_eq!(docnux_core::walk::usage(&h.h.join(".Trash")).files, 0);
    access::force(true);
    assert!(scan_later(100).iter().any(|x| x.id == "trash" && x.hold == Hold::None && x.files == 1));
    assert!(!scan_later(100).iter().any(|x| x.hold == Hold::Locked));
}

#[test]
fn some_things_are_never_touched() {
    let h = home();
    for p in ["Library/Keychains/login.keychain-db", "LIBRARY/KeyChains/other", "Library/Mail/V10/a", "Library/Messages/chat.db", "Library/Photos/x", "Library/Calendars/x", "Library/Safari/Bookmarks.plist", "Library/Accounts/x",
        "Library/Application Support/AddressBook/x", "Library/Application Support/MobileSync/Backup/x", "Library/Application Support/com.apple.TCC/TCC.db", "Library/Application Support/1Password/x", "Library/Caches/com.bitwarden.desktop/x",
        "Library/Group Containers/group.com.apple.notes/NoteStore.sqlite", "Library/Containers/com.apple.Notes/Data/x", "Library/Containers/com.apple.mail/Data/Library/Mail/x", "Library/Mobile Documents/x", "Library/CloudStorage/GoogleDrive/x",
        "Pictures/Photos Library.photoslibrary/originals/a.heic", ".ssh/config", ".gnupg/x", ".aws/credentials", ".config/gh/hosts.yml", "Documents/passwords.kdbx", "Documents/wallet.psafe3", "Pictures/Aperture.aplibrary/x", "Pictures/Lightroom/Catalog.lrcat", "Pictures/Session.cocatalog/x", "Library/Application Support/Ledger Live/x"] {
        let f = h.put(p, "x");
        assert!(guard::protected(&f), "{p}");
        refused(clean_all(&[forged(&f)]), &f);
        refused(trash(&f), &f);
        assert!(guard::remove(&f).is_err() && f.exists(), "{p}");
    }
    for p in ["", "Library", "Library/Caches", "Library/Application Support", "Documents", "Desktop", "Downloads", ".Trash", ".config"] {
        let d = h.h.join(p); let _ = fs::create_dir_all(&d);
        assert!(guard::protected(&d), "{p}");
    }
    // DocMac's own data and everything outside the home folder
    assert!(guard::protected(&h.h.join("Library/Application Support/DocMac/quarantine")));
    for p in ["/", "/Applications", "/Applications/Safari.app", "/Library/Caches/x", "/System", "/Users", "/private/var/db", "/opt/homebrew/bin/brew"] { assert!(guard::protected(Path::new(p)), "{p}"); }
    // things the user picks come from their own folders, never from what apps keep
    for p in ["Library/Application Support/Example/big.db", ".local/share/big.bin"] { let f = h.put(p, "x"); refused(trash(&f), &f); }
}

#[test]
fn a_secret_inside_keeps_the_whole_folder() {
    let h = home();
    let f = h.put("Downloads/old stuff/deep/vault.kdbx", "x");
    refused(trash(&h.h.join("Downloads/old stuff")), &f);
    let lib = h.put("Downloads/moved/Holiday.photoslibrary/database/x", "x");
    refused(trash(&h.h.join("Downloads/moved")), &lib);
}

#[test]
fn cloud_folders_are_left_alone() {
    let h = home();
    let big = "x".repeat(300_000);
    let files = [h.put("Dropbox/a.bin", &big), h.put("OneDrive - Work/a.bin", &big), h.put("Google Drive/a.bin", &big), h.put("Marked/a.bin", &big), h.put("Documents/a.bin", &big), h.put("Documents/work/node_modules/x", &big)];
    h.put("Documents/work/package.json", "{}");
    let here = [h.put("Downloads/a.bin", &big), h.put("Downloads/b.bin", &big)];
    // any one sign is enough: a name, an attribute, or iCloud's setting for Desktop and Documents
    assert!(Command::new("xattr").args(["-w", "com.apple.fileprovider.fpfs#P", "1"]).arg(h.h.join("Marked")).status().unwrap().success());
    h.put("Library/Preferences/com.apple.finder.plist", r#"<plist version="1.0"><dict><key>FXICloudDriveDesktop</key><true/><key>FXICloudDriveDocuments</key><true/></dict></plist>"#);
    std::os::unix::fs::symlink(h.h.join("Dropbox"), h.h.join("Shortcut")).unwrap();
    let r = cloud::roots();
    for p in &files { assert!(cloud::holds(p, &r), "{}", p.display()); refused(trash(p), p); refused(clean_all(&[forged(p)]), p); }
    refused(trash(&h.h.join("Shortcut/a.bin")), &files[0]);
    for p in &here { assert!(!cloud::holds(p, &r), "{}", p.display()); }
    // nor are they read or offered
    let roots = [h.h.join("Documents"), h.h.join("Downloads"), h.h.join("Dropbox"), h.h.join("Marked")];
    let g = dupes::find(&roots, 1024, &dupes::Progress::default());
    assert!(g.len() == 1 && g[0].files.len() == 2 && g[0].files.iter().all(|f| here.contains(&f.path)), "{g:?}");
    std::thread::sleep(std::time::Duration::from_millis(10));
    let l = lens::largest(&[h.h.clone()], 1024, 50, docnux_core::fmt::now());
    assert!(l.len() == 2 && l.iter().all(|f| here.contains(&f.path)), "{:?}", l.iter().map(|f| &f.path).collect::<Vec<_>>());
    assert!(media::scan(0.0, 0.0, 0.0).iter().all(|m| here.contains(&m.path)));
    assert!(!scan_later(100).iter().any(|x| x.id == "artifacts"));
}

#[test]
fn links_lead_nowhere() {
    let h = home();
    let real = h.put("Documents/real/keep.txt", "x");
    std::os::unix::fs::symlink(h.h.join("Documents/real"), h.h.join("Library/Caches/com.example.link")).unwrap();
    assert!(!scan_later(100).iter().any(|x| x.id == "user-cache"));
    for p in ["Library/Caches/com.example.link", "Library/Caches/com.example.link/keep.txt"] { let p = h.h.join(p); refused(clean_all(&[forged(&p)]), &p); }
    // a rule folder that is itself a link
    fs::create_dir_all(h.h.join("Library/Caches/Google")).unwrap();
    std::os::unix::fs::symlink(h.h.join("Documents/real"), h.h.join("Library/Caches/Google/Chrome")).unwrap();
    clean_all(&scan_later(100));
    assert!(real.exists());
    for p in ["Downloads/../Documents/real/keep.txt", "Downloads/./x"] { assert!(trash(&h.h.join(p)).removed == 0); }
    assert!(real.exists());
}

#[test]
fn an_open_app_keeps_its_files() {
    let h = home();
    let app = h.app("Applications/Example.app", "com.example.app");
    let f = h.put("Library/Caches/com.example.app/x", "x");
    let other = h.put("Library/Caches/com.example.other/x", "x");
    let before = scan_later(100);
    let of = |v: &[Finding]| -> Vec<String> { v.iter().filter(|x| x.id == "user-cache").flat_map(|x| x.items.iter().map(|i| i.name.clone())).collect() };
    assert_eq!(of(&before).len(), 2);
    let run = start(&app);
    assert_eq!(of(&scan_later(100)), ["com.example.other"]);
    // it was closed during the scan, and is open now
    let rep = clean_all(&before);
    assert!(f.exists() && !other.exists() && rep.errors.len() == 1 && rep.errors[0].contains("open"), "{rep:?}");
    // the same for a rule that names its program
    let mut named = forged(&f); named.procs = vec!["example".into()];
    refused(clean_all(&[named.clone()]), &f);
    drop(run);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let rep = clean_all(&[named]);
    assert!(rep.removed == 1, "{rep:?}");
}

#[test]
fn a_file_in_use_stays() {
    let h = home();
    let f = h.put("Downloads/old/movie.mov", "x");
    let c = Running(Command::new("/usr/bin/tail").args(["-f"]).arg(&f).stdout(std::process::Stdio::null()).spawn().unwrap());
    std::thread::sleep(std::time::Duration::from_millis(500));
    refused(trash(&f), &f);
    refused(trash(&h.h.join("Downloads/old")), &f);
    drop(c);
    assert_eq!(trash(&f).removed, 1);
}

#[test]
fn locked_and_foreign_things_stay() {
    let h = home();
    let f = h.put("Downloads/box/kept.txt", "x");
    assert!(Command::new("chflags").arg("uchg").arg(&f).status().unwrap().success());
    refused(trash(&h.h.join("Downloads/box")), &f);
    refused(clean_all(&[forged(&h.h.join("Downloads/box"))]), &f);
    assert!(Command::new("chflags").arg("nouchg").arg(&f).status().unwrap().success());
    // a folder that cannot be read may hold anything
    let shut = h.h.join("Downloads/box/shut");
    fs::create_dir(&shut).unwrap();
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
    refused(trash(&h.h.join("Downloads/box")), &f);
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(trash(&h.h.join("Downloads/box")).removed, 1);
}

#[test]
fn a_mounted_disk_is_never_emptied() {
    let h = home();
    let (dmg, at) = (h.h.join("d.dmg"), h.h.join("Downloads/box/disk"));
    fs::create_dir_all(&at).unwrap();
    let ok = |c: &mut Command| c.stdout(std::process::Stdio::null()).status().unwrap().success();
    // the image tool of a busy build machine sometimes needs a second try
    let made = (0..5).any(|i| { if i > 0 { std::thread::sleep(std::time::Duration::from_secs(2)); } ok(Command::new("hdiutil").args(["create", "-ov", "-size", "4m", "-fs", "HFS+", "-volname", "T"]).arg(&dmg)) });
    assert!(made && ok(Command::new("hdiutil").args(["attach", "-nobrowse", "-mountpoint"]).arg(&at).arg(&dmg)));
    let f = h.put("Downloads/box/disk/photo", "x");
    let (r1, r2) = (trash(&h.h.join("Downloads/box")), clean_all(&[forged(&h.h.join("Downloads/box"))]));
    let r3 = trash(&f);
    let there = f.exists();
    ok(Command::new("hdiutil").args(["detach", "-force"]).arg(&at));
    assert!(there && r1.removed + r2.removed + r3.removed == 0, "{r1:?} {r2:?} {r3:?}");
}

#[test]
fn apps_and_libraries_are_one_thing() {
    let h = home();
    let app = h.app("Downloads/Tool.app", "com.example.tool");
    let l = lens::largest(&[h.h.clone()], 1024, 50, docnux_core::fmt::now());
    assert_eq!(l.iter().map(|f| f.path.clone()).collect::<Vec<_>>(), [app.clone()]);
    let inner = app.join("Contents/MacOS/run");
    refused(trash(&inner), &inner);
    assert!(lens::children(&h.h.join("Downloads")).iter().all(|n| !n.is_dir));
    assert_eq!(trash(&app).removed, 1);
}

#[test]
fn old_build_folders_go_to_quarantine() {
    let h = home();
    let m = h.put("code/site/node_modules/x/index.js", "x");
    h.put("code/site/package.json", "{}");
    let not = [h.put("Library/Application Support/Editor/ext/node_modules/x", "x"), h.put("code/plain/target/x", "x"), h.put(".vscode/extensions/a/node_modules/x", "x")];
    h.put("Library/Application Support/Editor/ext/package.json", "{}");
    h.put(".vscode/extensions/a/package.json", "{}");
    let f = scan_later(100);
    let a = f.iter().find(|x| x.id == "artifacts").unwrap();
    assert!(a.items.len() == 1 && !a.direct, "{a:?}");
    assert_eq!(clean_all(&[a.clone()]).quarantined, a.bytes);
    assert!(!m.exists() && not.iter().all(|p| p.exists()));
}

#[test]
fn quarantine_keeps_and_gives_back() {
    let h = home();
    let f = h.put("Downloads/a", "old");
    assert_eq!(trash(&f).quarantined, 1);
    let b = quarantine::list();
    assert_eq!(fs::metadata(quarantine::dir()).unwrap().permissions().mode() & 0o777, 0o700);
    // never over a newer file
    fs::write(&f, "new").unwrap();
    assert_eq!(quarantine::restore(b[0].id).unwrap(), quarantine::Restored { done: 0, kept: 1 });
    assert_eq!(fs::read_to_string(&f).unwrap(), "new");
    assert!(sys::rename_new(&h.put("Downloads/b", "b"), &f).is_err());
    fs::remove_file(&f).unwrap();
    assert_eq!(quarantine::restore(b[0].id).unwrap().done, 1);
    assert_eq!(fs::read_to_string(&f).unwrap(), "old");
    // it cannot be switched off, and a read-only folder can still be purged
    let c = Config { quarantine_days: 0, ..Default::default() };
    let ro = h.put("Downloads/ro/x", "x");
    assert_eq!(clean::trash_files(&[(ro.parent().unwrap().into(), 1)], &c, "t").quarantined, 1);
    assert_eq!(Config::default().quarantine_days, 30);
    let id = quarantine::list()[0].id;
    fs::set_permissions(quarantine::dir().join(id.to_string()).join("0"), fs::Permissions::from_mode(0o500)).unwrap();
    quarantine::purge(id).unwrap();
    assert!(quarantine::list().is_empty());
}

/// Nothing in these tests may ask for a password.
fn nobody(_: &admin::Request, _: &str) -> Result<admin::Answer, String> { panic!("asked for an administrator") }
fn job(a: &apps::App, dirs: &[PathBuf]) -> Job { Job { parts: apps::parts_in(a, dirs).into_iter().filter(|p| p.on).collect(), app: a.clone(), reset: false } }
fn uninstall(a: &apps::App, dirs: &[PathBuf]) -> Done { apps::remove_in(&[job(a, dirs)], &Config::default(), dirs, &nobody).remove(0) }

#[test]
fn uninstall_takes_the_app_and_only_its_own_files() {
    let h = home();
    let dir = [h.h.join("Applications")];
    let app = h.app("Applications/Example.app", "com.example.app");
    h.app("Applications/Example 2.app", "com.example.app2");
    let mine = ["Library/Application Support/com.example.app/x", "Library/Caches/com.example.app/x", "Library/Preferences/com.example.app.plist", "Library/Containers/com.example.app/Data/x",
        "Library/Preferences/ByHost/com.example.app.01234567-89AB-CDEF-0123-456789ABCDEF.plist", "Library/LaunchAgents/com.example.app.plist"].map(|p| h.put(p, "x"));
    let not = ["Library/Application Support/com.example.app2/x", "Library/Preferences/com.example.app2.plist", "Library/Application Support/Example/x", "Library/Preferences/com.example.app.helper.plist", "Library/Group Containers/group.com.example.app/x"].map(|p| h.put(p, "x"));
    let find = |id: &str| apps::list_in(&dir).into_iter().find(|a| a.bundle == id).unwrap_or_else(|| panic!("{id}"));
    let a = find("com.example.app");
    assert_eq!((a.kind, a.name.as_str()), (apps::Kind::App, "Example"));
    let ticked = job(&a, &dir).parts;
    assert!(ticked.len() == mine.len() && ticked.iter().all(|p| p.by == By::Id && !p.admin), "{ticked:?}");
    let dry = apps::remove_in(&[job(&a, &dir)], &Config { dry_run: true, ..Default::default() }, &dir, &nobody);
    assert!(dry[0].ok && app.exists() && mine.iter().all(|p| p.exists()));
    // not while it runs
    let run = start(&app);
    let r = uninstall(&a, &dir);
    assert!(!r.ok && r.note.contains("open") && app.exists() && mine.iter().all(|p| p.exists()), "{r:?}");
    drop(run);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    // not when another app stands in its place, or when it is somewhere else
    assert!(!uninstall(&apps::App { bundle: "com.example.old".into(), ..a.clone() }, &dir).ok);
    assert!(!uninstall(&a, &[PathBuf::from("/Applications")]).ok && app.exists());
    // a second copy still needs the files
    let copy = h.app("Applications/Copy.app", "com.example.app");
    assert!(uninstall(&find("com.example.app"), &dir).ok && mine.iter().all(|p| p.exists()));
    let r = uninstall(&find("com.example.app"), &dir);
    assert!(r.ok && !r.note.contains("stayed"), "{r:?}");
    assert!(!app.exists() && !copy.exists() && mine.iter().all(|p| !p.exists()) && not.iter().all(|p| p.exists()));
    for b in quarantine::list() { assert_eq!(quarantine::restore(b.id).unwrap().kept, 0); }
    assert!(app.join("Contents/MacOS/run").exists() && copy.exists() && mine.iter().all(|p| p.exists()));
    // what an identifier must never reach
    for id in ["", "example", "com.apple.mail", "../../Documents", "com.example/../.."] { assert!(apps::parts_in(&apps::App { bundle: id.into(), ..a.clone() }, &dir).is_empty(), "{id}"); }
}

#[test]
fn leftovers_say_why_they_are_listed() {
    let h = home();
    let dir = [h.h.join("Applications")];
    let app = h.app("Applications/Zebra Notes.app", "com.zebra.notes");
    h.app("Applications/Zebra Notes.app/Contents/PlugIns/Share.appex", "com.zebra.notes.share");
    h.app("Applications/Zebra Notes.app/Contents/Frameworks/Other.framework/Updater.app", "org.other.updater");
    h.app("Applications/Zebra Notes Beta.app", "com.zebra.notes.beta");
    h.put("Library/LaunchAgents/zebra-sync.plist", &format!(r#"<plist version="1.0"><dict><key>Label</key><string>zebra-sync</string><key>ProgramArguments</key><array><string>{}/Contents/MacOS/run</string></array></dict></plist>"#, app.display()));
    for p in ["Library/Caches/com.zebra.notes/x", "Library/Containers/com.zebra.notes.share/x", "Library/Caches/com.zebra.notes.ShipIt/x", "Library/Caches/com.zebra.notes.old/x", "Library/Application Support/Zebra Notes/x", "Library/Application Support/Zebra/Notes/x",
        ".zebra-notes/x", "Library/Logs/DiagnosticReports/Zebra Notes-2026-01-31-120000.ips",
        // not its own
        "Library/Caches/com.zebra.notes.beta/x", "Library/Caches/org.other.updater/x", "Library/Application Support/Zebra Notes Beta/x", "Library/Application Support/Zebra Notes 2/x", "Library/Logs/DiagnosticReports/Zebra Notes Beta-2026-01-31-120000.ips", "Documents/Zebra Notes/x"] { h.put(p, "x"); }
    let a = apps::describe(app.clone(), &Default::default()).unwrap();
    let mut v: Vec<(String, By, bool)> = apps::parts_in(&a, &dir).into_iter().map(|p| (p.path.strip_prefix(&h.h).unwrap().to_string_lossy().into_owned(), p.by, p.on)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    let want = [(".zebra-notes", By::Name), ("Library/Application Support/Zebra Notes", By::Name), ("Library/Application Support/Zebra/Notes", By::Name), ("Library/Caches/com.zebra.notes", By::Id), ("Library/Caches/com.zebra.notes.ShipIt", By::Id),
        ("Library/Caches/com.zebra.notes.old", By::Name), ("Library/Containers/com.zebra.notes.share", By::Id), ("Library/LaunchAgents/zebra-sync.plist", By::Service), ("Library/Logs/DiagnosticReports/Zebra Notes-2026-01-31-120000.ips", By::Name)];
    // only what is certain is ticked
    assert_eq!(v, want.map(|(p, b)| (p.to_string(), b, b != By::Name)).to_vec());
    // without Full Disk Access the locked folders are not even looked at
    access::force(false);
    assert!(!apps::parts_in(&a, &dir).iter().any(|p| p.path.starts_with(h.h.join("Library/Containers"))));
    access::force(true);
}

#[test]
fn several_apps_at_once() {
    let h = home();
    let dir = [h.h.join("Applications")];
    let paths = ["One", "Two", "Three"].map(|n| h.app(&format!("Applications/{n}.app"), &format!("com.many.{n}")));
    let files = ["One", "Two", "Three"].map(|n| h.put(&format!("Library/Caches/com.many.{n}/x"), "x"));
    let run = start(&paths[1]);
    let jobs: Vec<Job> = paths.iter().map(|p| job(&apps::describe(p.clone(), &Default::default()).unwrap(), &dir)).collect();
    let r = apps::remove_in(&jobs, &Config::default(), &dir, &nobody);
    assert_eq!(r.iter().map(|d| (d.name.as_str(), d.ok)).collect::<Vec<_>>(), [("One", true), ("Two", false), ("Three", true)]);
    assert!(r[1].note.contains("open") && paths[1].exists() && files[1].exists());
    assert!([0, 2].iter().all(|i| !paths[*i].exists() && !files[*i].exists()));
    // each app is a batch of its own, so that one can come back without the other
    let q = quarantine::list();
    assert!(q.len() == 2 && q.iter().all(|b| b.entries.len() == 2), "{q:?}");
    drop(run);
}

#[test]
fn reset_keeps_the_app() {
    let h = home();
    let dir = [h.h.join("Applications")];
    let app = h.app("Applications/Example.app", "com.reset.app");
    let f = [h.put("Library/Preferences/com.reset.app.plist", "x"), h.put("Library/Application Support/com.reset.app/x", "x")];
    let j = Job { reset: true, ..job(&apps::describe(app.clone(), &Default::default()).unwrap(), &dir) };
    let run = start(&app);
    assert!(!apps::remove_in(&[j.clone()], &Config::default(), &dir, &nobody)[0].ok && f.iter().all(|p| p.exists()));
    drop(run);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let r = apps::remove_in(&[j], &Config::default(), &dir, &nobody).remove(0);
    assert!(r.ok && app.join("Contents/MacOS/run").exists() && f.iter().all(|p| !p.exists()), "{r:?}");
    assert_eq!(quarantine::restore(quarantine::list()[0].id).unwrap().done, 2);
}

#[test]
fn files_of_apps_that_are_gone() {
    let h = home();
    h.app("Applications/Here.app", "com.stays.here");
    h.app("Downloads/Kept elsewhere.app", "net.elsewhere.app");
    let old = ["Library/Caches/com.vanished.tool/x", "Library/Preferences/com.vanished.tool.plist", "Library/Application Support/com.vanished.tool.helper/x"];
    for p in old { h.put(p, "x"); }
    for p in ["Library/Caches/com.stays.here/x", "Library/Caches/com.stays.other/x", "Library/Preferences/net.elsewhere.app.plist", "Library/Caches/com.apple.something/x", "Library/Application Support/Some Tool/x", "Library/Caches/pip/x",
        "Library/Caches/two.parts/x", "Library/Application Support/com.bitwarden.desktop/x", "Library/Keychains/com.vanished.tool/x"] { h.put(p, "x"); }
    let all = apps::list_in(&[h.h.join("Applications")]);
    let now = docnux_core::fmt::now();
    // files that changed lately can belong to a program that DocMac did not find
    assert!(apps::gone_at(&all, now).is_empty());
    let g = apps::gone_at(&all, now + 40 * 86400);
    assert_eq!(g.iter().map(|(a, p)| (a.name.as_str(), p.len())).collect::<Vec<_>>(), [("com.vanished.tool", 3)]);
    let (app, parts) = g[0].clone();
    let r = apps::remove_in(&[Job { app, parts, reset: true }], &Config::default(), &[], &nobody).remove(0);
    assert!(r.ok && old.iter().all(|p| !h.h.join(p).exists()) && h.h.join("Library/Keychains/com.vanished.tool/x").exists(), "{r:?}");
}

#[test]
fn without_the_password_nothing_of_the_app_moves() {
    let h = home();
    let dir = [h.h.join("Applications")];
    let (a, b) = (h.app("Applications/Admin.app", "com.admin.app"), h.app("Applications/Plain.app", "com.plain.app"));
    let f = h.put("Library/Caches/com.admin.app/x", "x");
    let mut j = job(&apps::describe(a.clone(), &Default::default()).unwrap(), &dir);
    // a file outside the home folder that is there on every Mac. It is never touched: the request goes nowhere
    j.parts.push(Part { path: "/Library/Preferences".into(), bytes: 1, by: By::Id, admin: true, on: true });
    let asked = std::cell::RefCell::new(vec![]);
    let no = |r: &admin::Request, why: &str| { asked.borrow_mut().push((r.clone(), why.to_string())); Err(admin::CANCELLED.to_string()) };
    let r = apps::remove_in(&[j, job(&apps::describe(b.clone(), &Default::default()).unwrap(), &dir)], &Config::default(), &dir, &no);
    assert!(!r[0].ok && r[0].note == admin::CANCELLED && a.exists() && f.exists(), "{r:?}");
    assert!(r[1].ok && !b.exists());
    let asked = asked.into_inner();
    assert!(asked.len() == 1 && asked[0].1.contains("Admin") && !asked[0].1.contains("Plain"), "{asked:?}");
    assert!(matches!(&asked[0].0, admin::Request::Remove { wants, .. } if wants.len() == 1 && !wants[0].take && wants[0].paths == [PathBuf::from("/Library/Preferences")]));
    // when the app stays after all, the message says where the rest of it is
    let mut j = job(&apps::describe(a.clone(), &Default::default()).unwrap(), &dir);
    j.parts.push(Part { path: "/Library/Preferences".into(), bytes: 1, by: By::Id, admin: true, on: true });
    let tail = std::cell::RefCell::new(None);
    let yes = |_: &admin::Request, _: &str| {
        *tail.borrow_mut() = Some(std::process::Command::new("/usr/bin/tail").arg("-f").arg(a.join("Contents/Info.plist")).spawn().unwrap());
        std::thread::sleep(std::time::Duration::from_millis(1500));
        Ok(admin::Answer::Moved(vec![admin::Moved { ok: true, bytes: 1, ..Default::default() }]))
    };
    let r = apps::remove_in(&[j], &Config::default(), &dir, &yes).remove(0);
    let mut tail = tail.into_inner().unwrap();
    let _ = (tail.kill(), tail.wait());
    assert!(!r.ok && r.note.starts_with("is in use by tail") && r.note.contains("locked Quarantine") && a.exists() && f.exists(), "{r:?}");
    // and nobody becomes an administrator by asking DocMac directly
    assert!(admin::answer(&admin::serve(&serde_json::to_string(&asked[0].0).unwrap())).unwrap_err().contains("not an administrator"));
}

#[test]
fn folders_picked_in_space_lens() {
    let h = home();
    let big = "x".repeat(5000);
    for p in ["Projects/site/a", "Documents/Work/a", "Movies/Trip/clip.mov", "Library/Caches/x/a", ".hidden/a", "Shared/Nextcloud/a", "Pictures/All.photoslibrary/a"] { h.put(p, &big); }
    let node = |p: &str| lens::Node { name: p.into(), path: h.h.join(p), bytes: 5000, is_dir: true };
    for p in ["Documents", "Movies", "Library", "Library/Caches", ".hidden", "Pictures", "Pictures/All.photoslibrary"] { assert!(lens::may_move(&node(p)).is_err(), "{p}"); }
    let now = docnux_core::fmt::now() + 60;
    let cfg = Config { quarantine_days: 0, ..Default::default() };
    let r = clean::trash_picked(&["Projects", "Documents/Work", "Movies/Trip", "Movies", "Shared"].map(node), now, &cfg, "Space Lens");
    assert!(r.errors.len() == 2 && r.removed == 3, "{r:?}");
    assert!(h.h.join("Movies").exists() && h.h.join("Shared/Nextcloud/a").exists() && !h.h.join("Projects").exists());
    // whole folders always stop in Quarantine first, whatever the settings say
    assert_eq!(quarantine::list().iter().map(|b| b.entries.len()).sum::<usize>(), 3);
}

#[test]
fn apps_of_macos_are_not_offered() {
    let _h = home();
    for p in ["/Applications/Safari.app", "/System/Applications/Mail.app", "/System/Applications/Utilities/Terminal.app"] {
        assert!(Path::new(p).exists() && apps::describe(p.into(), &Default::default()).is_none(), "{p}");
    }
}

#[test]
fn names_people_know() {
    let h = home();
    h.put("Library/Developer/CoreSimulator/Devices/AB-12/device.plist", r#"<plist version="1.0"><dict><key>name</key><string>iPhone 16 Pro</string><key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-18-1</string></dict></plist>"#);
    h.put("Library/Developer/CoreSimulator/Devices/device_set.plist", "x");
    let f = scan_later(100);
    let x = f.iter().find(|x| x.id == "simulators").unwrap();
    assert_eq!(x.items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["iPhone 16 Pro (iOS 18.1)"]);
}

#[test]
fn startup_and_schedule() {
    let h = home();
    h.put("Library/LaunchAgents/com.example.agent.plist", r#"<plist version="1.0"><dict><key>Label</key><string>com.example.agent</string><key>ProgramArguments</key><array><string>/Applications/Example.app/Contents/MacOS/agent</string></array></dict></plist>"#);
    h.put("Library/LaunchAgents/broken.plist", "not a list");
    let v: Vec<_> = startup::list().into_iter().filter(|e| e.kind == startup::Kind::Agent).collect();
    assert!(v.len() == 1 && v[0].name == "Example" && v[0].enabled, "{v:?}");
    assert_eq!(schedule::current(), schedule::Freq::Off);
    for from in ["/Volumes/DocMac/DocMac.app/Contents/MacOS/docmac", "/private/var/folders/x/AppTranslocation/1/d/DocMac.app/Contents/MacOS/docmac"] { assert!(schedule::apply(schedule::Freq::Daily, Path::new(from)).is_err()); }
    // what macOS gets to read
    let p = h.h.join("t.plist");
    schedule::plist_for(schedule::Freq::Weekly, Path::new("/Applications/A & B.app/x")).to_file_xml(&p).unwrap();
    assert!(Command::new("plutil").arg("-lint").arg(&p).status().unwrap().success());
}

#[test]
fn vet_reports_a_reason() {
    let h = home();
    let f = h.put("Downloads/x", "x");
    let gate = Gate::new();
    assert_eq!(gate.own_file(&f, i64::MAX), Ok(()));
    assert!(vet::never(Path::new("Library/Keychains")) && !vet::never(Path::new("Downloads/x")));
    fs::remove_file(&f).unwrap();
    assert!(gate.own_file(&f, i64::MAX).is_err());
}

#[test]
fn sync_folders_are_found_anywhere() {
    let h = home();
    let big = "x".repeat(300_000);
    // by the name of the folder, by what the sync program leaves in it, and by Dropbox's own notes
    let files = [h.put("Documents/Nextcloud/a.bin", &big), h.put("Documents/shared/a.bin", &big), h.put("Movies/team/deep/a.bin", &big), h.put("Work files/a.bin", &big)];
    h.put("Documents/shared/.sync_0a1b2c.db", "x");
    fs::create_dir_all(h.h.join("Movies/team/.stfolder")).unwrap();
    h.put(".dropbox/info.json", &format!(r#"{{"personal": {{"path": "{}", "host": 1}}}}"#, h.h.join("Work files").display()));
    let here = [h.put("Documents/plain/a.bin", &big), h.put("Documents/plain/b.bin", &big)];
    let r = cloud::roots();
    for p in &files { assert!(cloud::holds(p, &r), "{}", p.display()); refused(trash(p), p); refused(clean_all(&[forged(p)]), p); }
    for p in &here { assert!(!cloud::holds(p, &r), "{}", p.display()); }
    let g = dupes::find(&[h.h.join("Documents"), h.h.join("Movies")], 1024, &dupes::Progress::default());
    assert!(g.len() == 1 && g[0].files.len() == 2 && g[0].files.iter().all(|f| here.contains(&f.path)), "{g:?}");
    let l = lens::largest(&[h.h.clone()], 1024, 50, docnux_core::fmt::now());
    assert!(l.len() == 2 && l.iter().all(|f| here.contains(&f.path)), "{:?}", l.iter().map(|f| &f.path).collect::<Vec<_>>());
    // nor does a folder go that holds one
    for (dir, f) in [("Downloads/moved", "Downloads/moved/Nextcloud/x"), ("Downloads/also moved", "Downloads/also moved/in/.stfolder/x")] { let f = h.put(f, "x"); refused(trash(&h.h.join(dir)), &f); }
}

#[test]
fn archives_of_apps_are_one_thing() {
    let h = home();
    let big = "x".repeat(300_000);
    for p in ["Documents/People.abbu/Images/1", "Documents/People.abbu/Images/2", "Documents/Letters.mbox/mbox", "Documents/Dates.icbu/x", "Documents/Notes.rtfd/a.png"] { h.put(p, &big); }
    assert!(dupes::find(&[h.h.join("Documents")], 1024, &dupes::Progress::default()).is_empty());
    for p in ["Documents/People.abbu/Images/1", "Documents/Letters.mbox/mbox"] { let p = h.h.join(p); refused(trash(&p), &p); }
}

#[test]
fn what_changed_since_the_scan_stays() {
    let h = home();
    let now = docnux_core::fmt::now();
    // a list that was made before the file was there
    let f = h.put("Downloads/a", "x");
    refused(clean::trash_seen(&[(f.clone(), 1)], now - 60, &Config::default(), "t"), &f);
    assert!(clean::changed(&f, now - 60) && !clean::changed(&f, now + 60));
    let cache = h.put("Library/Caches/com.example.tool/x", "x");
    let before = Finding { direct: false, seen: now - 60, ..forged(cache.parent().unwrap()) };
    refused(clean_all(&[before.clone()]), &cache);
    assert_eq!(clean_all(&[Finding { seen: now + 60, ..before }]).removed, 1);
    // someone works on the project again
    let m = h.put("code/site/node_modules/x/index.js", "x");
    let p = h.put("code/site/package.json", "{}");
    let a = scan_later(100).into_iter().find(|x| x.id == "artifacts").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(200 * 86400);
    fs::File::options().write(true).open(&p).unwrap().set_modified(later).unwrap();
    refused(clean_all(&[a]), &m);
}

#[test]
fn settings_next_to_a_cache_stay() {
    let h = home();
    let conf = [h.put(".ccache/ccache.conf", "max_size = 5G"), h.put("Library/Caches/ccache/ccache.conf", "x"), h.put("Library/Caches/go-build/fuzz/x", "x")];
    let old = [h.put(".ccache/0/a", "x"), h.put("Library/Caches/ccache/1/a", "x"), h.put("Library/Caches/go-build/00/a", "x")];
    let rep = clean_all(&scan_later(100));
    assert!(rep.errors.is_empty(), "{:?}", rep.errors);
    assert!(conf.iter().all(|p| p.exists()) && old.iter().all(|p| !p.exists()));
}

#[test]
fn quarantine_does_not_expire_by_surprise() {
    let h = home();
    let day = 86400;
    let now = docnux_core::fmt::now();
    let f = h.put("Downloads/a", "x");
    trash(&f);
    let there = |n: usize| assert_eq!(quarantine::list().len(), n);
    // a clock that is years ahead, and right again later
    quarantine::purge_old_at(30, now + 3000 * day); there(1);
    quarantine::purge_old_at(30, now); there(1);
    quarantine::purge_old_at(30, now + 31 * day); there(1);
    quarantine::purge_old_at(30, now + 31 * day + 60); there(1);
    quarantine::purge_old_at(30, now + 32 * day); there(0);
    // what could not go back stays until the user deletes it
    fs::create_dir_all(&f.parent().unwrap()).unwrap();
    let f = h.put("Downloads/b", "old");
    trash(&f);
    fs::write(&f, "new").unwrap();
    assert_eq!(quarantine::restore(quarantine::list()[0].id).unwrap().kept, 1);
    for d in [31, 33, 400] { quarantine::purge_old_at(30, now + d * day); }
    there(1);
    fs::remove_file(&f).unwrap();
    assert_eq!(quarantine::restore(quarantine::list()[0].id).unwrap().done, 1);
    there(0);
    assert_eq!(fs::read_to_string(&f).unwrap(), "old");
}

fn agent(h: &Home, label: &str, program: &str) -> PathBuf {
    h.put(&format!("Library/LaunchAgents/{label}.plist"), &format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>{label}</string><key>ProgramArguments</key><array><string>{program}</string></array></dict></plist>"#))
}
fn found(f: &[Finding], id: &str) -> Vec<PathBuf> { f.iter().filter(|f| f.id == id).flat_map(|f| &f.items).filter_map(|i| if let Target::Path(p) = &i.target { Some(p.clone()) } else { None }).collect() }

#[test]
fn what_cannot_work_any_more() {
    let h = home();
    let gone = agent(&h, "com.example.gone", "/Applications/Not There.app/Contents/MacOS/x");
    // each of these may still start something, or is not certain
    let tool = h.put("bin/tool", "x");
    for (label, program) in [("com.example.here", tool.to_str().unwrap()), ("com.example.shell", "/bin/sh"), ("com.example.path", "node"), ("com.example.usb", "/Volumes/Not Here/x"), ("com.apple.example", "/Applications/Not There.app/x"),
        ("com.example.cloud", "/Users/nobody/Library/CloudStorage/x/y"), ("com.example.box", "/Users/nobody/Dropbox/y"), ("com.example.elsewhere", "/net/server/x")] { agent(&h, label, program); }
    let late = agent(&h, "com.example.late", h.h.join("bin/late").to_str().unwrap());
    // a link into a disk that is not plugged in
    fs::create_dir_all(h.h.join("Applications")).unwrap();
    std::os::unix::fs::symlink("/Volumes/Not Here/Linked.app", h.h.join("Applications/Linked.app")).unwrap();
    std::os::unix::fs::symlink("/Volumes/Not Here/tool", h.h.join("bin/linked")).unwrap();
    for (label, program) in [("com.example.linked", "Applications/Linked.app/Contents/MacOS/x"), ("com.example.linkedtool", "bin/linked")] { agent(&h, label, h.h.join(program).to_str().unwrap()); }
    let bad = h.put("Library/Preferences/com.example.bad.plist", "<plist><dict><key>half");
    let empty = h.put("Library/Preferences/com.example.empty.plist", "");
    // an app may keep what it likes
    h.put("Library/Preferences/com.example.own.plist", "licence 1234");
    h.put("Library/Preferences/com.example.json.plist", "{\"a\": [1]}");
    h.put("Library/Preferences/com.example.good.plist", r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>a</key><true/></dict></plist>"#);
    // the way that `defaults` wrote them long ago, which macOS still reads
    h.put("Library/Preferences/com.example.old.plist", "{ a = 1; }");
    h.put("Library/Preferences/com.apple.bad.plist", "<plist><dict>");
    assert!(found(&scan_later(0), "broken-login").is_empty() && found(&scan_later(0), "broken-prefs").is_empty());
    let f = scan_later(3);
    let mut login = found(&f, "broken-login");
    login.sort();
    assert_eq!(login, [gone.clone(), late.clone()]);
    assert_eq!(found(&f, "broken-prefs"), [bad.clone(), empty.clone()]);
    assert!(f.iter().any(|f| f.id == "broken-prefs" && f.manual));
    // its program is back by the time of the cleanup
    h.put("bin/late", "x");
    let r = clean_all(&f.into_iter().filter(|f| f.id.starts_with("broken")).collect::<Vec<_>>());
    assert!(r.removed == 3 && r.errors.len() == 1 && r.errors[0].contains("works again") && late.exists() && !gone.exists() && !bad.exists() && !empty.exists(), "{r:?}");
    assert_eq!(quarantine::list()[0].entries.len(), 3);
}

#[test]
fn trash_on_another_disk() {
    let h = home();
    let (dmg, name) = (h.h.join("t.dmg"), format!("DocMacT{}", std::process::id()));
    let ok = |c: &mut Command| c.stdout(std::process::Stdio::null()).status().unwrap().success();
    let made = (0..5).any(|i| { if i > 0 { std::thread::sleep(std::time::Duration::from_secs(2)); } ok(Command::new("hdiutil").args(["create", "-ov", "-size", "8m", "-fs", "HFS+", "-volname", &name]).arg(&dmg)) });
    assert!(made && ok(Command::new("hdiutil").args(["attach", "-nobrowse"]).arg(&dmg)));
    let disk = PathBuf::from("/Volumes").join(&name);
    let mine = disk.join(format!(".Trashes/{}", docnux_core::paths::uid()));
    let r = std::panic::catch_unwind(|| {
        let put = |p: PathBuf| { fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(&p, "x").unwrap(); p };
        let (a, keep, other) = (put(mine.join("old/a")), put(disk.join("photo.jpg")), put(disk.join(".Trashes/9999/b")));
        std::os::unix::fs::symlink(disk.join("photo.jpg"), mine.join("link")).unwrap();
        let shut = put(mine.join("safe.kdbx"));
        let open = put(mine.join("open"));
        // held by another program: DocMac does not mind what it has open itself
        let held = Running(Command::new("/usr/bin/tail").args(["-f"]).arg(&open).stdout(std::process::Stdio::null()).spawn().unwrap());
        std::thread::sleep(std::time::Duration::from_millis(500));
        let f: Vec<Finding> = scan_with(1, |r| r.id == "trash-disks");
        let mut got = found(&f, "trash-disks");
        got.retain(|p| p.starts_with(&disk));
        got.sort();
        assert_eq!(got, [mine.join("old"), open.clone(), shut.clone()]);
        assert!(f[0].manual && f[0].elsewhere());
        // nothing that such a finding could point at by mistake
        for p in [&disk, &keep, &other, &mine, &a, &h.put("Documents/x", "x")] { refused(clean_all(&[Finding { guard: GuardMode::Disk, ..forged(p) }]), p); }
        let r = clean_all(&f);
        assert!(r.errors.len() == 2 && !mine.join("old").exists() && open.exists() && shut.exists() && keep.exists() && other.exists(), "{r:?}");
        drop(held);
        assert!(quarantine::list().is_empty());
    });
    ok(Command::new("hdiutil").args(["detach", "-force"]).arg(&disk));
    r.unwrap();
}

#[test]
fn models_of_ai_tools() {
    let h = home();
    let m = h.put(".ollama/models/manifests/registry.ollama.ai/library/tiny/1b", r#"{"config":{"size":100},"layers":[{"size":5000},{"size":1}]}"#);
    let hf = h.put(".cache/huggingface/hub/models--org--tiny/blobs/abc", "x");
    h.put(".cache/huggingface/hub/version.txt", "1");
    let lm = h.put(".lmstudio/models/org/tiny/m.gguf", "x");
    let chat = h.put(".claude/projects/x/talk.jsonl", "x");
    let log = h.put(".claude/debug/x.txt", "x");
    let f = scan_later(100);
    let one = |id: &str| f.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("{id}"));
    assert!(one("ai-ollama").hold == Hold::ViewOnly && one("ai-ollama").items[0].name == "tiny:1b" && one("ai-ollama").items[0].bytes == 5101);
    assert_eq!((one("ai-hf").items.len(), one("ai-hf").items[0].name.as_str()), (1, "org/tiny"));
    assert_eq!(one("ai-lmstudio").items[0].name, "org/tiny");
    assert!(["ai-hf", "ai-lmstudio"].iter().all(|i| one(i).manual && !one(i).direct));
    assert_eq!(found(&f, "ai-logs"), [log]);
    let r = clean_all(&f.iter().filter(|f| ["ai-ollama", "ai-hf", "ai-lmstudio"].contains(&f.id.as_str())).cloned().collect::<Vec<_>>());
    assert!(r.removed == 2 && m.exists() && chat.exists() && !hf.exists() && !lm.exists(), "{r:?}");
}

/// Nobody but an administrator may touch what is outside the home folder, whatever a finding says.
#[test]
fn system_junk_needs_an_administrator() {
    let h = home();
    let mine = h.put("Library/Caches/com.example.x/a", "x");
    for p in [mine.parent().unwrap(), Path::new("/Library/Caches"), Path::new("/private/etc/hosts"), Path::new("/Library/Preferences/com.apple.loginwindow.plist")] {
        if !p.exists() { continue; }
        refused(clean_all(&[Finding { scope: catalog::Scope::System, guard: GuardMode::System, ..forged(p) }]), p);
        refused(clean_all(&[Finding { guard: GuardMode::System, ..forged(p) }]), p);
    }
}

#[test]
fn the_ignore_list_wins_everywhere() {
    use docnux_core::ignore::{self, Entry, Kind};
    let h = home();
    let on = |kind, id: &str| ignore::add(Entry { kind, id: id.into(), name: id.into() }).unwrap();
    let cache = h.put("Library/Caches/com.example.keep/a", "x");
    let other = h.put("Library/Caches/com.example.other/a", "x");
    let old = h.put("Downloads/keep/setup.dmg", "x");
    let big = h.put("Movies/keep.mov", "x");
    h.put("Documents/project/package.json", "{}");
    let modules = h.put("Documents/project/node_modules/a/index.js", "x");
    let app = h.app("Applications/Keep.app", "com.example.keep");
    let dirs = vec![h.h.join("Applications")];
    let offered = |f: &[Finding], p: &Path| f.iter().flat_map(|f| &f.items).any(|i| matches!(&i.target, Target::Path(t) if p.starts_with(t)));
    let before = scan_later(200);
    for p in [&cache, &other, &modules] { assert!(offered(&before, p), "{}", p.display()); }
    let a = apps::list_in(&dirs).remove(0);
    let j = job(&a, &dirs);

    // folders that do not carry the identifier of their app
    let named = [("com.microsoft.VSCode", "Library/Application Support/Code/Cache/x"), ("com.google.Chrome", "Library/Caches/Google/Chrome/Default/Cache/x"), ("com.jetbrains.intellij", "Library/Caches/JetBrains/IntelliJIdea2025.1/x")].map(|(id, p)| (id, h.put(p, "x")));
    let f = scan_later(200);
    for (id, p) in &named { assert!(offered(&f, p), "{}", p.display()); on(Kind::App, id); }
    let now = scan_later(200);
    for (_, p) in &named { assert!(!offered(&now, p), "{}", p.display()); }
    let r = clean_all(&f.iter().filter(|f| named.iter().any(|(_, p)| offered(&[(*f).clone()], p))).cloned().collect::<Vec<_>>());
    assert!(r.errors.len() >= 3 && named.iter().all(|(_, p)| p.exists()), "{r:?}");
    ignore::clear().unwrap();

    on(Kind::App, "com.example.keep");
    assert!(!docnux_core::mac::offered(Path::new("/Library/Caches/com.example.keep")) && !docnux_core::mac::offered(Path::new("/Library/LaunchDaemons/com.example.keep.helper.plist")) && docnux_core::mac::offered(Path::new("/Library/Caches/com.example.other")));
    // something deep inside keeps the folder around it
    ignore::add_path(&modules).unwrap();
    ignore::add_path(&h.h.join("Downloads/keep")).unwrap();
    ignore::add_path(&big).unwrap();
    // asked twice, once on the list
    ignore::add_path(&big).unwrap();
    assert_eq!(ignore::now().entries.len(), 4);
    let f = scan_later(200);
    assert!(!offered(&f, &cache) && offered(&f, &other) && !offered(&f, &modules));
    // the results from before the list changed are held to it too
    let r = clean_all(&before.iter().filter(|f| offered(&[(*f).clone()], &cache) || offered(&[(*f).clone()], &modules)).cloned().collect::<Vec<_>>());
    assert!(r.errors.iter().any(|e| e.contains("ignore list")), "{r:?}");
    assert!(cache.exists() && modules.exists() && !other.exists());
    refused(trash(&big), &big);
    refused(trash(&old), &old);
    assert!(lens::may_move(&lens::Node { name: "keep".into(), path: h.h.join("Downloads/keep"), bytes: 1, is_dir: true }).is_err());
    assert!(!lens::largest(&[h.h.clone()], 1, 50, docnux_core::fmt::now()).iter().any(|b| b.path == big));
    assert!(apps::list_in(&dirs).is_empty());
    let d = apps::remove_in(&[j], &Config::default(), &dirs, &nobody).remove(0);
    assert!(!d.ok && d.note.contains("ignore list") && app.exists(), "{d:?}");

    // a line of the scan
    ignore::clear().unwrap();
    h.put("Library/Caches/com.example.other/a", "x");
    let id = scan_later(200).into_iter().find(|f| offered(&[f.clone()], &other)).unwrap().id;
    on(Kind::Rule, &id);
    assert!(!scan_later(200).iter().any(|f| f.id == id));

    // a list that cannot be read stops everything, until it is cleared
    let file = docnux_core::paths::app_config().join("ignored.json");
    fs::write(&file, "[{").unwrap();
    // the program reads it when it starts; another home and back is as good
    std::env::set_var("HOME", "/nowhere"); ignore::now(); std::env::set_var("HOME", &h.h);
    assert!(ignore::now().broken && ignore::add_path(&big).is_err());
    refused(trash(&big), &big);
    ignore::clear().unwrap();
    assert!(!ignore::now().broken);
    assert_eq!(trash(&big).removed, 1);
}

/// A picture that macOS can turn into any other kind: soft spots, the same for the same `seed`, with some noise.
fn picture(p: &Path, seed: u32, dx: i32) {
    let (w, h) = (1600usize, 1200usize);
    let mut x = seed.wrapping_mul(2654435761) | 1;
    let mut next = || { x ^= x << 13; x ^= x >> 17; x ^= x << 5; (x >> 8) as f32 / (1 << 24) as f32 };
    let spots: Vec<[f32; 6]> = (0..14).map(|_| [next() * 2000.0 - 200.0, next() * 1400.0 - 100.0, 80.0 + next() * 220.0, next() * 255.0, next() * 255.0, next() * 255.0]).collect();
    let mut b = vec![];
    b.extend(b"BM"); b.extend(((54 + w * h * 3) as u32).to_le_bytes()); b.extend([0; 4]); b.extend(54u32.to_le_bytes());
    b.extend(40u32.to_le_bytes()); b.extend((w as i32).to_le_bytes()); b.extend((h as i32).to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(24u16.to_le_bytes()); b.extend([0; 24]);
    for y in 0..h { for x in 0..w {
        let mut c = [40f32; 3];
        for s in &spots { let k = (-((x as f32 + dx as f32 - s[0]).powi(2) + (y as f32 - s[1]).powi(2)) / (2.0 * s[2] * s[2])).exp(); for i in 0..3 { c[i] += (s[3 + i] - c[i]) * k; } }
        let n = next() * 30.0;
        b.extend(c.map(|v| (v + n) as u8));
    } }
    fs::write(p, b).unwrap();
}
fn sips(args: &[&str], from: &Path, to: &Path) -> bool {
    Command::new("/usr/bin/sips").args(args).arg(from).arg("--out").arg(to).output().unwrap().status.success() && to.is_file()
}

#[test]
fn similar_photos() {
    use docnux_core::mac::photos;
    let h = home();
    let pics = h.h.join("Pictures");
    fs::create_dir_all(pics.join("Trip.photoslibrary/originals")).unwrap();
    let raw = |n: &str| h.h.join(format!("{n}.bmp"));
    picture(&raw("a"), 1, 0); picture(&raw("a2"), 1, 40); picture(&raw("b"), 2, 0);
    let to = |from: &str, name: &str, args: &[&str]| { let p = pics.join(name); assert!(sips(args, &raw(from), &p), "{name}"); p };
    let big = to("a", "a.jpg", &["-s", "format", "jpeg"]);
    let next = to("a2", "a2.png", &["-s", "format", "png"]);
    let half = to("a", "half.jpg", &["-s", "format", "jpeg", "-Z", "1000"]);
    let other = to("b", "b.jpg", &["-s", "format", "jpeg"]);
    // the library of Photos is never looked into, and a second name of a file is no second photo
    to("a", "Trip.photoslibrary/originals/x.jpg", &["-s", "format", "jpeg"]);
    fs::hard_link(&other, pics.join("b2.jpg")).unwrap();
    fs::write(pics.join("broken.jpg"), vec![7; 300_000]).unwrap();
    let heic = pics.join("a.heic");
    let heic = sips(&["-s", "format", "heic"], &raw("a"), &heic).then_some(heic).filter(|p| fs::metadata(p).unwrap().len() > 110_000);
    eprintln!("HEIC: {heic:?}");
    let g = photos::find(&photos::roots(), &dupes::Progress::default());
    assert_eq!(g.len(), 1, "{g:?}");
    let mut names: Vec<PathBuf> = g[0].files.iter().map(|f| f.path.clone()).collect();
    names.sort();
    let mut want: Vec<PathBuf> = [Some(big.clone()), Some(next.clone()), Some(half.clone()), heic].into_iter().flatten().collect();
    want.sort();
    assert_eq!(names, want);
    let best = &g[0].files[g[0].best];
    assert!((best.w, best.h) == (1600, 1200) && best.path != half);
    let s = photos::small(&half, 112).unwrap();
    // the exact height is up to macOS
    assert!(s.w == 112 && (82..=86).contains(&s.h) && s.rgba.len() as u32 == s.w * s.h * 4, "{} x {}, {} bytes", s.w, s.h, s.rgba.len());

    // the small one goes, and only while the one that stays is as it was
    let bytes = |p: &Path| fs::metadata(p).unwrap().len();
    let seen = docnux_core::fmt::now();
    let d = clean::Duplicate { path: half.clone(), bytes: bytes(&half), stays: vec![(big.clone(), bytes(&big))] };
    let wrong = clean::Duplicate { stays: vec![(big.clone(), 5)], ..d.clone() };
    refused(clean::trash_duplicates(&[wrong], seen, &Config::default(), "t"), &half);
    let r = clean::trash_duplicates(&[d], seen, &Config::default(), "t");
    assert!(r.removed == 1 && !half.exists() && big.is_file() && r.errors.is_empty(), "{r:?}");
    assert_eq!(quarantine::list().iter().map(|b| b.entries.len()).sum::<usize>(), 1);
}

#[test]
fn traces_of_browsers_and_recent_items() {
    let h = home();
    let sup = "Library/Application Support";
    let lists = "Library/Application Support/com.apple.sharedfilelist/com.apple.LSSharedFileList";
    let go = |base: &str, v: &[&str]| -> Vec<PathBuf> { v.iter().map(|x| h.put(&format!("{base}{x}"), "x")).collect() };
    let expected = [
        ("h-vivaldi", go(&format!("{sup}/Vivaldi/"), &["Default/History", "Default/History-journal", "Default/Top Sites", "Profile 2/History"])),
        ("c-vivaldi", go(&format!("{sup}/Vivaldi/"), &["Default/Cookies", "Default/Network/Cookies-journal"])),
        ("t-vivaldi", go(&format!("{sup}/Vivaldi/"), &["Default/Sessions/Session_1", "Default/Sessions_Encrypted/x"])),
        ("h-firefox", go(&format!("{sup}/Firefox/Profiles/a.default/"), &["formhistory.sqlite"])),
        ("c-firefox", go(&format!("{sup}/Firefox/Profiles/a.default/"), &["cookies.sqlite", "cookies.sqlite-wal"])),
        ("t-firefox", go(&format!("{sup}/Firefox/Profiles/a.default/"), &["sessionstore-backups/recovery.jsonlz4"])),
        ("recent-items", go(lists, &[".RecentDocuments.sfl3", ".RecentApplications.sfl3", ".ApplicationRecentDocuments/com.apple.textedit.sfl3"])),
    ];
    let stay: Vec<PathBuf> = [
        go(&format!("{sup}/Vivaldi/"), &["Default/Login Data", "Default/Login Data For Account", "Default/Web Data", "Default/Bookmarks", "Default/Preferences", "Guest Profile/History", "System Profile/History", "Profile x/History", "Local State"]),
        go(&format!("{sup}/Firefox/Profiles/a.default/"), &["places.sqlite", "key4.db", "logins.json", "logins.db", "prefs.js"]),
        go(lists, &[".FavoriteItems.sfl3", ".FavoriteVolumes.sfl3", ".ProjectsItems.sfl3"]),
        go("Library/Safari/", &["History.db", "Bookmarks.plist"]),
    ].concat();
    let all = scan_later(1);
    let f = |id: &str| all.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("{id} was not found"));
    // without a tick in every case, and Safari only to look at
    assert!(expected.iter().all(|(id, _)| f(id).manual && !f(id).direct) && f("h-safari").hold == Hold::ViewOnly);
    let v: Vec<Finding> = expected.iter().map(|(id, _)| f(id).clone()).chain([f("h-safari").clone()]).collect();
    let r = clean_all(&v);
    assert!(r.errors.is_empty(), "{r:?}");
    for (id, v) in &expected { for p in v { assert!(!p.exists(), "{id}: {} is still there", p.display()); } }
    for p in &stay { assert!(p.exists(), "{} is gone", p.display()); }
    // all of it can come back
    for b in quarantine::list() { quarantine::restore(b.id).unwrap(); }
    for (_, v) in &expected { for p in v { assert!(p.exists(), "{} did not come back", p.display()); } }
    // not even a broken rule gets at the favourites
    for p in stay.iter().filter(|p| p.to_string_lossy().contains("sharedfilelist") || p.to_string_lossy().contains("Safari")) { refused(clean_all(&[forged(p)]), p); }
}

#[test]
fn plug_ins_go_one_by_one() {
    let h = home();
    let lib = [h.h.join("Library")];
    let there = [h.app("Library/Audio/Plug-Ins/VST3/Maker/Verb.vst3", "com.maker.verb"), h.app("Library/PreferencePanes/Panel.prefPane", "com.maker.panel"), h.put("Library/Keyboard Layouts/Mine.keylayout", "x")];
    let not = [h.app("Library/QuickLook/Own.qlgenerator", "com.apple.own"), h.app("Library/Audio/Plug-Ins/HAL/Driver.driver", "com.maker.driver"), h.put("Library/Audio/Presets/Maker/a.aupreset", "x"), h.put("Library/Screen Savers/notes.txt", "x")];
    std::os::unix::fs::symlink(&there[0], h.h.join("Library/Audio/Plug-Ins/VST3/Link.vst3")).unwrap();
    let v = plugins::list_in(&lib);
    let mut got: Vec<PathBuf> = v.iter().map(|(a, _)| a.path.clone()).collect();
    got.sort();
    let mut want = there.to_vec();
    want.sort();
    assert_eq!(got, want);
    let job = |i: usize| { let (app, parts) = v.iter().find(|(a, _)| a.path == there[i]).unwrap().clone(); Job { app, parts, reset: true } };
    let go = |j: Job, cfg: &Config| apps::remove_in(&[j], cfg, &[h.h.join("Applications")], &nobody).remove(0);
    assert!(go(job(0), &Config { dry_run: true, ..Default::default() }).ok && there[0].exists());
    // only what the job is about
    let mut j = job(0);
    j.parts[0].path = not[0].clone();
    assert!(!go(j, &Config::default()).ok);
    for p in &not { let mut j = job(0); j.app.path = p.clone(); j.parts[0].path = p.clone(); assert!(!go(j, &Config::default()).ok, "{}", p.display()); }
    let mut j = job(1);
    j.reset = false;
    assert!(!go(j, &Config::default()).ok);
    h.app("Library/PreferencePanes/Panel.prefPane", "com.maker.other");
    assert!(!go(job(1), &Config::default()).ok);
    // an app has it loaded
    let run = start(&there[0]);
    let r = go(job(0), &Config::default());
    assert!(r.note.contains("in use") && there[0].exists(), "{r:?}");
    drop(run);
    std::thread::sleep(std::time::Duration::from_millis(500));
    for i in [0, 2] { let r = go(job(i), &Config::default()); assert!(r.ok && !there[i].exists(), "{r:?}"); }
    assert!(there[1].exists() && not.iter().all(|p| p.exists()));
    for b in quarantine::list() { assert_eq!(quarantine::restore(b.id).unwrap().kept, 0); }
    assert!(there.iter().all(|p| p.exists()));
}

#[test]
fn an_app_in_the_trash_leaves_files_behind() {
    let h = home();
    let dir = [h.h.join("Applications")];
    let app = h.app("Applications/Example.app", "com.example.app");
    h.app("Applications/Other.app", "com.other.app");
    let mine = ["Library/Caches/com.example.app/x", "Library/Preferences/com.example.app.plist"].map(|p| h.put(p, "x"));
    h.put("Library/Application Support/Example/x", "x");
    h.put("Library/Caches/com.other.app/x", "x");
    let bin = h.h.join("away.app");
    let nowhere = |_: &str| Some(false);
    let mut w = trashed::Watch::default();
    assert!(w.look_in(&dir, 1000, &nowhere).is_empty());
    // an update puts it back a moment later
    fs::rename(&app, &bin).unwrap();
    assert!(w.look_in(&dir, 1020, &nowhere).is_empty() && w.look_in(&dir, 1040, &nowhere).is_empty());
    fs::rename(&bin, &app).unwrap();
    assert!(w.look_in(&dir, 1060, &nowhere).is_empty() && w.look_in(&dir, 9000, &nowhere).is_empty());
    // only moved to another folder there
    fs::create_dir(dir[0].join("Tools")).unwrap();
    fs::rename(&app, dir[0].join("Tools/Example.app")).unwrap();
    assert!(w.look_in(&dir, 9020, &nowhere).is_empty() && w.look_in(&dir, 9999, &nowhere).is_empty());
    fs::rename(dir[0].join("Tools/Example.app"), &app).unwrap();
    assert!(w.look_in(&dir, 10_020, &nowhere).is_empty());
    // or to where only Spotlight finds it
    fs::rename(&app, &bin).unwrap();
    assert!(w.look_in(&dir, 11_000, &nowhere).is_empty() && w.look_in(&dir, 11_100, &|id| Some(id == "com.example.app")).is_empty() && w.look_in(&dir, 11_200, &nowhere).is_empty());
    fs::rename(&bin, &app).unwrap();
    assert!(w.look_in(&dir, 12_000, &nowhere).is_empty());
    // while it runs from the Trash its files are in use
    let run = start(&app);
    fs::rename(&app, &bin).unwrap();
    assert!(w.look_in(&dir, 13_000, &nowhere).is_empty() && w.look_in(&dir, 13_100, &nowhere).is_empty());
    drop(run);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let v = w.look_in(&dir, 13_120, &nowhere);
    assert!(v.len() == 1 && v[0].0.name == "Example" && v[0].0.kind == apps::Kind::Gone && v[0].1.len() == 2 && v[0].1.iter().all(|p| p.on && p.by == By::Id), "{v:?}");
    // said once, and removed as any other leftover
    assert!(w.look_in(&dir, 13_200, &nowhere).is_empty());
    let (app, parts) = v[0].clone();
    // it came back before the files were removed
    fs::rename(&bin, dir[0].join("Example.app")).unwrap();
    let r = apps::remove_in(&[Job { app: app.clone(), parts: parts.clone(), reset: true }], &Config::default(), &dir, &nobody).remove(0);
    assert!(!r.ok && r.note.contains("is on this Mac") && mine.iter().all(|p| p.exists()), "{r:?}");
    fs::rename(dir[0].join("Example.app"), &bin).unwrap();
    let r = apps::remove_in(&[Job { app, parts, reset: true }], &Config::default(), &dir, &nobody).remove(0);
    assert!(r.ok && mine.iter().all(|p| !p.exists()) && h.h.join("Library/Application Support/Example/x").exists() && h.h.join("Library/Caches/com.other.app/x").exists(), "{r:?}");
    // what DocMac removes itself has had its question
    fs::rename(&bin, dir[0].join("Example.app")).unwrap();
    h.put("Library/Caches/com.example.app/x", "x");
    assert!(w.look_in(&dir, 14_000, &nowhere).is_empty());
    let a = apps::list_in(&dir).into_iter().find(|a| a.bundle == "com.example.app").unwrap();
    assert!(apps::remove_in(&[Job { app: a, parts: vec![], reset: false }], &Config::default(), &dir, &nobody).remove(0).ok);
    assert!(w.look_in(&dir, 14_020, &nowhere).is_empty() && w.look_in(&dir, 14_200, &nowhere).is_empty());
}

#[test]
fn an_app_may_be_on_its_way_back() {
    let h = home();
    let dir = [h.h.join("Applications")];
    let app = h.app("Applications/Example.app", "com.example.app");
    h.app("Applications/Other.app", "com.other.app");
    h.put("Library/Caches/com.example.app/x", "x");
    let nowhere = |_: &str| Some(false);
    let mut w = trashed::Watch::default();
    assert!(w.look_in(&dir, 1000, &nowhere).is_empty());
    fs::rename(&app, h.h.join("away.app")).unwrap();
    assert!(w.look_in(&dir, 1020, &nowhere).is_empty());
    // Spotlight cannot tell yet
    assert!(w.look_in(&dir, 1100, &|_| None).is_empty() && w.look_in(&dir, 1120, &nowhere).is_empty());
    // the new one is being copied, and does not say what it is
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    for t in [1200, 1300, 1400] { assert!(w.look_in(&dir, t, &nowhere).is_empty(), "{t}"); }
    // nothing in the folder of the apps changes when that is written
    fs::copy(h.h.join("away.app/Contents/Info.plist"), app.join("Contents/Info.plist")).unwrap();
    assert!(w.look_in(&dir, 1500, &nowhere).is_empty() && w.look_in(&dir, 1600, &nowhere).is_empty());
    fs::remove_dir_all(&app).unwrap();
    assert!(w.look_in(&dir, 1700, &nowhere).is_empty());
    assert_eq!(w.look_in(&dir, 1800, &nowhere).len(), 1);
}

#[test]
fn databases_go_and_come_back_whole() {
    use docnux_core::ignore;
    let h = home();
    let at = |n: &str| h.h.join("Library/Application Support/Firefox/Profiles/a.default").join(n);
    let sql = "SQLite format 3\0 and its pages";
    let put = |n: &str, s: &str| { fs::create_dir_all(at("")).unwrap(); fs::write(at(n), s).unwrap(); };
    put("cookies.sqlite", sql);
    put("cookies.sqlite-wal", "newest");
    let cookies = || scan_with(1, |r| r.id == "c-firefox");
    // the user keeps one of them, so the other one stays too
    ignore::add_path(&at("cookies.sqlite")).unwrap();
    assert!(found(&cookies(), "c-firefox").is_empty());
    ignore::clear().unwrap();
    let f = cookies();
    assert_eq!(found(&f, "c-firefox").len(), 2);
    // a file of it that the scan did not see
    put("cookies.sqlite-shm", "x");
    let r = clean_all(&f);
    assert!(r.removed == 0 && r.errors.len() == 2 && at("cookies.sqlite").exists() && at("cookies.sqlite-wal").exists(), "{r:?}");
    fs::remove_file(at("cookies.sqlite-shm")).unwrap();
    let r = clean_all(&f);
    assert!(r.removed == 2 && r.errors.is_empty() && !at("cookies.sqlite-wal").exists(), "{r:?}");
    // the browser has made a new one
    put("cookies.sqlite", sql);
    let id = quarantine::list()[0].id;
    let r = quarantine::restore(id).unwrap();
    assert!(r.done == 0 && r.kept == 2 && !at("cookies.sqlite-wal").exists());
    fs::remove_file(at("cookies.sqlite")).unwrap();
    // or only its changes are left there
    put("cookies.sqlite-wal", "of another");
    assert_eq!(quarantine::restore(id).unwrap().done, 0);
    fs::remove_file(at("cookies.sqlite-wal")).unwrap();
    assert_eq!(quarantine::restore(id).unwrap().done, 2);
    assert!(fs::read_to_string(at("cookies.sqlite")).unwrap() == sql && fs::read_to_string(at("cookies.sqlite-wal")).unwrap() == "newest");
}
