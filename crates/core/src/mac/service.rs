//! Background programs that launchd starts: the agents in your own Library, and the agents and services of the whole Mac.
use super::plist;
use crate::paths::{self, home};
use std::collections::HashMap;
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
    /// Everything it says about what to run, in lower case.
    runs: Vec<String>,
    /// Identifiers of the apps that it says it belongs to.
    pub of: Vec<String>,
    /// Switched off inside its own file.
    pub off: bool,
}

pub fn read(file: &Path) -> Option<Service> {
    let d = plist(file)?;
    let label = d.get("Label")?.as_string()?.to_string();
    let args: Vec<&str> = d.get("ProgramArguments").and_then(|a| a.as_array()).into_iter().flatten().filter_map(|a| a.as_string()).collect();
    let program = d.get("Program").and_then(|x| x.as_string());
    let env = d.get("EnvironmentVariables").and_then(|x| x.as_dictionary()).into_iter().flat_map(|e| e.values()).filter_map(|x| x.as_string());
    let runs = program.into_iter().chain(args.iter().copied()).chain(env).map(str::to_lowercase).collect();
    let program = program.or(args.first().copied()).map(PathBuf::from);
    let of = match d.get("AssociatedBundleIdentifiers") {
        Some(plist::Value::String(s)) => vec![s.clone()],
        Some(plist::Value::Array(a)) => a.iter().filter_map(|x| x.as_string().map(String::from)).collect(),
        _ => vec![],
    };
    Some(Service { file: file.into(), label, program, runs, of, off: d.get("Disabled").and_then(|x| x.as_boolean()) == Some(true) })
}

impl Service {
    /// Does it run `p` or something in it, also as `sh -c "…"`? The disk takes upper and lower case for the same.
    pub fn uses(&self, p: &Path) -> bool {
        let p = p.to_string_lossy().trim_end_matches('/').to_lowercase();
        !p.is_empty() && self.runs.iter().any(|r| r.match_indices(&p).any(|(i, _)| !r[i + p.len()..].starts_with(|c: char| c.is_alphanumeric() || "._-".contains(c))))
    }
}

/// Everything in `dir`.
pub fn every(dir: &Path) -> Vec<Service> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "plist")).filter_map(|p| read(&p)).collect()
}
/// Everything in `dir` that is not Apple's.
pub fn list(dir: &Path) -> Vec<Service> { every(dir).into_iter().filter(|s| !s.label.starts_with("com.apple.")).collect() }

/// A name that launchd takes, and that cannot be mistaken for a path or an option.
pub fn valid(label: &str) -> bool { !label.is_empty() && label.len() < 250 && !label.starts_with(['-', '.']) && !label.contains(['/', '\n', '\0']) }

/// Where launchd keeps it: with the system, or with a user who is logged in.
pub fn domain(file: &Path, uid: u32) -> String { if file.starts_with(DAEMONS) { "system".into() } else { format!("gui/{uid}") } }

pub fn launchctl(args: &[&str]) -> Result<(), String> {
    let o = Command::new("/bin/launchctl").args(args).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("launchctl failed").to_string()) }
}

/// Wait until launchd has ended it, which it does after it answered.
pub fn unloaded(domain: &str, label: &str) -> bool {
    for i in 0..20 { if i > 0 { std::thread::sleep(Duration::from_millis(400)); } if !loaded(domain, label) { return true; } }
    false
}
fn loaded(domain: &str, label: &str) -> bool { launchctl(&["print", &format!("{domain}/{label}")]).is_ok() }

/// Load a service that is in its place, unless it is loaded. launchd may still be busy with ending it.
pub fn start(file: &Path, uid: u32) -> bool { read(file).filter(|s| valid(&s.label)).is_some_and(|s| start_in(&domain(file, uid), &s.label, file)) }
pub fn start_in(d: &str, label: &str, file: &Path) -> bool {
    for i in 0..5 {
        if i > 0 { std::thread::sleep(Duration::from_millis(900)); }
        if loaded(d, label) || launchctl(&["bootstrap", d, &file.to_string_lossy()]).is_ok() { return true; }
    }
    false
}

/// What launchd runs in a domain right now, by process. This also has the programs that an app registered from inside
/// itself, which have no file in a Library folder.
pub fn running(domain: &str) -> HashMap<i32, String> { parse_running(&crate::scan::run_cmd("/bin/launchctl", &["print", domain]).unwrap_or_default()) }
/// The block `services = {`, with lines of a process, the last status and a name. 0 is one that does not run.
pub fn parse_running(s: &str) -> HashMap<i32, String> {
    s.lines().skip_while(|l| l.trim() != "services = {").skip(1).take_while(|l| l.trim() != "}").filter_map(|l| {
        let mut f = l.split_whitespace();
        let (pid, _, label) = (f.next()?.parse::<i32>().ok()?, f.next()?, f.next()?);
        (pid > 0 && f.next().is_none()).then(|| (pid, label.to_string()))
    }).collect()
}
/// The file that launchd read a service from, if there is one.
pub fn file_of(domain: &str, label: &str) -> Option<PathBuf> {
    let s = crate::scan::run_cmd("/bin/launchctl", &["print", &format!("{domain}/{label}")])?;
    s.lines().find_map(|l| l.trim().strip_prefix("path = ")).map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file())
}

/// Services that were stopped so that their files can move. Whatever is still in its place at the end starts again.
pub struct Stopped { uid: u32, files: Vec<(String, PathBuf)> }
impl Stopped {
    pub fn new(files: &[PathBuf], uid: u32) -> Stopped {
        let files: Vec<(String, PathBuf)> = files.iter().filter_map(|f| {
            let s = read(f).filter(|s| valid(&s.label) && !s.label.starts_with("com.apple."))?;
            let d = domain(f, uid);
            if !loaded(&d, &s.label) { return None; }
            // launchd can answer that it is still busy, so look at what comes of it and not at the answer
            let _ = launchctl(&["bootout", &format!("{d}/{}", s.label)]);
            unloaded(&d, &s.label);
            Some((s.label, f.clone()))
        }).collect();
        if !files.is_empty() { std::thread::sleep(Duration::from_millis(1200)); }
        Stopped { uid, files }
    }
    /// The names of those that did not start again.
    pub fn restart(&mut self) -> Vec<String> {
        std::mem::take(&mut self.files).into_iter().filter(|(_, f)| f.exists() && !start(f, self.uid)).map(|(l, _)| l).collect()
    }
}
impl Drop for Stopped { fn drop(&mut self) { self.restart(); } }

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
    fn running_services() {
        let s = "gui/501 = {\n\ttype = login\n\tservices = {\n\t\t       0      - \tcom.example.idle\n\t\t     812      0 \torg.example.agent\n\t\t     900     (pe) \tcom.example.b\n\t}\n\tunmanaged processes = {\n\t\t     7      - \tx\n\t}\n}\n";
        assert_eq!(parse_running(s), HashMap::from([(812, "org.example.agent".into()), (900, "com.example.b".into())]));
    }
    #[test]
    fn what_a_service_runs() {
        let s = |runs: &[&str]| Service { file: PathBuf::new(), label: String::new(), program: None, runs: runs.iter().map(|r| r.to_lowercase()).collect(), of: vec![], off: false };
        let app = Path::new("/Applications/Ex.app");
        for r in ["/Applications/Ex.app/Contents/MacOS/d", "/applications/ex.app/x", "exec '/Applications/Ex.app' -d", "PATH=/bin:/Applications/Ex.app", "/System/Volumes/Data/Applications/Ex.app/x"] { assert!(s(&["/bin/sh", r]).uses(app), "{r}"); }
        for r in ["/Applications/Ex.app2/x", "/Applications/Ex.app.old/x", "/Applications/Ex", "/bin/sh"] { assert!(!s(&[r]).uses(app), "{r}"); }
        assert!(!s(&["/x"]).uses(Path::new("/")));
    }
    #[test]
    fn labels() { assert!(valid("com.example.helper") && !valid("-w") && !valid("a/b") && !valid("")); }
}
