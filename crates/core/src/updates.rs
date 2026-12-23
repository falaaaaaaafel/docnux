//! Pending updates (read-only listing) from the system package manager + Flatpak.
use crate::distro::{detect, which, Pkg};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update { pub name: String, pub from: String, pub to: String, pub source: &'static str }

fn u(name: &str, from: &str, to: &str, source: &'static str) -> Update {
    Update { name: name.into(), from: from.into(), to: to.into(), source }
}

// Own runner: `dnf check-update` exits 100 when updates exist, so exit code can't gate output.
fn out(cmd: &str, args: &[&str]) -> String {
    let Some(bin) = which(cmd) else { return String::new() };
    Command::new(bin).args(args).env("LC_ALL", "C").stderr(std::process::Stdio::null()).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// "name 1.0-1 -> 1.1-1"
pub fn parse_pacman(s: &str) -> Vec<Update> {
    s.lines().filter_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        (w.len() == 4 && w[2] == "->").then(|| u(w[0], w[1], w[3], "pacman"))
    }).collect()
}

/// "name/suite 2.0 amd64 [upgradable from: 1.0]"
pub fn parse_apt(s: &str) -> Vec<Update> {
    s.lines().filter_map(|l| {
        let (name, rest) = l.split_once('/')?;
        let to = rest.split_whitespace().nth(1)?;
        let from = rest.split("upgradable from: ").nth(1)?.trim_end_matches(']').trim();
        Some(u(name, from, to, "apt"))
    }).collect()
}

/// "name.arch  version  repo"; stops at the "Obsoleting Packages" section.
pub fn parse_dnf(s: &str) -> Vec<Update> {
    let mut v = vec![];
    for l in s.lines() {
        if l.starts_with("Obsoleting") { break; }
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() == 3 && w[0].contains('.') { v.push(u(w[0].rsplit_once('.').map_or(w[0], |x| x.0), "", w[1], "dnf")); }
    }
    v
}

/// "app.id<TAB>version" (version may be empty)
pub fn parse_flatpak(s: &str) -> Vec<Update> {
    s.lines().filter_map(|l| {
        let mut it = l.split('\t');
        let id = it.next()?.trim();
        (!id.is_empty()).then(|| u(id, "", it.next().unwrap_or("").trim(), "flatpak"))
    }).collect()
}

pub fn list() -> Vec<Update> {
    let d = detect();
    let mut v = match d.pkg {
        Pkg::Pacman => parse_pacman(&out("checkupdates", &[])),
        Pkg::Apt => parse_apt(&out("apt", &["list", "--upgradable"])),
        Pkg::Dnf => parse_dnf(&out("dnf", &["check-update", "-q"])),
        _ => vec![],
    };
    if d.flatpak { v.extend(parse_flatpak(&out("flatpak", &["remote-ls", "--updates", "--columns=application,version"]))); }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pacman() { let v = parse_pacman("linux 6.1.1-1 -> 6.1.2-1\nbad line\n"); assert_eq!(v, vec![u("linux", "6.1.1-1", "6.1.2-1", "pacman")]); }
    #[test]
    fn apt() {
        let v = parse_apt("Listing...\ncurl/jammy-updates 7.2 amd64 [upgradable from: 7.1]\n");
        assert_eq!(v, vec![u("curl", "7.1", "7.2", "apt")]);
    }
    #[test]
    fn dnf() {
        let v = parse_dnf("\nbash.x86_64   5.2.1-2.fc39   updates\nObsoleting Packages\nold.noarch 1 2\n");
        assert_eq!(v, vec![u("bash", "", "5.2.1-2.fc39", "dnf")]);
    }
    #[test]
    fn flatpak() {
        let v = parse_flatpak("org.gimp.GIMP\t2.10\ncom.x.Y\t\n");
        assert_eq!(v.len(), 2); assert_eq!(v[1].to, "");
    }
}
