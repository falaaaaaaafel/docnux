//! What installer packages (.pkg) put on this Mac, read from the receipts that macOS keeps.
use super::{admin, package};
use crate::scan::run_cmd;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct Pkg { pub id: String, pub files: Vec<PathBuf> }

/// The receipts themselves, `<id>.plist` and `<id>.bom`.
pub const RECEIPTS: &str = "/private/var/db/receipts";

pub fn valid_id(id: &str) -> bool { !id.is_empty() && id.len() < 200 && !id.starts_with(['-', '.']) && id.chars().all(|c| c.is_alphanumeric() || ".-_ +".contains(c)) }

/// Every package on this Mac that is not from Apple. `None` when one of them cannot be read: then nobody knows which files are its own, so
/// none may be taken for those of another package.
pub fn all() -> Option<Arc<Vec<Pkg>>> {
    static SEEN: Mutex<Option<((i64, i64), Arc<Vec<Pkg>>)>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    // every installation changes this folder
    let m = std::fs::metadata(RECEIPTS).ok()?;
    let now = (m.mtime(), m.mtime_nsec());
    if let Some((t, v)) = &*seen { if *t == now { return Some(v.clone()); } }
    let v = Arc::new(read()?);
    *seen = Some((now, v.clone()));
    Some(v)
}

fn read() -> Option<Vec<Pkg>> {
    let ids = run_cmd("/usr/sbin/pkgutil", &["--pkgs"])?;
    let ids: Vec<&str> = ids.lines().filter(|l| !l.is_empty() && !l.starts_with("com.apple.")).collect();
    let v: Option<Vec<Option<Pkg>>> = ids.into_par_iter().map(|id| {
        if id.starts_with('-') { return None; }
        let info = plist::Value::from_reader(std::io::Cursor::new(run_cmd("/usr/sbin/pkgutil", &["--pkg-info-plist", id])?)).ok()?.into_dictionary()?;
        let text = |k: &str| info.get(k).and_then(|v| v.as_string()).unwrap_or("").to_string();
        if !matches!(text("volume").as_str(), "/" | "") { return Some(None); }
        let base = Path::new("/").join(text("install-location"));
        Some(Some(Pkg { id: id.into(), files: run_cmd("/usr/sbin/pkgutil", &["--files", id])?.lines().filter_map(|l| real(&base.join(l))).collect() }))
    }).collect();
    Some(v?.into_iter().flatten().collect())
}

/// Receipts say /etc and /var, which are links. `None` for a path that is written in an odd way.
fn real(p: &Path) -> Option<PathBuf> {
    let p: PathBuf = p.components().filter(|c| !matches!(c, Component::CurDir)).collect();
    if !p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_))) { return None; }
    Some(if ["/etc", "/var", "/tmp"].iter().any(|t| p.starts_with(t)) { Path::new("/private").join(p.strip_prefix("/").ok()?) } else { p })
}

/// The packages that `app` came with: those that list it, and those named after it.
pub fn of<'a>(app: &Path, bundle: &str, all: &'a [Pkg]) -> Vec<&'a Pkg> {
    let id = bundle.to_lowercase();
    let named = |p: &str| id.matches('.').count() >= 2 && p.to_lowercase().strip_prefix(&id).is_some_and(|r| r.is_empty() || r.starts_with('.'));
    all.iter().filter(|p| valid_id(&p.id)).filter(|p| !app.as_os_str().is_empty() && p.files.iter().any(|f| f.starts_with(app)) || named(&p.id)).collect()
}

/// Another app that is still here and came with the same packages. It may need the same files.
pub fn also(app: &Path, mine: &[&Pkg]) -> bool {
    mine.iter().flat_map(|p| &p.files).any(|f| f.extension().is_some_and(|e| e == "app") && f.starts_with("/Applications") && !f.starts_with(app) && f.exists()
        && !f.ancestors().skip(1).any(|a| a.extension().is_some_and(|e| e == "app")))
}

/// What the packages in `mine` put on the Mac besides the app, and no other package did. A folder is taken as a whole
/// only when everything in it came with them; otherwise its files are taken one by one.
pub fn payload(mine: &[&Pkg], all: &[Pkg]) -> Vec<PathBuf> {
    let listed: HashSet<&Path> = mine.iter().flat_map(|p| p.files.iter().map(|f| f.as_path())).collect();
    if listed.is_empty() { return vec![]; }
    // every file of another package, and every folder that holds one. Names can be written in more than one way for the
    // same file, so go by the file itself
    let others: HashSet<&Path> = all.iter().filter(|p| !mine.iter().any(|m| m.id == p.id)).flat_map(|p| p.files.iter().flat_map(|f| f.ancestors())).collect();
    let others: HashSet<(u64, u64)> = others.into_par_iter().filter_map(inode).collect();
    let free = |p: &Path| inode(p).is_some_and(|i| !others.contains(&i));
    let mut below: HashMap<&Path, Vec<&Path>> = HashMap::new();
    let mut tops = vec![];
    for f in &listed {
        match f.parent() { Some(d) if listed.contains(d) => below.entry(d).or_default().push(f), _ => tops.push(*f) }
    }
    let mut out = vec![];
    while let Some(p) = tops.pop() {
        // other apps are apps of their own, with a row of their own
        if p.starts_with("/Applications") { continue; }
        let Ok(md) = std::fs::symlink_metadata(p) else { continue };
        let dir = md.is_dir();
        if admin::place(p, true) && free(p) && if dir { whole(p, &listed) } else { !homebrew(p) } { out.push(p.to_path_buf()); }
        else if dir { tops.extend(below.remove(p).unwrap_or_default()); }
    }
    // Apple's packages can have a hundred thousand files, so ask about the few that matter here
    let only = |p: &PathBuf| p.to_str().and_then(|s| run_cmd("/usr/sbin/pkgutil", &["--file-info", s])).is_some_and(|o| o.lines().filter_map(|l| l.strip_prefix("pkgid: ")).all(|id| mine.iter().any(|m| m.id == id.trim())));
    let mut out: Vec<PathBuf> = out.into_par_iter().filter(only).collect();
    out.sort();
    out
}

fn inode(p: &Path) -> Option<(u64, u64)> { std::fs::symlink_metadata(p).ok().map(|m| (m.dev(), m.ino())) }

/// Is none of its files on the Mac any more? Folders do not count, many packages list the same ones.
pub fn done(p: &Pkg) -> bool { p.files.iter().all(|f| std::fs::symlink_metadata(f).map_or(true, |m| m.is_dir())) }

fn whole(dir: &Path, listed: &HashSet<&Path>) -> bool {
    // a bundle is one thing, also when a program wrote something into it later
    if dir.file_name().is_some_and(package::by_name) { return true; }
    fn known(dir: &Path, listed: &HashSet<&Path>) -> bool {
        std::fs::read_dir(dir).is_ok_and(|rd| rd.into_iter().all(|e| e.is_ok_and(|e| e.file_name() == ".DS_Store"
            || (listed.contains(e.path().as_path()) && (!e.file_type().is_ok_and(|t| t.is_dir()) || package::by_name(&e.file_name()) || known(&e.path(), listed))))))
    }
    known(dir, listed)
}

/// Homebrew links its programs into /usr/local as well.
fn homebrew(p: &Path) -> bool {
    std::fs::read_link(p).is_ok_and(|to| to.components().any(|c| ["Cellar", "Caskroom", "Homebrew", "homebrew"].iter().any(|h| c.as_os_str() == *h)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packages_of_an_app() {
        let p = |id: &str, f: &[&str]| Pkg { id: id.into(), files: f.iter().map(PathBuf::from).collect() };
        let all = [p("com.example.pkg.main", &["/Applications", "/Applications/Example.app"]), p("com.example.app.tools", &["/usr/local/bin/ex"]), p("com.example.apps", &["/usr/local/bin/no"]), p("org.other", &["/Applications/Example.app2"])];
        let ids: Vec<&str> = of(Path::new("/Applications/Example.app"), "com.example.app", &all).iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["com.example.pkg.main", "com.example.app.tools"]);
    }
    #[test]
    fn odd_paths() {
        assert_eq!(real(Path::new("/./usr/local/bin/x")), Some("/usr/local/bin/x".into()));
        assert_eq!(real(Path::new("/etc/paths.d/x")), Some("/private/etc/paths.d/x".into()));
        assert_eq!(real(Path::new("/usr/local/../../etc/x")), None);
        assert!(valid_id("com.example.pkg") && !valid_id("--volume") && !valid_id("a/b") && !valid_id(""));
    }
}
