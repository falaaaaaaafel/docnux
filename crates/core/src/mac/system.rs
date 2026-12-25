//! What an administrator may clear away for the whole Mac: old caches, logs and reports, and services that start nothing.
//!
//! `may` decides alone from the path and from what is on the disk. It runs once for the list you see, and once more as
//! administrator, which believes no list. Everything moves to the locked Quarantine.
use super::live::{self, Live, Now};
use super::{admin, broken, service};
use crate::catalog::Filter;
use crate::{clean, config::Config, fmt, ignore, walk};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort { Cache, Log, Report, Rotated, Broken }

const CACHES: &str = "/Library/Caches";
const LOGS: &str = "/Library/Logs";
const REPORTS: &[&str] = &["/Library/Logs/DiagnosticReports", "/Library/Logs/DiagnosticReports/Retired"];
const REPORT_EXT: &[&str] = &["ips", "crash", "diag", "spin", "hang", "panic", "tailspin", "shutdownstall", "synced"];
const OLD_LOGS: &str = "/private/var/log";
pub const DAYS: f32 = 7.0;

impl Sort {
    pub fn dirs(self) -> Vec<PathBuf> {
        let v: &[&str] = match self { Sort::Cache => &[CACHES], Sort::Log => &[LOGS], Sort::Report => REPORTS, Sort::Rotated => &[OLD_LOGS], Sort::Broken => &[service::DAEMONS, service::AGENTS] };
        v.iter().map(PathBuf::from).collect()
    }
}

/// What `p` can be, told by its place alone. Only what lies directly in one of the folders above.
pub fn sort(p: &Path) -> Option<Sort> {
    if !p.is_absolute() || !p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_))) { return None; }
    let (dir, name) = (p.parent()?.to_str()?, p.file_name()?.to_str()?);
    if name.starts_with('.') { return None; }
    let ext = |v: &[&str]| p.extension().and_then(|e| e.to_str()).is_some_and(|e| v.contains(&e));
    let (s, ok) = match dir {
        CACHES => (Sort::Cache, admin::place(p, false)),
        LOGS => (Sort::Log, admin::place(p, false)),
        OLD_LOGS => (Sort::Rotated, Filter::Rotated.matches(name)),
        service::DAEMONS | service::AGENTS => (Sort::Broken, ext(&["plist"]) && admin::place(p, false)),
        d if REPORTS.contains(&d) => (Sort::Report, ext(REPORT_EXT)),
        _ => return None,
    };
    ok.then_some(s)
}

fn today() -> i64 {
    // nobody can make a file look old, so the tests come from the future. The app that people get does not have this
    #[cfg(debug_assertions)]
    if let Some(days) = std::env::var("DOCMAC_LATER").ok().and_then(|d| d.parse::<i64>().ok()) { return fmt::now() + days * 86400; }
    fmt::now()
}

/// May it go? The reason when not.
pub fn may(p: &Path, now: &Now) -> Result<Sort, String> {
    let s = sort(p).ok_or("protected")?;
    let md = std::fs::symlink_metadata(p).map_err(|_| "no longer exists")?;
    if md.is_symlink() { return Err("is a link".into()); }
    if !md.is_file() && !matches!(s, Sort::Cache | Sort::Log) { return Err("is not a file".into()); }
    let age = walk::usage(p).age_days(today());
    match s {
        Sort::Broken => if age < 1.0 || !service::read(p).is_some_and(|s| broken::starts_nothing(&s)) { return Err("starts a program that is there".into()); },
        _ if age < DAYS => return Err("was used in the last days".into()),
        Sort::Cache | Sort::Log => if live::name_runs(&p.file_name().unwrap_or_default().to_string_lossy(), &now.running) { return Err("its app is open, so close it first".into()); },
        _ => {}
    }
    Ok(s)
}

fn list(s: Sort) -> Vec<PathBuf> {
    let now = Now { at: std::time::Instant::now(), running: live::running(), open: None };
    s.dirs().iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path()).filter(|p| may(p, &now) == Ok(s)).collect()
}
pub fn caches() -> Vec<PathBuf> { list(Sort::Cache) }
pub fn logs() -> Vec<PathBuf> { [list(Sort::Log), list(Sort::Rotated)].concat() }
pub fn reports() -> Vec<PathBuf> { list(Sort::Report) }
pub fn services() -> Vec<PathBuf> { list(Sort::Broken) }

type Ask<'a> = &'a dyn Fn(&admin::Request, &str) -> Result<admin::Answer, String>;

/// Move what was picked, with one question for the password.
pub fn clean(paths: Vec<(PathBuf, u64)>, cfg: &Config, rep: &mut clean::Report) { clean_with(paths, cfg, rep, &|r, why| admin::call(r, why)) }
pub fn clean_with(paths: Vec<(PathBuf, u64)>, cfg: &Config, rep: &mut clean::Report, ask: Ask) {
    let (live, left) = (Live::new(), ignore::now());
    let (mut go, mut bytes) = (vec![], 0);
    for (p, n) in paths {
        match super::left_alone(&p, &left).and_then(|_| live.with(|now| may(&p, now))) { Ok(_) => { go.push(p); bytes += n; } Err(e) => rep.errors.push(format!("{}: {e}", p.display())) }
    }
    if go.is_empty() { return; }
    if cfg.dry_run { rep.freed += bytes; rep.removed += go.len(); return; }
    let n = go.len();
    let why = format!("DocMac wants to move {n} old system {} to its locked Quarantine.", if n == 1 { "item" } else { "items" });
    match ask(&admin::Request::Sweep { uid: crate::paths::uid(), paths: go }, &why) {
        Ok(admin::Answer::Moved(v)) if v.len() == 1 => {
            let m = &v[0];
            rep.freed += m.bytes; rep.quarantined += m.bytes; rep.removed += n.saturating_sub(m.stayed.len());
            rep.errors.extend(m.stayed.iter().cloned());
            if !m.ok && m.stayed.is_empty() { rep.errors.push(m.note.clone()); }
        }
        Ok(_) => rep.errors.push("no answer".into()),
        Err(e) => rep.errors.push(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places() {
        let s = |p: &str| sort(Path::new(p));
        for (p, want) in [("/Library/Caches/com.example.app", Sort::Cache), ("/Library/Logs/Example", Sort::Log), ("/Library/Logs/DiagnosticReports/x-2026.ips", Sort::Report),
            ("/Library/Logs/DiagnosticReports/Retired/x.diag", Sort::Report), ("/private/var/log/system.log.3.gz", Sort::Rotated), ("/private/var/log/wifi.log.0.bz2", Sort::Rotated),
            ("/Library/LaunchDaemons/com.example.x.plist", Sort::Broken), ("/Library/LaunchAgents/com.example.x.plist", Sort::Broken)] { assert_eq!(s(p), Some(want), "{p}"); }
        for p in ["/", "/Library/Caches", "/Library/Caches/com.apple.x", "/Library/Caches/a/b", "/Library/Caches/.x", "/library/caches/x", "/Library/Caches/../Keychains/x", "/Library/Logs/DiagnosticReports", "/Library/Logs/com.apple.x",
            "/Library/Logs/DiagnosticReports/readme.txt", "/private/var/log/system.log", "/private/var/log/asl", "/private/var/log/asl/x.gz", "/var/log/x.gz", "/private/var/db/x.gz", "/Library/LaunchDaemons/com.apple.x.plist",
            "/Library/LaunchDaemons/x", "/System/Library/Caches/x", "/Library/Caches/1password", "/Users/me/Library/Caches/x", "Library/Caches/x"] { assert_eq!(s(p), None, "{p}"); }
    }
}
