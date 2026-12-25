//! Pending updates (read-only listing) from the system package manager + Flatpak.
use crate::distro::which;
#[cfg(not(target_os = "macos"))]
use crate::distro::{detect, Pkg};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update { pub name: String, pub from: String, pub to: String, pub source: &'static str,
    /// What to open to install it: an app, or its page in the App Store. Empty when there is nothing to open.
    pub open: String }

fn u(name: &str, from: &str, to: &str, source: &'static str) -> Update {
    Update { name: name.into(), from: from.into(), to: to.into(), source, open: String::new() }
}

// Own runner: `dnf check-update` exits 100 when updates exist, so exit code can't gate output.
#[cfg(not(target_os = "macos"))]
fn out(cmd: &str, args: &[&str]) -> String {
    let Some(bin) = which(cmd) else { return String::new() };
    Command::new(bin).args(args).env("LC_ALL", "C").env("HOMEBREW_NO_AUTO_UPDATE", "1").stderr(std::process::Stdio::null()).output()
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

/// `softwareupdate --list`: a line with the label, then one with "Title: …, Version: …".
pub fn parse_softwareupdate(s: &str) -> Vec<Update> {
    s.lines().filter_map(|l| {
        let (title, rest) = l.trim().strip_prefix("Title: ")?.split_once(", Version: ")?;
        Some(u(title, "", rest.split(',').next()?.trim(), "macOS"))
    }).collect()
}

/// `brew outdated --json=v2`. Pinned formulae stay as they are on purpose, so they are not updates.
pub fn parse_brew(s: &str) -> Vec<Update> {
    let v: serde_json::Value = serde_json::from_str(s).unwrap_or_default();
    ["formulae", "casks"].iter().flat_map(|k| v[k].as_array().cloned().unwrap_or_default()).filter(|x| x["pinned"].as_bool() != Some(true)).filter_map(|x| {
        // a list of versions, or one string
        let from = x["installed_versions"].as_array().and_then(|a| a.last()).unwrap_or(&x["installed_versions"]).as_str().unwrap_or("").to_string();
        Some(u(x["name"].as_str()?, &from, x["current_version"].as_str()?, "Homebrew"))
    }).collect()
}

/// What was found, and how many apps were asked for, say nothing about updates, and did not answer.
#[derive(Debug, Clone, Default)]
pub struct Found { pub list: Vec<Update>, pub asked: usize, pub silent: usize, pub failed: usize,
    /// macOS or Homebrew, when it did not answer.
    pub lost: Vec<&'static str> }

/// What a command says, and `None` when it failed. One that is not here has nothing to say.
#[cfg(target_os = "macos")]
fn ask(cmd: &str, args: &[&str]) -> Option<String> {
    let Some(bin) = which(cmd) else { return Some(String::new()) };
    let o = Command::new(bin).args(args).env("LC_ALL", "C").env("HOMEBREW_NO_AUTO_UPDATE", "1").stderr(std::process::Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Asks macOS and Homebrew, and with `makers` also the makers of the other apps. Nothing is installed, and Homebrew does
/// not update itself first either.
#[cfg(target_os = "macos")]
pub fn look(makers: bool) -> Found {
    use crate::mac::makers;
    let mac = std::thread::spawn(|| ask("softwareupdate", &["--list"]).map(|s| parse_softwareupdate(&s)));
    let apps = std::thread::spawn(move || if makers { makers::ask() } else { makers::Answer::default() });
    let brew = ask("brew", &["outdated", "--json=v2"]).map(|s| parse_brew(&s));
    let mac = mac.join().ok().flatten();
    let lost = [("macOS", mac.is_none()), ("Homebrew", brew.is_none())].into_iter().filter(|x| x.1).map(|x| x.0).collect();
    let brew = brew.unwrap_or_default();
    let mut v: Vec<Update> = mac.unwrap_or_default().into_iter().map(|u| Update { open: "updates".into(), ..u }).collect();
    let a = apps.join().unwrap_or_default();
    // what Homebrew can bring is only listed once
    v.extend(a.news.into_iter().filter(|n| !n.cask.as_ref().is_some_and(|c| brew.iter().any(|b| b.name == *c))).map(|n| Update { name: n.name, from: n.from, to: n.to,
        source: if n.page.is_some() { "App Store" } else { "App" }, open: n.page.map_or_else(|| n.app.to_string_lossy().into_owned(), |p| format!("macappstore://apps.apple.com/app/id{p}")) }));
    v.extend(brew);
    Found { list: v, asked: a.asked, silent: a.silent, failed: a.failed.len(), lost }
}
#[cfg(not(target_os = "macos"))]
pub fn look(_: bool) -> Found { Found { list: list(), ..Default::default() } }

#[cfg(not(target_os = "macos"))]
fn list() -> Vec<Update> {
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
    fn softwareupdate() {
        let v = parse_softwareupdate("Software Update Tool\n\nFinding available software\nSoftware Update found the following new or updated software:\n* Label: macOS Sequoia 15.6.1-24G90\n\tTitle: macOS Sequoia 15.6.1, Version: 15.6.1, Size: 1500000KiB, Recommended: YES, Action: restart, \n");
        assert_eq!(v, vec![u("macOS Sequoia 15.6.1", "", "15.6.1", "macOS")]);
        assert!(parse_softwareupdate("Software Update Tool\n\nFinding available software\nNo new software available.\n").is_empty());
    }
    #[test]
    fn brew() {
        let v = parse_brew(r#"{"formulae":[{"name":"jq","installed_versions":["1.6","1.7"],"current_version":"1.7.1","pinned":false,"pinned_version":null},{"name":"node","installed_versions":["20.0"],"current_version":"22.0","pinned":true}],
            "casks":[{"name":"firefox","installed_versions":["130.0"],"current_version":"131.0"},{"name":"old","installed_versions":"1.0","current_version":"2.0"}]}"#);
        assert_eq!(v, vec![u("jq", "1.7", "1.7.1", "Homebrew"), u("firefox", "130.0", "131.0", "Homebrew"), u("old", "1.0", "2.0", "Homebrew")]);
        assert!(parse_brew("Error: something").is_empty());
    }
    #[test]
    fn flatpak() {
        let v = parse_flatpak("org.gimp.GIMP\t2.10\ncom.x.Y\t\n");
        assert_eq!(v.len(), 2); assert_eq!(v[1].to, "");
    }
}
