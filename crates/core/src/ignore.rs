//! What DocMac leaves alone because you said so: files, folders, apps, and whole lines of a scan. The list is asked when
//! something is offered, and once more right before anything moves.
use crate::paths;
use serde::{Deserialize, Serialize};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A file, or a folder with everything in it.
    Path,
    /// An app by its identifier, with everything it keeps in ~/Library.
    App,
    /// A line of the scan, such as "Shell & REPL history".
    Rule,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry { pub kind: Kind, pub id: String, pub name: String }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub entries: Vec<Entry>,
    /// There is a list, but it cannot be read. Nobody knows what is on it, so nothing may be removed.
    pub broken: bool,
}

/// Is `p` the same as `base`, or inside it? Upper and lower case count as the same, as on the disk of a Mac.
fn inside(p: &Path, base: &str) -> bool {
    let (p, b) = (p.as_os_str().as_bytes(), base.as_bytes());
    !b.is_empty() && p.len() >= b.len() && p[..b.len()].eq_ignore_ascii_case(b) && (p.len() == b.len() || p[b.len()] == b'/')
}

impl List {
    fn of(&self, kind: Kind) -> impl Iterator<Item = &str> { self.entries.iter().filter(move |e| e.kind == kind).map(|e| e.id.as_str()) }

    /// Is `p` on the list, or in a folder that is?
    pub fn holds(&self, p: &Path) -> bool { self.of(Kind::Path).any(|b| inside(p, b)) }
    /// The same, and also when something on the list is inside `p`: that would go along with it.
    pub fn touches(&self, p: &Path) -> bool { self.holds(p) || p.to_str().is_none_or(|p| self.of(Kind::Path).any(|b| inside(Path::new(b), p))) }
    /// `id` is the identifier of an app, or of a helper of it.
    pub fn app(&self, id: &str) -> bool {
        self.of(Kind::App).any(|a| !a.is_empty() && id.len() >= a.len() && id.as_bytes()[..a.len()].eq_ignore_ascii_case(a.as_bytes()) && (id.len() == a.len() || id.as_bytes()[a.len()] == b'.'))
    }
    /// Is one of these an app on the list? They are identifiers in lower case, and "com.example.*" is every one that starts so.
    pub fn any_app(&self, names: &[impl AsRef<str>]) -> bool {
        names.iter().map(|n| n.as_ref()).any(|n| match n.strip_suffix('*') { Some(s) => s.contains('.') && self.of(Kind::App).any(|a| a.to_lowercase().starts_with(s)), None => self.app(n) })
    }
    pub fn rule(&self, id: &str) -> bool { self.of(Kind::Rule).any(|r| r == id) }

    fn parse(s: &str) -> List { match serde_json::from_str(s) { Ok(entries) => List { entries, broken: false }, Err(_) => List { broken: true, ..List::default() } } }
    fn load(f: &Path) -> List {
        match std::fs::read_to_string(f) { Ok(s) => List::parse(&s), Err(e) if e.kind() == std::io::ErrorKind::NotFound => List::default(), Err(_) => List { broken: true, ..List::default() } }
    }
}

fn file() -> PathBuf { paths::app_config().join("ignored.json") }

/// The list as it was read or saved last, with the file it is from.
static NOW: RwLock<Option<(PathBuf, Arc<List>)>> = RwLock::new(None);

pub fn now() -> Arc<List> {
    let f = file();
    if let Some((of, l)) = &*NOW.read().unwrap_or_else(|e| e.into_inner()) { if *of == f { return l.clone(); } }
    let l = Arc::new(List::load(&f));
    *NOW.write().unwrap_or_else(|e| e.into_inner()) = Some((f, l.clone()));
    l
}

fn save(entries: Vec<Entry>) -> Result<(), String> {
    let f = file();
    if let Some(d) = f.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    let s = serde_json::to_string_pretty(&entries).map_err(|e| e.to_string())?;
    paths::write_atomic(&f, s.as_bytes()).map_err(|e| e.to_string())?;
    *NOW.write().unwrap_or_else(|e| e.into_inner()) = Some((f, Arc::new(List { entries, broken: false })));
    Ok(())
}

/// Put something on the list. What is on it already stays as it is.
pub fn add(new: Entry) -> Result<(), String> {
    let l = now();
    if l.broken { return Err("the list of what to leave alone cannot be read. Clear it in Settings first".into()); }
    if new.id.is_empty() || (new.kind == Kind::Path && (!new.id.starts_with('/') || new.id == "/")) { return Err("cannot be put on the list".into()); }
    if l.entries.iter().any(|e| e.kind == new.kind && e.id == new.id) { return Ok(()); }
    let mut v = l.entries.clone();
    v.push(new);
    save(v)
}
pub fn add_path(p: &Path) -> Result<(), String> { add(path(p).ok_or("cannot be put on the list")?) }
pub fn path(p: &Path) -> Option<Entry> {
    let p = as_stored(p);
    Some(Entry { kind: Kind::Path, name: p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned(), id: p.to_str()?.into() })
}
/// A letter such as é can be written in two ways, and a dialog may give the other one than the disk. A scan compares
/// with what the disk says, so take the names from there.
fn as_stored(p: &Path) -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    let mut at = PathBuf::new();
    for c in p.components() {
        let next = at.join(c);
        let name = c.as_os_str();
        at = if name.is_ascii() { next } else {
            let same = |m: &std::fs::Metadata| std::fs::symlink_metadata(&next).is_ok_and(|n| (n.dev(), n.ino()) == (m.dev(), m.ino()));
            let all: Vec<PathBuf> = std::fs::read_dir(&at).into_iter().flatten().flatten().filter(|e| e.metadata().is_ok_and(|m| same(&m))).map(|e| e.path()).collect();
            // a file can have several names. One of them may be exactly this one
            if all.contains(&next) { next } else { all.into_iter().next().unwrap_or(next) }
        };
    }
    at
}

/// Take these off the list.
pub fn remove(gone: &[Entry]) -> Result<(), String> { let l = now(); if l.broken { return Err("the list cannot be read".into()); } save(l.entries.iter().filter(|e| !gone.contains(e)).cloned().collect()) }
/// Take everything off, also when the list cannot be read.
pub fn clear() -> Result<(), String> { save(vec![]) }

#[cfg(test)]
mod tests {
    use super::*;
    fn list(v: &[(Kind, &str)]) -> List { List { entries: v.iter().map(|(k, i)| Entry { kind: *k, id: i.to_string(), name: String::new() }).collect(), broken: false } }

    #[test]
    fn folders_and_what_is_in_them() {
        let l = list(&[(Kind::Path, "/Users/me/Movies/Keep"), (Kind::Path, "/Users/me/a.txt")]);
        for p in ["/Users/me/Movies/Keep", "/Users/me/Movies/Keep/x/y.mov", "/users/ME/movies/keep/x", "/Users/me/a.txt"] { assert!(l.holds(Path::new(p)) && l.touches(Path::new(p)), "{p}"); }
        for p in ["/Users/me/Movies/Keeper", "/Users/me/Movies/Kee", "/Users/me/a.txt.old", "/Users/you/a.txt"] { assert!(!l.holds(Path::new(p)) && !l.touches(Path::new(p)), "{p}"); }
        // a folder that would take something on the list along
        assert!(!l.holds(Path::new("/Users/me/Movies")) && l.touches(Path::new("/Users/me/Movies")));
        assert!(!List::default().touches(Path::new("/x")));
    }
    #[test]
    fn apps_and_lines() {
        let l = list(&[(Kind::App, "com.example.App"), (Kind::Rule, "shellhist")]);
        assert!(l.app("com.example.app") && l.app("com.example.app.helper") && !l.app("com.example.app2") && !l.app("com.example") && !l.app(""));
        let any = |n: &str| l.any_app(&["other", n]);
        assert!(any("com.example.app") && any("com.example.*") && !any("com.example.apple") && !any("example") && !any("app*") && !any("*"));
        assert!(l.rule("shellhist") && !l.rule("shell"));
        assert!(!l.holds(Path::new("com.example.App")));
    }
    #[test]
    fn names_as_the_disk_has_them() {
        let d = std::env::temp_dir().join(format!("docnux-ignore-{}", std::process::id()));
        let f = d.join("Caf\u{e9}/x.txt");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "x").unwrap();
        assert_eq!(as_stored(&f), f);
        // the other way to write it is the same file on a Mac, and no file elsewhere
        let other = d.join("Cafe\u{301}/x.txt");
        assert_eq!(as_stored(&other), if cfg!(target_os = "macos") { f } else { other });
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_damaged_list_is_not_an_empty_one() {
        assert!(List::parse("[{\"kind\":").broken && List::parse("{}").broken);
        assert_eq!(List::parse("[]"), List::default());
        let v = vec![Entry { kind: Kind::Path, id: "/a".into(), name: "a".into() }];
        assert_eq!(List::parse(&serde_json::to_string(&v).unwrap()).entries, v);
    }
}
