//! Maintenance: small repairs that macOS can do itself, but only for an administrator. Each is a fixed command.
use super::admin::{self, Answer, Request};
use crate::{fmt, paths};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Command;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Task {
    /// Forget the addresses of websites.
    Dns,
    /// Make the index for searching anew.
    Spotlight,
    /// Give back the space of local Time Machine snapshots.
    Snapshots,
}
impl Task {
    /// In the order of the page.
    pub const ALL: [Task; 3] = [Task::Dns, Task::Spotlight, Task::Snapshots];
}

fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let o = Command::new(cmd).args(args).env("LC_ALL", "C").output().map_err(|e| e.to_string())?;
    let (out, err) = (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());
    if o.status.success() { Ok(out + &err) } else { Err(err.lines().chain(out.lines()).find(|l| !l.trim().is_empty()).unwrap_or("it did not work").trim().to_string()) }
}

/// The snapshots that Time Machine made on this disk. Those of other programs and of macOS itself have other names.
fn parse_snapshots(s: &str) -> usize { s.lines().filter(|l| l.trim().starts_with("com.apple.TimeMachine.") && l.trim().ends_with(".local")).count() }
/// How many there are. `None` when that cannot be told.
pub fn snapshots() -> Option<usize> { run("/usr/bin/tmutil", &["listlocalsnapshots", "/"]).ok().map(|s| parse_snapshots(&s)) }

fn room() -> u64 {
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c"/System/Volumes/Data".as_ptr(), &mut s) } != 0 { return 0; }
    s.f_bavail * s.f_bsize as u64
}

/// Runs as administrator. What it says when it worked, or why it did not.
pub(super) fn perform(t: Task) -> Result<String, String> {
    match t {
        Task::Dns => {
            run("/usr/bin/dscacheutil", &["-flushcache"])?;
            run("/usr/bin/killall", &["-HUP", "mDNSResponder"])?;
            Ok("The DNS cache is empty".into())
        }
        Task::Spotlight => {
            let s = run("/usr/bin/mdutil", &["-E", "/"])?;
            if s.contains("disabled") { return Err("Spotlight is switched off for this disk".into()); }
            Ok("macOS makes the search index anew. This can take an hour".into())
        }
        Task::Snapshots => {
            let (before, free) = (snapshots().ok_or("the snapshots cannot be listed")?, room());
            if before == 0 { return Ok("There are no local snapshots".into()); }
            // more than any disk holds, at the highest urgency: macOS gives up all that it can
            run("/usr/bin/tmutil", &["thinlocalsnapshots", "/", "9000000000000000", "4"])?;
            let gone = before.saturating_sub(snapshots().ok_or("the snapshots cannot be listed")?);
            if gone == 0 { return Err("macOS kept all snapshots".into()); }
            let won = room().saturating_sub(free);
            Ok(format!("{gone} of {before} snapshots removed{}", if won > 1 << 20 { format!(", {} given back", fmt::bytes(won)) } else { String::new() }))
        }
    }
}

type Done = Vec<(Task, Result<String, String>)>;
/// Do all of `tasks` after one question for the password.
pub fn go(tasks: &[Task]) -> Result<Done, String> { go_with(tasks, &|r, why| admin::call(r, why)) }
pub fn go_with(tasks: &[Task], ask: &dyn Fn(&Request, &str) -> Result<Answer, String>) -> Result<Done, String> {
    let Answer::Care(v) = ask(&Request::Care { tasks: tasks.to_vec() }, "DocMac wants to run the maintenance you picked.")? else { return Err("no answer".into()) };
    let mut last = done();
    for (t, _) in v.iter().filter(|(_, r)| r.is_ok()) { last.insert(*t, fmt::now()); }
    if let Ok(s) = serde_json::to_string(&last) { let _ = paths::write_atomic(&note(), s.as_bytes()); }
    Ok(v)
}

fn note() -> std::path::PathBuf { paths::app_config().join("maintenance.json") }
/// When each was last done.
pub fn done() -> HashMap<Task, i64> { std::fs::read_to_string(note()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_only_time_machine() {
        assert_eq!(parse_snapshots("Snapshots for disk /:\ncom.apple.TimeMachine.2026-12-25-101112.local\ncom.apple.TimeMachine.2026-12-25-111112.local\ncom.apple.os.update-ABC\ncom.bombich.ccc.x\n"), 2);
        assert_eq!(parse_snapshots("Snapshots for disk /:\n"), 0);
    }
    #[test]
    fn names_in_the_request() { assert_eq!(serde_json::to_string(&Request::Care { tasks: Task::ALL.to_vec() }).unwrap(), r#"{"op":"care","tasks":["dns","spotlight","snapshots"]}"#); }
}
