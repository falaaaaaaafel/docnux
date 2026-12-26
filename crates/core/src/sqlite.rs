//! A SQLite database can keep its newest changes in files next to it. Without them it loses those changes, and next to
//! another database they would be written into that one. So these files only go, and come back, together.
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

const ENDS: [&str; 3] = ["-wal", "-shm", "-journal"];

pub fn there(p: &Path) -> bool { std::fs::symlink_metadata(p).is_ok() }

/// Where the files next to the database `p` would be.
fn beside(p: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    ENDS.iter().map(move |e| { let mut s = p.as_os_str().to_os_string(); s.push(e); s.into() })
}
/// The database that `p` would belong to, going by its name.
pub fn of(p: &Path) -> Option<PathBuf> {
    let n = p.file_name()?.to_str()?;
    ENDS.iter().find_map(|e| n.strip_suffix(e)).filter(|b| !b.is_empty()).map(|b| p.with_file_name(b))
}
/// Is there a database at `p`?
fn is(p: &Path) -> bool {
    let mut b = [0u8; 16];
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()) && std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b == b"SQLite format 3\0"
}

/// Is everything that belongs together with `p` in `all`?
pub fn whole(p: &Path, all: &HashSet<PathBuf>) -> bool {
    let db = of(p).filter(|b| there(b)).unwrap_or(p.into());
    all.contains(&db) && beside(&db).all(|x| all.contains(&x) || !there(&x))
}

/// May `file` go back to `orig`? `all` came from one cleanup, and of it `back` is in its place again.
pub fn fits(orig: &Path, file: &Path, all: &HashSet<PathBuf>, back: &HashSet<PathBuf>) -> bool {
    match of(orig) {
        Some(db) if all.contains(&db) => back.contains(&db),
        // it came there later, or has changed since
        Some(db) if is(&db) => false,
        _ => !is(file) || !beside(orig).any(|x| there(&x)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DB: &[u8] = b"SQLite format 3\0 and the rest";

    #[test]
    fn a_database_and_its_files_stay_together() {
        let d = std::env::temp_dir().join(format!("docnux-sqlite-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = |n: &str| d.join(n);
        let set = |v: &[&str]| v.iter().map(|n| p(n)).collect::<HashSet<_>>();
        for n in ["a", "a-wal", "b-journal", "c"] { std::fs::write(p(n), DB).unwrap(); }
        assert!(whole(&p("a"), &set(&["a", "a-wal"])) && whole(&p("a-wal"), &set(&["a", "a-wal"])));
        assert!(!whole(&p("a"), &set(&["a"])) && !whole(&p("a-wal"), &set(&["a-wal"])));
        // its database is gone, or it has no other files
        assert!(whole(&p("b-journal"), &set(&["b-journal"])) && whole(&p("c"), &set(&["c"])));

        let (none, all) = (HashSet::new(), set(&["x", "x-wal"]));
        assert!(fits(&p("x"), &p("a"), &all, &none));
        assert!(!fits(&p("x-wal"), &p("c"), &all, &none) && fits(&p("x-wal"), &p("c"), &all, &set(&["x"])));
        // another database is there now, or a file of one
        assert!(!fits(&p("c-wal"), &p("a-wal"), &set(&["c-wal"]), &none) && !fits(&p("a"), &p("c"), &set(&["a"]), &none));
        // files that only have such a name
        std::fs::write(p("trip"), "a text").unwrap();
        assert!(fits(&p("trip-journal"), &p("trip"), &set(&["trip-journal"]), &none) && fits(&p("a"), &p("trip"), &set(&["a"]), &none));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
