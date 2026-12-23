use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pkg { Pacman, Apt, Dnf, Zypper, Apk, Xbps, Portage, None }

impl Pkg {
    pub fn label(self) -> &'static str {
        match self {
            Pkg::Pacman => "pacman", Pkg::Apt => "apt", Pkg::Dnf => "dnf", Pkg::Zypper => "zypper",
            Pkg::Apk => "apk", Pkg::Xbps => "xbps", Pkg::Portage => "portage", Pkg::None => "-",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Distro {
    pub name: String,
    pub id: String,
    pub pkg: Pkg,
    pub flatpak: bool,
    pub snap: bool,
    pub docker: bool,
    pub journald: bool,
}

pub fn which(bin: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let p = dir.join(bin);
        if p.is_file() { return Some(p); }
    }
    for dir in ["/usr/sbin", "/sbin", "/usr/bin", "/bin"] {
        let p = PathBuf::from(dir).join(bin);
        if p.is_file() { return Some(p); }
    }
    None
}

pub fn detect() -> Distro {
    let mut name = "Linux".to_string();
    let mut id = "linux".to_string();
    if let Ok(s) = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")) {
        for l in s.lines() {
            let unq = |v: &str| v.trim().trim_matches('"').to_string();
            if let Some(v) = l.strip_prefix("PRETTY_NAME=") { name = unq(v); }
            else if let Some(v) = l.strip_prefix("ID=") { id = unq(v); }
        }
    }
    let pkg = if which("pacman").is_some() { Pkg::Pacman }
        else if which("apt-get").is_some() { Pkg::Apt }
        else if which("dnf").is_some() { Pkg::Dnf }
        else if which("zypper").is_some() { Pkg::Zypper }
        else if which("apk").is_some() { Pkg::Apk }
        else if which("xbps-remove").is_some() { Pkg::Xbps }
        else if which("emerge").is_some() { Pkg::Portage }
        else { Pkg::None };
    Distro {
        name, id, pkg,
        flatpak: which("flatpak").is_some(),
        snap: which("snap").is_some(),
        docker: which("docker").is_some(),
        journald: which("journalctl").is_some(),
    }
}
