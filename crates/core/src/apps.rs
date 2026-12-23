//! Uninstaller: installed apps per package manager + leftover detection.
use crate::distro::{Distro, Pkg};
use crate::paths;
use crate::scan::run_cmd;
use crate::walk;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind { Pkg, Flatpak }

#[derive(Clone, Debug)]
pub struct App { pub name: String, pub id: String, pub kind: Kind, pub bytes: u64, pub desc: String }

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
            let hit = norm(&n) == key || (a.kind == Kind::Flatpak && n == a.id);
            if hit && !SHARED.contains(&n.to_lowercase().as_str()) { let p = e.path(); let s = walk::usage(&p).bytes; out.push((p, s)); }
        }
    }
    out
}

pub fn uninstall_flatpak(id: &str) -> Result<(), String> {
    let ok = std::process::Command::new("flatpak").args(["uninstall", "-y", "--noninteractive", id]).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("flatpak failed".into()) }
}
