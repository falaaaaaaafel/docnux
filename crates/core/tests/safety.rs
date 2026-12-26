//! Everything that deletes, exercised on real files in a throwaway home directory. DocMac has its own: mac_safety.rs.
#![cfg(not(target_os = "macos"))]
use docnux_core::{catalog, clean, config::Config, distro::{Distro, Pkg}, guard, paths, quarantine, risk, scan};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

/// A fresh $HOME. The tests share the process environment, so they take turns.
fn home() -> (PathBuf, MutexGuard<'static, ()>) {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let h = std::env::temp_dir().join(format!("docnux-safety-{}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    fs::create_dir_all(&h).unwrap();
    std::env::set_var("HOME", &h);
    for v in ["XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME"] { std::env::remove_var(v); }
    (h, g)
}
fn put(p: PathBuf, s: &str) -> PathBuf { fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(&p, s).unwrap(); p }
fn distro() -> Distro { Distro { name: "t".into(), id: "t".into(), pkg: Pkg::None, flatpak: false, snap: false, docker: false, journald: false } }
/// User-scope findings as they would look `days` from now.
fn scan_later(days: i64) -> Vec<scan::Finding> {
    let d = distro();
    let rules: Vec<_> = catalog::build(&d).into_iter().filter(|r| r.scope == catalog::Scope::User).collect();
    scan::scan_at(&rules, &d, &scan::ScanOpts { artifact_days: 45.0 }, &scan::Progress::default(), docnux_core::fmt::now() + days * 86400)
}

#[test]
fn whole_flow_scan_clean_restore() {
    let (h, _g) = home();
    let cache = put(h.join(".cache/pip/wheel"), "cache");
    let hist = put(h.join(".bash_history"), "ls");
    let doc = put(h.join("Documents/thesis.pdf"), "years of work");
    let key = put(h.join(".ssh/id_ed25519"), "secret");
    let app = put(h.join(".local/share/someapp/save"), "level 9");
    let f = scan_later(100);
    let all: Vec<&scan::Finding> = f.iter().filter(|x| x.id != "tmp").collect();
    assert!(all.iter().any(|x| x.id == "pip") && all.iter().any(|x| x.id == "shellhist"), "{all:?}");
    // a dry run touches nothing
    clean::clean(&all, &Config { dry_run: true, ..Default::default() }, &distro(), "t", &|_| {});
    assert!(cache.exists() && hist.exists() && quarantine::list().is_empty());
    // everything selected at once: junk goes, personal files stay, risky items can be undone
    let rep = clean::clean(&all, &Config::default(), &distro(), "t", &|_| {});
    assert!(rep.errors.is_empty(), "{:?}", rep.errors);
    assert!(!cache.exists() && !hist.exists());
    assert!(doc.exists() && key.exists() && app.exists());
    let b = quarantine::list();
    assert_eq!(b.len(), 1);
    assert_eq!(quarantine::restore(b[0].id).unwrap().kept, 0);
    assert_eq!(fs::read_to_string(&hist).unwrap(), "ls");
    assert!(quarantine::list().is_empty());
}

#[test]
fn fresh_files_with_old_dates_are_not_stale() {
    let (h, _g) = home();
    let p = put(h.join(".cache/something/unpacked-today"), "x");
    fs::File::open(&p).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    assert!(!scan_later(0).iter().any(|f| f.id == "user-cache"));
    assert!(scan_later(30).iter().any(|f| f.id == "user-cache"));
}

#[test]
fn batches_in_the_same_second_do_not_overwrite_each_other() {
    let (h, _g) = home();
    let (a, b) = (put(h.join("a"), "first"), put(h.join("b"), "second"));
    for p in [&a, &b] { let mut q = quarantine::new_batch("t"); quarantine::stash(&mut q, p, 1).unwrap(); quarantine::commit(&q); }
    let l = quarantine::list();
    assert_eq!(l.len(), 2);
    for x in l { assert_eq!(quarantine::restore(x.id).unwrap().done, 1); }
    assert_eq!((fs::read_to_string(a).unwrap(), fs::read_to_string(b).unwrap()), ("first".into(), "second".into()));
}

#[test]
fn interrupted_cleanup_is_still_restorable() {
    let (h, _g) = home();
    let (a, b) = (put(h.join("a"), "1"), put(h.join("d/b"), "2"));
    let mut q = quarantine::new_batch("Killed half way");
    quarantine::stash(&mut q, &a, 1).unwrap();
    quarantine::stash(&mut q, &b, 1).unwrap();
    drop(q); // no commit
    let l = quarantine::list();
    assert_eq!((l.len(), l[0].label.as_str(), l[0].entries.len()), (1, "Killed half way", 2));
    assert_eq!(quarantine::restore(l[0].id).unwrap(), quarantine::Restored { done: 2, kept: 0 });
    assert!(a.exists() && b.exists());
}

#[test]
fn restore_never_overwrites_a_newer_file() {
    let (h, _g) = home();
    let (a, b) = (put(h.join("a"), "old"), put(h.join("b"), "old"));
    let mut q = quarantine::new_batch("t");
    for p in [&a, &b] { quarantine::stash(&mut q, p, 1).unwrap(); }
    quarantine::commit(&q);
    fs::write(&a, "new").unwrap();
    assert_eq!(quarantine::restore(q.id).unwrap(), quarantine::Restored { done: 1, kept: 1 });
    assert_eq!(fs::read_to_string(&a).unwrap(), "new");
    fs::remove_file(&a).unwrap();
    assert_eq!(quarantine::restore(q.id).unwrap(), quarantine::Restored { done: 1, kept: 0 });
    assert_eq!(fs::read_to_string(&a).unwrap(), "old");
}

#[test]
fn a_database_comes_back_only_with_its_own_files() {
    let (h, _g) = home();
    let (db, wal) = (h.join("app/cookies.sqlite"), h.join("app/cookies.sqlite-wal"));
    let sql = "SQLite format 3\0 and its pages";
    put(db.clone(), sql); put(wal.clone(), "newest");
    // whatever order they were moved in
    let mut q = quarantine::new_batch("t");
    for p in [&wal, &db] { quarantine::stash(&mut q, p, 1).unwrap(); }
    quarantine::commit(&q);
    put(db.clone(), sql);
    let r = quarantine::restore(q.id).unwrap();
    assert!((r.done, r.kept) == (0, 2) && !wal.exists());
    fs::remove_file(&db).unwrap();
    let r = quarantine::restore(q.id).unwrap();
    assert!((r.done, r.kept) == (2, 0) && fs::read_to_string(&wal).unwrap() == "newest");
}

#[test]
fn round_trip_across_filesystems_keeps_modes_dates_and_links() {
    use std::os::unix::fs::MetadataExt;
    let (h, _g) = home();
    let other = PathBuf::from("/dev/shm");
    if !other.is_dir() || fs::metadata(&other).unwrap().dev() == fs::metadata(&h).unwrap().dev() { eprintln!("skipped: needs /dev/shm"); return; }
    let d = other.join(format!("docnux-{}", std::process::id()));
    let f = put(d.join("private/run.sh"), "#!/bin/sh");
    fs::set_permissions(&f, fs::Permissions::from_mode(0o750)).unwrap();
    fs::set_permissions(d.join("private"), fs::Permissions::from_mode(0o500)).unwrap();
    std::os::unix::fs::symlink("nowhere", d.join("dangling")).unwrap();
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    fs::File::open(&f).unwrap().set_modified(t).unwrap();
    let mut q = quarantine::new_batch("t");
    quarantine::stash(&mut q, &d, 1).unwrap();
    quarantine::commit(&q);
    assert!(!d.exists());
    assert_eq!(quarantine::restore(q.id).unwrap().done, 1);
    let m = fs::metadata(&f).unwrap();
    assert_eq!((m.mode() & 0o777, m.modified().unwrap()), (0o750, t));
    assert_eq!(fs::metadata(d.join("private")).unwrap().mode() & 0o777, 0o500);
    assert_eq!(fs::read_link(d.join("dangling")).unwrap(), Path::new("nowhere"));
    guard::remove(&d).unwrap();
}

#[test]
fn quarantine_is_private_and_purge_removes_read_only_trees() {
    let (h, _g) = home();
    let f = put(h.join("mod/pkg/file"), "x");
    fs::set_permissions(f.parent().unwrap(), fs::Permissions::from_mode(0o500)).unwrap();
    let mut q = quarantine::new_batch("t");
    quarantine::stash(&mut q, &h.join("mod"), 1).unwrap();
    quarantine::commit(&q);
    assert_eq!(fs::metadata(quarantine::dir()).unwrap().permissions().mode() & 0o777, 0o700);
    quarantine::purge(q.id).unwrap();
    assert!(quarantine::list().is_empty() && !quarantine::dir().join(q.id.to_string()).exists());
}

#[test]
fn home_and_its_main_folders_are_protected() {
    let (h, _g) = home();
    for p in [h.clone(), h.parent().unwrap().into(), h.join(".config"), h.join(".local/share"), h.join(".cache"), h.join(".ssh"),
        h.join(".gnupg/x"), paths::app_data(), quarantine::dir().parent().unwrap().into(), "/etc".into(), "/usr".into()] {
        assert!(guard::protected(&p), "{p:?}");
    }
    assert!(!guard::protected(&h.join(".config/someapp")));
    // a cache variable that points at home must not turn home into a cache
    for bad in [h.clone(), h.parent().unwrap().into(), "/".into(), "relative".into()] {
        std::env::set_var("XDG_CACHE_HOME", &bad);
        assert_eq!(paths::cache(), h.join(".cache"), "{bad:?}");
    }
}

#[test]
fn mounted_filesystems_are_never_emptied() {
    let (_h, _g) = home();
    assert!(guard::no_mounts(Path::new("/proc")).is_err());
    assert!(guard::no_mounts(Path::new("/")).is_err());
    assert!(guard::no_mounts(&std::env::temp_dir().join("docnux-no-such-dir")).is_ok());
}

#[test]
fn uninstall_leftovers_match_exact_names_only() {
    use docnux_core::apps::{leftovers, App, Kind};
    let (h, _g) = home();
    for d in ["Code", "codex", "codeium", "google-chrome", "fonts"] { put(h.join(".config").join(d).join("x"), "x"); }
    let of = |n: &str| leftovers(&App { name: n.into(), id: n.into(), kind: Kind::Pkg, bytes: 0, desc: String::new() }).into_iter().map(|x| x.0).collect::<Vec<_>>();
    assert_eq!(of("code"), [h.join(".config/Code")]);
    assert_eq!(of("google-chrome-stable"), [h.join(".config/google-chrome")]);
    assert!(of("fonts").is_empty());
}

#[test]
fn newest_kernel_is_found_by_number_not_by_text() {
    let v: Vec<String> = ["linux-image-6.8.0-9-generic", "linux-image-6.8.0-101-generic", "linux-image-6.8.0-45-generic"].map(String::from).into();
    assert_eq!(scan::newest(&v), Some(1));
    assert_eq!(scan::newest(&[]), None);
}

#[test]
fn irreplaceable_things_are_never_in_the_safe_tier() {
    let (h, _g) = home();
    for p in [".m2/repository/org/x", ".bash_history", ".local/share/Trash/files/x", ".local/share/recently-used.xbel"] { put(h.join(p), "x"); }
    put(h.join("proj/venv/pyvenv.cfg"), "x");
    let f = scan_later(400);
    for id in ["maven", "shellhist", "trash", "recent", "artifacts"] {
        let x = f.iter().find(|x| x.id == id).unwrap_or_else(|| panic!("{id} not found"));
        assert!(x.items.iter().all(|i| risk::tier(i.risk) != risk::Tier::Safe), "{id}: {:?}", x.items);
    }
}

#[test]
fn temp_files_in_use_are_left_alone() {
    let (_h, _g) = home();
    let base = PathBuf::from("/tmp").join(format!("docnux-open-{}", std::process::id()));
    let (busy, idle) = (put(base.with_extension("busy").join("f"), "x"), put(base.with_extension("idle").join("f"), "x"));
    let _held = fs::File::open(&busy).unwrap();
    let f = scan_later(50);
    let names: Vec<_> = f.iter().filter(|x| x.id == "tmp").flat_map(|x| &x.items).map(|i| i.name.clone()).collect();
    let name = |p: &Path| p.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned();
    assert!(names.contains(&name(&idle)) && !names.contains(&name(&busy)), "{names:?}");
    for p in [busy, idle] { fs::remove_dir_all(p.parent().unwrap()).unwrap(); }
}

#[test]
fn a_running_cleanup_keeps_its_batch() {
    let (h, _g) = home();
    let (a, b) = (put(h.join("a"), "1"), put(h.join("b"), "2"));
    let mut q = quarantine::new_batch("t");
    quarantine::stash(&mut q, &a, 1).unwrap();
    // neither restored, nor deleted, nor listed while files still come in
    assert!(quarantine::list().is_empty());
    assert!(quarantine::restore(q.id).is_err() && quarantine::purge(q.id).is_err());
    quarantine::stash(&mut q, &b, 1).unwrap();
    quarantine::commit(&q);
    assert_eq!(quarantine::list().len(), 1);
    assert_eq!(quarantine::restore(q.id).unwrap(), quarantine::Restored { done: 2, kept: 0 });
    assert!(a.exists() && b.exists() && !quarantine::dir().join(q.id.to_string()).exists());
}

#[test]
fn restore_leaves_a_file_that_is_on_no_list() {
    let (h, _g) = home();
    let a = put(h.join("a"), "1");
    let mut q = quarantine::new_batch("t");
    quarantine::stash(&mut q, &a, 1).unwrap();
    quarantine::commit(&q);
    let stray = put(quarantine::dir().join(q.id.to_string()).join("7"), "nobody knows");
    assert_eq!(quarantine::restore(q.id).unwrap().done, 1);
    assert!(a.exists() && stray.exists());
}

#[test]
fn folders_picked_in_space_lens() {
    use docnux_core::lens::{may_move, Node};
    let (h, _g) = home();
    for p in ["Projects/site/a", "Documents/Work/a", "Dokumente/a", "Videos/Trip/clip", ".config/app/a", "snap/x/a", "Shared/deep/.stfolder/x", "Synced/.dropbox", "Synced/Team/a", "Busy/a"] { put(h.join(p), "x"); }
    put(h.join(".config/user-dirs.dirs"), "XDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\n");
    let node = |p: &str| Node { name: p.into(), path: h.join(p), bytes: 1, is_dir: h.join(p).is_dir() };
    // what the system and the apps count on, under the names of this language too
    for p in ["Documents", "Dokumente", "Videos", ".config", ".config/app", "snap", "snap/x", ""] { assert!(may_move(&node(p)).is_err(), "{p}"); }
    assert!(may_move(&Node { name: "x".into(), path: "/etc".into(), bytes: 1, is_dir: true }).is_err());
    for p in ["Projects", "Documents/Work", "Videos/Trip", "Projects/site/a", ".config/app/a"] { assert!(may_move(&node(p)).is_ok(), "{p}"); }
    let busy = fs::File::open(h.join("Busy/a")).unwrap();
    let cfg = Config { quarantine_days: 0, ..Default::default() };
    let r = clean::trash_picked(&["Projects", "Documents/Work", "Videos", "Shared", "Synced/Team", "Busy"].map(node), docnux_core::fmt::now() + 60, &cfg, "Space Lens");
    assert!(r.removed == 2 && r.errors.len() == 4, "{r:?}");
    drop(busy);
    for p in ["Videos/Trip/clip", "Shared/deep/.stfolder/x", "Synced/Team/a", "Busy/a"] { assert!(h.join(p).exists(), "{p}"); }
    // whole folders always stop in Quarantine first, whatever the settings say
    let q = &quarantine::list()[0];
    assert_eq!(q.entries.len(), 2);
    assert_eq!(quarantine::restore(q.id).unwrap().done, 2);
    assert!(h.join("Projects/site/a").exists() && h.join("Documents/Work/a").exists());
}

fn age(p: &std::path::Path, secs: i64) {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(secs as u64);
    fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
}

#[test]
fn a_duplicate_only_goes_while_another_copy_is_there() {
    let (h, _g) = home();
    let f = |n: &str| put(h.join("Documents").join(n), "same");
    let (a, b, c) = (f("a"), f("b"), f("c"));
    let now = docnux_core::fmt::now();
    let cfg = Config::default();
    let dup = |p: &PathBuf, stays: &[&PathBuf]| clean::Duplicate { path: p.clone(), bytes: 4, stays: stays.iter().map(|p| ((*p).clone(), 4)).collect() };
    let go = |v: &[clean::Duplicate], seen: i64| clean::trash_duplicates(v, seen, &cfg, "t");
    // the copy that was to stay is gone, is another file now, or was never named
    fs::remove_file(&c).unwrap();
    let r = go(&[dup(&a, &[&c])], now + 60);
    assert!(r.removed == 0 && r.errors[0].contains("so this one stays") && a.exists(), "{r:?}");
    assert!(go(&[dup(&a, &[]), dup(&b, &[&b])], now + 60).removed == 0 && a.exists() && b.exists());
    fs::write(&c, "longer than before").unwrap();
    assert!(go(&[dup(&a, &[&c])], now + 60).removed == 0 && a.exists());
    // the same size, but written after the scan, also with an old date
    age(&b, 5000);
    let r = go(&[dup(&a, &[&b]), dup(&b, &[&a])], now - 60);
    assert!(r.removed == 0 && r.errors.iter().all(|e| e.contains("changed since the scan")), "{r:?}");
    // two moves that count on each other leave one
    let r = go(&[dup(&a, &[&b]), dup(&b, &[&a])], now + 60);
    assert!(r.removed == 1 && r.errors.len() == 1 && !a.exists() && b.exists(), "{r:?}");
}

#[test]
fn a_folder_from_space_lens_stays_for_a_day_without_quarantine() {
    let (h, _g) = home();
    let f = put(h.join("Projects/x/a"), "x");
    let cfg = Config { quarantine_days: 0, ..Default::default() };
    let now = docnux_core::fmt::now();
    // one file as well, because the page says so for both
    let node = |p: PathBuf| docnux_core::lens::Node { name: "x".into(), is_dir: p.is_dir(), path: p, bytes: 1 };
    let r = clean::trash_picked(&[node(f.clone())], now + 60, &cfg, "Space Lens");
    assert!(r.quarantined == 1 && !f.exists(), "{r:?}");
    quarantine::purge_old_at(0, now + 3600);
    assert_eq!(quarantine::list().len(), 1);
    quarantine::purge_old_at(0, now + 2 * 86400);
    assert!(quarantine::list().is_empty());
}

#[test]
fn a_flatpak_leaves_the_files_of_the_package_with_its_name() {
    use docnux_core::apps::{leftovers, App, Kind};
    let (h, _g) = home();
    let native = put(h.join(".config/Gimp/rc"), "x");
    let own = put(h.join(".var/app/org.gimp.GIMP/config/rc"), "x");
    let app = |kind, id: &str| App { name: "Gimp".into(), id: id.into(), kind, bytes: 0, desc: String::new() };
    let of = |a: &App| leftovers(a).into_iter().map(|l| l.0).collect::<Vec<_>>();
    assert_eq!(of(&app(Kind::Flatpak, "org.gimp.GIMP")), [own.ancestors().nth(2).unwrap()]);
    assert_eq!(of(&app(Kind::Pkg, "gimp")), [native.parent().unwrap()]);
}

#[test]
fn what_waits_in_quarantine_is_not_offered_again() {
    let (h, _g) = home();
    let f = put(h.join("Videos/a"), &"x".repeat(9000));
    let cfg = Config::default();
    assert_eq!(clean::trash_files(&[(f.clone(), 9000)], &cfg, "t").removed, 1);
    let held = quarantine::dir();
    assert!(fs::read_dir(&held).unwrap().count() == 1 && docnux_core::lens::largest(&[h.clone()], 1000, 9, docnux_core::fmt::now()).is_empty());
    for p in [held.clone(), held.parent().unwrap().into(), held.join(quarantine::list()[0].id.to_string())] { assert_eq!(clean::trash_files(&[(p, 1)], &cfg, "t").removed, 0); }
    assert_eq!(quarantine::restore(quarantine::list()[0].id).unwrap().done, 1);
    assert!(f.exists());
}
