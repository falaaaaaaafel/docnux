//! Startup manager: the LaunchAgents in your own Library. Login items and the agents of the whole Mac are left to System
//! Settings, because only macOS may change those.
use crate::paths::{self, home};
use crate::scan::run_cmd;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Agent }

#[derive(Clone, Debug)]
pub struct Entry { pub name: String, pub desc: String, pub id: String, pub kind: Kind, pub enabled: bool, pub system: bool }

fn dir() -> PathBuf { home().join("Library/LaunchAgents") }

/// `launchctl print-disabled`: lines like `"com.example.agent" => disabled` (`=> true` before macOS 13).
pub fn parse_disabled(s: &str) -> Vec<String> {
    s.lines().filter_map(|l| {
        let (label, state) = l.trim().split_once("=>")?;
        matches!(state.trim(), "disabled" | "true").then(|| label.trim().trim_matches('"').to_string())
    }).collect()
}

pub fn list() -> Vec<Entry> {
    let off = parse_disabled(&run_cmd("launchctl", &["print-disabled", &format!("gui/{}", paths::uid())]).unwrap_or_default());
    let mut v: Vec<Entry> = std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "plist")).filter_map(|p| {
        let d = crate::mac::plist(&p)?;
        let id = d.get("Label")?.as_string()?.to_string();
        let args = d.get("ProgramArguments").and_then(|a| a.as_array()).and_then(|a| a.first()).and_then(|a| a.as_string());
        let program = d.get("Program").and_then(|x| x.as_string()).or(args).unwrap_or("").to_string();
        // the agent can also be switched off inside its own file
        let enabled = !off.contains(&id) && d.get("Disabled").and_then(|x| x.as_boolean()) != Some(true);
        Some(Entry { name: friendly(&id, &program), desc: if program.is_empty() { id.clone() } else { program }, id, kind: Kind::Agent, enabled, system: false })
    }).collect();
    v.sort_by(|a, b| b.enabled.cmp(&a.enabled).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

/// "Example" from /Applications/Example.app/…, or else the label.
fn friendly(id: &str, program: &str) -> String {
    program.split('/').find_map(|p| p.strip_suffix(".app")).map(String::from).unwrap_or_else(|| id.to_string())
}

/// macOS remembers this switch itself; the agent's file is not changed. It counts from the next time you log in.
pub fn set(e: &Entry, on: bool) -> Result<(), String> {
    let target = format!("gui/{}/{}", paths::uid(), e.id);
    let o = std::process::Command::new("launchctl").args([if on { "enable" } else { "disable" }, &target]).output().map_err(|x| x.to_string())?;
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("launchctl failed").to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_services() {
        let s = "\tdisabled services = {\n\t\t\"com.example.a\" => disabled\n\t\t\"com.example.b\" => enabled\n\t\t\"com.example.c\" => true\n\t}\n\tlogin item associations = {\n\t}\n";
        assert_eq!(parse_disabled(s), ["com.example.a", "com.example.c"]);
    }
    #[test]
    fn names() {
        assert_eq!(friendly("com.example.x", "/Applications/Example.app/Contents/MacOS/x"), "Example");
        assert_eq!(friendly("com.example.x", "/usr/local/bin/x"), "com.example.x");
    }
}
