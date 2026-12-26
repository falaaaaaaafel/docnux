//! The Quarantine on both systems. A file of its own, because it needs a home folder that no other test changes.
use docnux_core::quarantine;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The page and the job that deletes what is past its limit look at the same moment when the app opens, and a cleanup
/// may start then. Looking hides nothing, and keeps nothing from being moved, restored or deleted.
#[test]
fn quarantine_can_be_read_while_others_read_it() {
    let h = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("docnux-readers-{}", std::process::id()));
    fs::create_dir_all(&h).unwrap();
    std::env::set_var("HOME", &h);
    std::env::remove_var("XDG_DATA_HOME");
    let file = |n: &str| { let p = h.join(n); fs::write(&p, n).unwrap(); p };
    let ids: Vec<i64> = (0..6).map(|i| {
        let mut b = quarantine::new_batch("kept");
        quarantine::stash(&mut b, &file(&format!("kept{i}")), 1).unwrap();
        quarantine::commit(&b);
        b.id
    }).collect();
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let readers: Vec<_> = (0..3).map(|_| s.spawn(|| {
            let mut short = 0;
            while !stop.load(Ordering::Relaxed) { let l = quarantine::list(); std::thread::sleep(Duration::from_micros(300)); if !ids.iter().all(|i| l.iter().any(|b| b.id == *i)) { short += 1; } }
            short
        })).collect();
        let mut wrong = vec![];
        for i in 0..150 {
            let p = file(&format!("moved{i}"));
            let mut b = quarantine::new_batch("moved");
            if let Err(e) = quarantine::stash(&mut b, &p, 1) { wrong.push(format!("stash {e}")); continue; }
            quarantine::commit(&b);
            let r = if i % 2 == 0 { quarantine::restore(b.id).map(|_| ()) } else { quarantine::purge(b.id) };
            if let Err(e) = r { wrong.push(format!("back {e}")); }
        }
        stop.store(true, Ordering::Relaxed);
        let short: i32 = readers.into_iter().map(|r| r.join().unwrap()).sum();
        assert!(short == 0 && wrong.is_empty(), "{short} lists were not complete, {} of 150 failed: {:?}", wrong.len(), wrong.first());
    });
    let _ = fs::remove_dir_all(&h);
}
