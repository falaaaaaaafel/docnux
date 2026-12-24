//! Background programs that launchd starts: the agents in your own Library, and the agents and services of the whole Mac.
use super::plist;
use crate::paths::{self, home};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const AGENTS: &str = "/Library/LaunchAgents";
pub const DAEMONS: &str = "/Library/LaunchDaemons";
pub const HELPERS: &str = "/Library/PrivilegedHelperTools";
pub fn own() -> PathBuf { home().join("Library/LaunchAgents") }

#[derive(Clone, Debug)]
pub struct Service {
    pub file: PathBuf, pub label: String, pub program: Option<PathBuf>,
    /// Identifiers of the apps that it says it belongs to.
    pub of: Vec<String>,
    /// Switched off inside its own file.
    pub off: bool,
}

pub fn read(file: &Path) -> Option<Service> {
    let d = plist(file)?;
    let label = d.get("Label")?.as_string()?.to_string();
    let first = d.get("ProgramArguments").and_then(|a| a.as_array()).and_then(|a| a.first()).and_then(|a| a.as_string());
    let program = d.get("Program").and_then(|x| x.as_string()).or(first).map(PathBuf::from);
    let of = match d.get("AssociatedBundleIdentifiers") {
        Some(plist::Value::String(s)) => vec![s.clone()],
        Some(plist::Value::Array(a)) => a.iter().filter_map(|x| x.as_string().map(String::from)).collect(),
        _ => vec![],
    };
    Some(Service { file: file.into(), label, program, of, off: d.get("Disabled").and_then(|x| x.as_boolean()) == Some(true) })
}

/// Everything in `dir` that is not Apple's.
pub fn list(dir: &Path) -> Vec<Service> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "plist"))
        .filter_map(|p| read(&p)).filter(|s| !s.label.starts_with("com.apple.")).collect()
}

/// A name that launchd takes, and that cannot be mistaken for a path or an option.
pub fn valid(label: &str) -> bool { !label.is_empty() && label.len() < 250 && !label.starts_with(['-', '.']) && !label.contains(['/', '\n', '\0']) }

/// Where launchd keeps it: with the system, or with a user who is logged in.
pub fn domain(file: &Path, uid: u32) -> String { if file.starts_with(DAEMONS) { "system".into() } else { format!("gui/{uid}") } }

pub fn launchctl(args: &[&str]) -> Result<(), String> {
    let o = Command::new("/bin/launchctl").args(args).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("launchctl failed").to_string()) }
}

/// Services that were stopped so that their files can move. Whatever is still in its place when this ends starts again.
pub struct Stopped(Vec<(String, PathBuf)>);
impl Stopped {
    pub fn new(files: &[PathBuf], uid: u32) -> Stopped {
        let v: Vec<(String, PathBuf)> = files.iter().filter_map(|f| {
            let s = read(f).filter(|s| valid(&s.label) && !s.label.starts_with("com.apple."))?;
            let d = domain(f, uid);
            // fails when it does not run, and then there is nothing to start again either
            launchctl(&["bootout", &format!("{d}/{}", s.label)]).ok().map(|_| (d, f.clone()))
        }).collect();
        if !v.is_empty() { std::thread::sleep(Duration::from_millis(1200)); }
        Stopped(v)
    }
}
impl Drop for Stopped {
    fn drop(&mut self) { for (d, f) in &self.0 { if f.exists() { let _ = launchctl(&["bootstrap", d, &f.to_string_lossy()]); } } }
}

/// `launchctl print-disabled`: lines like `"com.example.agent" => disabled` (`=> true` before macOS 13).
pub fn parse_disabled(s: &str) -> Vec<String> {
    s.lines().filter_map(|l| {
        let (label, state) = l.trim().split_once("=>")?;
        matches!(state.trim(), "disabled" | "true").then(|| label.trim().trim_matches('"').to_string())
    }).collect()
}
pub fn disabled(domain: &str) -> Vec<String> { parse_disabled(&crate::scan::run_cmd("/bin/launchctl", &["print-disabled", domain]).unwrap_or_default()) }
pub fn mine() -> String { format!("gui/{}", paths::uid()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_services() {
        let s = "\tdisabled services = {\n\t\t\"com.example.a\" => disabled\n\t\t\"com.example.b\" => enabled\n\t\t\"com.example.c\" => true\n\t}\n\tlogin item associations = {\n\t}\n";
        assert_eq!(parse_disabled(s), ["com.example.a", "com.example.c"]);
    }
    #[test]
    fn labels() { assert!(valid("com.example.helper") && !valid("-w") && !valid("a/b") && !valid("")); }
}
