//! Startup manager: XDG autostart entries + systemd user services.
use crate::paths;
use crate::scan::run_cmd;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind { Desktop, Systemd }

#[derive(Clone, Debug)]
pub struct Entry { pub name: String, pub desc: String, pub id: String, pub kind: Kind, pub enabled: bool, pub system: bool }

fn user_dir() -> PathBuf { paths::config().join("autostart") }

fn parse_desktop(path: &PathBuf) -> Option<(String, String, bool)> {
    let s = std::fs::read_to_string(path).ok()?;
    let (mut name, mut desc, mut hidden) = (String::new(), String::new(), false);
    let mut in_entry = false;
    for l in s.lines() {
        let l = l.trim();
        if l.starts_with('[') { in_entry = l == "[Desktop Entry]"; continue; }
        if !in_entry { continue; }
        if let Some(v) = l.strip_prefix("Name=") { if name.is_empty() { name = v.into(); } }
        else if let Some(v) = l.strip_prefix("Comment=") { if desc.is_empty() { desc = v.into(); } }
        else if l == "Hidden=true" || l == "X-GNOME-Autostart-enabled=false" { hidden = true; }
    }
    if name.is_empty() { name = path.file_stem()?.to_string_lossy().into(); }
    Some((name, desc, !hidden))
}

pub fn list() -> Vec<Entry> {
    let mut map: HashMap<String, Entry> = HashMap::new();
    for (dir, system) in [(PathBuf::from("/etc/xdg/autostart"), true), (user_dir(), false)] {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map_or(true, |x| x != "desktop") { continue; }
            let fname = e.file_name().to_string_lossy().into_owned();
            if let Some((name, desc, enabled)) = parse_desktop(&p) {
                let was_system = system || map.get(&fname).map_or(false, |x| x.system);
                map.insert(fname.clone(), Entry { name, desc: if desc.is_empty() { "Autostart desktop".into() } else { desc }, id: fname, kind: Kind::Desktop, enabled, system: was_system });
            }
        }
    }
    let mut v: Vec<Entry> = map.into_values().collect();
    if let Some(o) = run_cmd("systemctl", &["--user", "list-unit-files", "--type=service", "--no-legend", "--no-pager"]) {
        for l in o.lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() >= 2 && matches!(t[1], "enabled" | "disabled") && !t[0].ends_with("@.service") {
                v.push(Entry { name: t[0].trim_end_matches(".service").into(), desc: "systemd service (user)".into(), id: t[0].into(), kind: Kind::Systemd, enabled: t[1] == "enabled", system: false });
            }
        }
    }
    v.sort_by(|a, b| b.enabled.cmp(&a.enabled).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

pub fn set(e: &Entry, on: bool) -> Result<(), String> {
    match e.kind {
        Kind::Systemd => {
            let ok = std::process::Command::new("systemctl").args(["--user", if on { "enable" } else { "disable" }, &e.id]).status().map_err(|x| x.to_string())?.success();
            if ok { Ok(()) } else { Err("systemctl failed".into()) }
        }
        Kind::Desktop => {
            let up = user_dir().join(&e.id);
            let src = if up.exists() { up.clone() } else { PathBuf::from("/etc/xdg/autostart").join(&e.id) };
            let s = std::fs::read_to_string(&src).map_err(|x| x.to_string())?;
            let mut lines: Vec<String> = s.lines().filter(|l| !l.trim().starts_with("Hidden=") && !l.trim().starts_with("X-GNOME-Autostart-enabled=")).map(String::from).collect();
            if !on { if let Some(i) = lines.iter().position(|l| l.trim() == "[Desktop Entry]") { lines.insert(i + 1, "Hidden=true".into()); } }
            std::fs::create_dir_all(user_dir()).map_err(|x| x.to_string())?;
            std::fs::write(&up, lines.join("\n") + "\n").map_err(|x| x.to_string())
        }
    }
}
