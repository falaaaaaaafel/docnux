use docnux_core::*;
use std::fs;
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cml-test-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn bubbles_never_overlap_and_stay_on_the_canvas() {
    for n in [0usize, 1, 2, 3, 9, 24] {
        let v: Vec<f32> = (0..n).map(|i| 1.0e10 / (1.0 + i as f32).powf(1.6)).collect();
        let (c, w, h) = lens::pack(&v, 1.2);
        assert_eq!(c.len(), n);
        for (i, a) in c.iter().enumerate() {
            assert!(a.x.abs() + a.r <= w / 2.0 + 1e-3 && a.y.abs() + a.r <= h / 2.0 + 1e-3, "{n}: {a:?} outside {w} x {h}");
            for b in &c[..i] { assert!((a.x - b.x).hypot(a.y - b.y) >= a.r + b.r, "{n}: {a:?} overlaps {b:?}"); }
        }
    }
    // area follows size
    let (c, ..) = lens::pack(&[4.0, 1.0], 1.2);
    assert!((c[0].r / c[1].r - 2.0).abs() < 1e-3);
}

#[test]
fn risk_orders_sensibly() {
    let cache = risk::risk(&risk::Features { regen: 0.9, sens: 0.0, in_use: false, age_days: 60.0, bytes: 1 << 30 });
    let hist = risk::risk(&risk::Features { regen: 0.05, sens: 0.9, in_use: false, age_days: 60.0, bytes: 1 << 20 });
    let busy = risk::risk(&risk::Features { regen: 0.9, sens: 0.1, in_use: true, age_days: 60.0, bytes: 1 << 30 });
    assert!(cache < 0.25 && hist > 0.6 && busy > cache + 0.3, "{cache} {hist} {busy}");
}

#[test]
fn plan_meets_target_minimally() {
    let c = vec![(0, 100, 0.05), (1, 80, 0.1), (2, 500, 0.5), (3, 60, 0.02)];
    let p = risk::plan_target(&c, 150, 0.3);
    let sum: u64 = p.iter().map(|i| c[*i].1).sum();
    assert!(sum >= 150 && !p.contains(&2));
    assert!(p.len() <= 2);
}

#[test]
#[cfg(not(target_os = "macos"))] // mac_safety.rs has these for DocMac
fn guard_blocks_dangerous_paths() {
    let home = paths::home();
    assert!(guard::validate_child(&home, &[home.clone()]).is_err());
    assert!(guard::validate_under(std::path::Path::new("/usr/bin/ls"), &guard::system_roots()).is_err());
    assert!(guard::validate_under(std::path::Path::new("/tmp/../etc/passwd"), &guard::system_roots()).is_err());
    assert!(guard::validate_under(std::path::Path::new("/tmp"), &guard::system_roots()).is_err());
    assert!(guard::validate_under(&home.join(".ssh/id_rsa"), &[home.clone()]).is_err());
}

#[test]
#[cfg(not(target_os = "macos"))] // mac_safety.rs has these for DocMac
fn guard_rejects_symlink_escape() {
    let d = tmp("sym");
    let outside = tmp("out");
    fs::write(outside.join("secret"), "x").unwrap();
    std::os::unix::fs::symlink(&outside, d.join("link")).unwrap();
    // child path whose parent is a symlink to somewhere else must not validate against the real root
    assert!(guard::validate_child(&d.join("link/secret"), &[d.clone()]).is_err());
    // removing a symlink must not touch its target
    guard::remove(&d.join("link")).unwrap();
    assert!(outside.join("secret").exists());
}

#[test]
fn rotated_log_filter() {
    use catalog::Filter::Rotated;
    for n in ["syslog.1", "auth.log.2.gz", "messages.old", "x.log-20240101.xz"] { assert!(Rotated.matches(n), "{n}"); }
    for n in ["syslog", "auth.log", "wtmp", "btmp"] { assert!(!Rotated.matches(n), "{n}"); }
}

#[test]
fn dupes_found_and_hardlinks_ignored() {
    let d = tmp("dup");
    let big = vec![7u8; 200_000];
    fs::write(d.join("a.bin"), &big).unwrap();
    fs::write(d.join("b copy.bin"), &big).unwrap();
    fs::hard_link(d.join("a.bin"), d.join("hard.bin")).unwrap();
    let mut other = big.clone(); other[199_999] = 8;
    fs::write(d.join("c.bin"), &other).unwrap(); // same size + same head, different tail
    let g = dupes::find(&[d.clone()], 1024, &dupes::Progress::default());
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0].files.len(), 2);
    assert!(g[0].files[g[0].keep].path.ends_with("a.bin"));
}

#[test]
#[cfg(not(target_os = "macos"))] // mac_safety.rs has these for DocMac
fn quarantine_roundtrip() {
    let d = tmp("q");
    std::env::set_var("XDG_DATA_HOME", d.join("data"));
    let f = d.join("victim.txt");
    fs::write(&f, "hello").unwrap();
    let mut b = quarantine::new_batch("t");
    quarantine::stash(&mut b, &f, 5).unwrap();
    quarantine::commit(&b);
    assert!(!f.exists());
    assert_eq!(quarantine::list().len(), 1);
    assert_eq!(quarantine::restore(b.id).unwrap().done, 1);
    assert_eq!(fs::read_to_string(&f).unwrap(), "hello");
}

#[test]
fn walk_usage_counts_files() {
    let d = tmp("walk");
    fs::create_dir_all(d.join("a/b")).unwrap();
    fs::write(d.join("a/b/x"), vec![1u8; 10_000]).unwrap();
    fs::write(d.join("y"), vec![1u8; 10_000]).unwrap();
    let u = walk::usage(&d);
    assert_eq!(u.files, 2);
    assert!(u.bytes >= 20_000);
}

#[test]
fn history_growth_and_forecast() {
    use docnux_core::history::*;
    let day = 86400i64;
    let pts: Vec<(i64, u64, u64)> = (0..10).map(|i| (1_000_000 + i * day, 100_000_000_000 + i as u64 * 2_000_000_000, 500_000_000_000)).collect();
    let g = growth_per_day(&pts).unwrap();
    assert!((g - 2.0e9).abs() < 1.0e6, "slope {g}");
    let d = days_until_full(g, 118_000_000_000, 500_000_000_000).unwrap();
    assert!((d - 191.0).abs() < 1.0, "days {d}");
    assert!(growth_per_day(&pts[..1]).is_none());
    let (line, area, mn, mx) = chart(&pts);
    assert!(line.starts_with('M') && area.ends_with('Z') && mn < mx);
}

#[test]
fn doctor_score_monotonic() {
    use docnux_core::doctor::*;
    let mk = |s| Check { id: "x", title: String::new(), detail: String::new(), status: s, metric: None, fix: None };
    let ok = score(&[mk(Status::Ok)]);
    let warn = score(&[mk(Status::Ok), mk(Status::Warn)]);
    let bad = score(&[mk(Status::Ok), mk(Status::Bad)]);
    assert_eq!(ok, 100);
    assert!(warn < ok && bad < warn);
}

#[test]
fn legacy_data_moves_once_and_never_overwrites() {
    let base = std::env::temp_dir().join(format!("docnux-mig-{}", std::process::id()));
    let (old, new) = (base.join("cleanmylinux"), base.join("docnux"));
    std::fs::create_dir_all(old.join("quarantine/1")).unwrap();
    std::fs::write(old.join("quarantine/1/0"), b"keep me").unwrap();
    assert!(paths::move_dir(&old, &new));
    assert_eq!(std::fs::read(new.join("quarantine/1/0")).unwrap(), b"keep me");
    assert!(!old.exists());
    // a second legacy directory must not clobber the migrated one
    std::fs::create_dir_all(&old).unwrap();
    assert!(!paths::move_dir(&old, &new));
    assert!(old.exists() && new.join("quarantine/1/0").exists());
    std::fs::remove_dir_all(&base).unwrap();
}
