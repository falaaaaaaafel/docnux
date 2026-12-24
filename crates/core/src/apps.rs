//! Uninstaller: installed apps per package manager + leftover detection.
use crate::config::Config;
use crate::distro::{Distro, Pkg};
use crate::uninstall::{By, Done, Job, Part};
use crate::{clean, paths, proto, walk};
use crate::scan::run_cmd;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind { Pkg, Flatpak }

#[derive(Clone, Debug)]
pub struct App { pub name: String, pub id: String, pub kind: Kind, pub bytes: u64, pub desc: String }
impl App {
    /// Tells it apart from every other app in the list.
    pub fn key(&self) -> String { format!("{:?}:{}", self.kind, self.id) }
}

fn libish(n: &str) -> bool {
    n.starts_with("lib") || n.starts_with("linux-") || n.starts_with("python3-") || n.starts_with("python-") || n.starts_with("perl-")
        || n.ends_with("-dev") || n.ends_with("-devel") || n.ends_with("-libs") || n.ends_with("-data") || n.ends_with("-common")
        || n.ends_with("-doc") || n.ends_with("-dbg") || n.starts_with("gir1.2-") || n.starts_with("fonts-") || n.starts_with("lib64")
}

fn parse_mixed(s: &str) -> u64 {
    let s = s.trim().replace("iB", "B").replace('\u{a0}', " ");
    let mut it = s.split_whitespace();
    let n: f64 = it.next().and_then(|x| x.replace(',', ".").parse().ok()).unwrap_or(0.0);
    let m = match it.next().unwrap_or("B").to_ascii_uppercase().as_str() { "KB" => 1024.0, "MB" => 1048576.0, "GB" => 1073741824.0, _ => 1.0 };
    (n * m) as u64
}

pub fn list(d: &Distro) -> Vec<App> {
    let mut v = vec![];
    match d.pkg {
        Pkg::Pacman => if let Some(o) = run_cmd("pacman", &["-Qei"]) {
            let (mut n, mut desc, mut sz) = (String::new(), String::new(), 0u64);
            for l in o.lines() {
                if l.trim().is_empty() { if !n.is_empty() { v.push(App { name: n.clone(), id: n.clone(), kind: Kind::Pkg, bytes: sz, desc: desc.clone() }); n.clear(); } continue; }
                if let Some((k, val)) = l.split_once(':') {
                    match k.trim() { "Name" => n = val.trim().into(), "Description" => desc = val.trim().into(), "Installed Size" => sz = parse_mixed(val), _ => {} }
                }
            }
            if !n.is_empty() { v.push(App { name: n.clone(), id: n, kind: Kind::Pkg, bytes: sz, desc }); }
        },
        Pkg::Apt => if let Some(o) = run_cmd("dpkg-query", &["-W", "-f=${Package}\t${Installed-Size}\t${Section}\t${binary:Summary}\n"]) {
            for l in o.lines() {
                let t: Vec<&str> = l.split('\t').collect();
                if t.len() >= 4 && !libish(t[0]) && !matches!(t[2], "libs" | "libdevel" | "oldlibs" | "kernel") {
                    v.push(App { name: t[0].into(), id: t[0].into(), kind: Kind::Pkg, bytes: t[1].trim().parse::<u64>().unwrap_or(0) * 1024, desc: t[3].into() });
                }
            }
        },
        Pkg::Dnf | Pkg::Zypper => if let Some(o) = run_cmd("rpm", &["-qa", "--qf", "%{NAME}\t%{SIZE}\t%{SUMMARY}\n"]) {
            for l in o.lines() {
                let t: Vec<&str> = l.split('\t').collect();
                if t.len() >= 3 && !libish(t[0]) && !t[0].starts_with("gpg-pubkey") { v.push(App { name: t[0].into(), id: t[0].into(), kind: Kind::Pkg, bytes: t[1].parse().unwrap_or(0), desc: t[2].into() }); }
            }
        },
        Pkg::Apk => if let Some(o) = run_cmd("apk", &["info", "-s", "-q"]) { let _ = o; },
        _ => {}
    }
    if d.flatpak {
        if let Some(o) = run_cmd("flatpak", &["list", "--app", "--columns=application,name,size"]) {
            for l in o.lines() {
                let t: Vec<&str> = l.split('\t').collect();
                if t.len() >= 3 { v.push(App { name: t[1].into(), id: t[0].into(), kind: Kind::Flatpak, bytes: parse_mixed(t[2]), desc: format!("Flatpak · {}", t[0]) }); }
            }
        }
    }
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}

/// Leftover config/cache/data directories that belong to an app.
pub fn leftovers(a: &App) -> Vec<(PathBuf, u64)> {
    // Only exact names count. A near match ("code" and "codex") would throw away another app's data.
    const SHARED: &[&str] = &["applications", "autostart", "dconf", "docnux", "cleanmylinux", "environment.d", "flatpak", "fonts",
        "icons", "keyrings", "mime", "sounds", "systemd", "themes", "trash"];
    let norm = |s: &str| s.to_lowercase().replace(['-', '_', ' '], "");
    let mut base = a.name.as_str();
    for suffix in ["-bin", "-git", "-stable"] { base = base.strip_suffix(suffix).unwrap_or(base); }
    let key = norm(base);
    let mut out = vec![];
    let bases = [paths::config(), paths::cache(), paths::data(), paths::home().join(".local/state"), paths::home().join(".var/app")];
    for b in bases {
        let Ok(rd) = std::fs::read_dir(&b) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            // a Flatpak has its own folder. The one with its plain name is that of the same app from a package
            let hit = if a.kind == Kind::Flatpak { n == a.id } else { norm(&n) == key };
            if hit && !SHARED.contains(&n.to_lowercase().as_str()) { let p = e.path(); let s = walk::usage(&p).bytes; out.push((p, s)); }
        }
    }
    out
}

/// `leftovers`, each of them ticked.
pub fn parts(a: &App) -> Vec<Part> { leftovers(a).into_iter().map(|(path, bytes)| Part { path, bytes, by: By::Id, admin: false, on: true }).collect() }

/// The programs that you run right now, as the paths they were started from.
fn running() -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let mut v = vec![];
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        if !e.metadata().is_ok_and(|m| m.uid() == paths::uid()) { continue; }
        v.extend(std::fs::read_link(e.path().join("exe")));
        // a script runs inside its interpreter, and shows up only here
        if let Ok(c) = std::fs::read(e.path().join("cmdline")) {
            v.extend(c.split(|b| *b == 0).take(2).map(|a| PathBuf::from(String::from_utf8_lossy(a).into_owned())).filter(|p| p.is_absolute()));
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Files of a package, as its package manager lists them.
fn files_of(d: &Distro, name: &str) -> Vec<PathBuf> {
    let o = match d.pkg {
        Pkg::Pacman => run_cmd("pacman", &["-Qlq", "--", name]),
        Pkg::Apt => run_cmd("dpkg", &["-L", "--", name]),
        Pkg::Dnf | Pkg::Zypper => run_cmd("rpm", &["-ql", "--", name]),
        _ => None,
    };
    o.unwrap_or_default().lines().filter(|l| l.starts_with('/') && !l.ends_with('/')).map(PathBuf::from).collect()
}

/// Does a file of the package run? /bin and /usr/bin are often the same folder, so the real path counts as well.
fn runs(files: &[PathBuf], running: &[PathBuf]) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let is_file = |p: &PathBuf| p.is_file();
    files.iter().filter(|p| is_file(p)).any(|f| running.contains(f) || running.contains(&real(f)))
}

/// Every package that is there, as name, architecture and state, where the package manager tells them.
fn packages(d: &Distro) -> Option<String> {
    match d.pkg {
        Pkg::Pacman => run_cmd("pacman", &["-Qq"]),
        Pkg::Apt => run_cmd("dpkg-query", &["-W", "-f=${Package} ${Architecture} ${db:Status-Status}\n"]),
        Pkg::Dnf | Pkg::Zypper => run_cmd("rpm", &["-qa", "--qf", "%{NAME}\n"]),
        _ => None,
    }
}
/// Is `name` gone? No, when there is no list, when the list is empty, or when the package is half removed.
fn gone(list: Option<&str>, name: &str) -> bool {
    let (name, arch) = name.split_once(':').map_or((name, None), |(n, a)| (n, Some(a)));
    list.is_some_and(|l| !l.trim().is_empty() && !l.lines().any(|l| {
        let f: Vec<&str> = l.split(' ').collect();
        f[0] == name && (arch.is_none() || f.get(1).copied() == arch) && !f.get(2).is_some_and(|s| ["not-installed", "config-files"].contains(s))
    }))
}
/// Why `name` stayed, from the answer of the helper: a reason of its own, or the one for all of them.
fn reason(r: &proto::Response, name: &str) -> String {
    let own = r.errors.iter().find_map(|e| e.strip_prefix(name)?.strip_prefix(": "));
    own.or(Some(r.message.as_str()).filter(|m| !m.is_empty())).unwrap_or("not removed").to_string()
}

/// Remove the apps and move their leftovers to Quarantine. One transaction for each package manager, so there is one
/// question for a password at most.
pub fn remove(jobs: Vec<Job>, cfg: &Config, d: &Distro) -> Vec<Done> {
    if cfg.dry_run { return jobs.iter().map(|j| Done { name: j.app.name.clone(), ok: true, note: "Would be removed".into(), freed: j.bytes(), quarantined: 0 }).collect(); }
    let running = running();
    let boxes: Vec<String> = if d.flatpak { run_cmd("flatpak", &["ps", "--columns=application"]).unwrap_or_default().lines().map(|l| l.trim().to_string()).collect() } else { vec![] };
    let mut out: Vec<Option<Done>> = jobs.iter().map(|j| {
        let open = match j.app.kind { Kind::Flatpak => boxes.contains(&j.app.id), Kind::Pkg => runs(&files_of(d, &j.app.id), &running) };
        open.then(|| Done::no(j, "Skipped because it is open. Quit it first"))
    }).collect();
    let names: Vec<String> = jobs.iter().zip(&out).filter(|(j, o)| o.is_none() && j.app.kind == Kind::Pkg).map(|(j, _)| j.app.id.clone()).collect();
    if !names.is_empty() {
        let r = proto::call(&proto::Request::PkgRemove { manager: d.pkg.label().into(), names }).unwrap_or_else(|e| proto::Response { message: e, ..Default::default() });
        // some can be gone although not all of it went well
        if !r.ok {
            let list = packages(d);
            for (j, o) in jobs.iter().zip(&mut out).filter(|(j, o)| o.is_none() && j.app.kind == Kind::Pkg) { if !gone(list.as_deref(), &j.app.id) { *o = Some(Done::no(j, reason(&r, &j.app.id))); } }
        }
    }
    for (j, o) in jobs.iter().zip(&mut out).filter(|(j, o)| o.is_none() && j.app.kind == Kind::Flatpak) {
        if let Err(e) = uninstall_flatpak(&j.app.id) { *o = Some(Done::no(j, e)); }
    }
    jobs.iter().zip(out).map(|(j, o)| o.unwrap_or_else(|| {
        let left: Vec<(PathBuf, u64)> = j.parts.iter().map(|p| (p.path.clone(), p.bytes)).collect();
        let rep = clean::trash_files(&left, cfg, &format!("Leftovers of {}", j.app.name));
        let mut note = if rep.quarantined > 0 { format!("Removed, {} of leftovers moved to Quarantine", crate::fmt::bytes(rep.quarantined)) } else { "Removed".into() };
        if !rep.errors.is_empty() { note += &format!(". {} leftover files stayed: {}", rep.errors.len(), rep.errors[0]); }
        Done { name: j.app.name.clone(), ok: true, note, freed: j.app.bytes + rep.freed, quarantined: rep.quarantined }
    })).collect()
}

pub fn uninstall_flatpak(id: &str) -> Result<(), String> {
    let ok = std::process::Command::new("flatpak").args(["uninstall", "-y", "--noninteractive", id]).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("flatpak failed".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn open_programs_are_recognised() {
        let me = std::env::current_exe().unwrap();
        let r = running();
        assert!(runs(&["/etc/hostname".into(), me.clone()], &r) && !runs(&["/etc/hostname".into(), me.with_extension("other")], &r));
        // the same program through a link, as /bin and /usr/bin are
        let l = std::env::temp_dir().join(format!("docnux-link-{}", std::process::id()));
        let _ = std::fs::remove_file(&l);
        std::os::unix::fs::symlink(&me, &l).unwrap();
        assert!(runs(&[l.clone()], &r));
        std::fs::remove_file(&l).unwrap();
    }
    #[test]
    fn each_package_has_its_own_reason() {
        let r = proto::Response { message: "all".into(), errors: vec!["gimp-data: needs it".into(), "gimp: other".into()], ..Default::default() };
        assert!(reason(&r, "gimp") == "other" && reason(&r, "gimp-data") == "needs it" && reason(&r, "x") == "all" && reason(&Default::default(), "x") == "not removed");
    }
    #[test]
    fn only_a_package_that_is_gone_is_gone() {
        let l = Some("bash amd64 installed\nvlc amd64 unpacked\nzoom amd64 half-installed\nold amd64 config-files\nwine i386 not-installed\nwine amd64 installed\n");
        for n in ["bash", "vlc", "zoom", "wine", "wine:amd64"] { assert!(!gone(l, n), "{n}"); }
        for n in ["old", "wine:i386", "gimp"] { assert!(gone(l, n), "{n}"); }
        assert!(!gone(None, "x") && !gone(Some("\n"), "x") && gone(Some("bash\n"), "x") && !gone(Some("bash\n"), "bash"));
    }
    #[test]
    fn dry_run_removes_nothing() {
        let a = App { name: "x".into(), id: "x".into(), kind: Kind::Pkg, bytes: 5, desc: String::new() };
        let j = Job { app: a, parts: vec![Part { path: "/nowhere".into(), bytes: 7, by: By::Id, admin: false, on: true }], reset: false };
        let r = remove(vec![j], &Config { dry_run: true, ..Default::default() }, &crate::distro::detect());
        assert!(r[0].ok && r[0].freed == 12);
    }
}
