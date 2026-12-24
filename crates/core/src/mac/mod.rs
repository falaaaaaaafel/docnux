//! What only DocMac needs. The safety rules live here: `cloud` (folders kept somewhere else), `access` (folders
//! macOS keeps locked), `vet` (the last look at a path before it moves or goes) and `rules` (what may be offered).
//!
//! One principle runs through all of it: when DocMac cannot tell, it leaves the file alone.
use crate::catalog::Rule;
use crate::scan::{Finding, GuardMode, Hold};
use std::collections::HashSet;
use std::fs::Metadata;
use std::path::{Path, PathBuf};

pub mod access;
pub mod admin;
pub mod brew;
pub mod cloud;
pub mod family;
pub mod halt;
pub mod live;
pub mod package;
pub mod pkg;
pub mod rules;
pub mod service;
pub mod sys;
pub mod vet;

/// Call once, before anything is read. From here on the process cannot make macOS download a file that is only in
/// the cloud: reading one fails instead.
pub fn init() -> bool { sys::never_download() }

/// How a walk through folders goes on at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step { Into, /// An app or a library: one thing, never taken apart
    Whole, Skip }

pub fn step(p: &Path, md: &Metadata) -> Step {
    if sys::dataless(md) { return Step::Skip; }
    if !md.is_dir() { return if vet::secret_name(p) { Step::Skip } else { Step::Into }; }
    if !access::may_enter(p) || cloud::known().iter().any(|r| r == p) || cloud::marked(p) || cloud::named(p) { return Step::Skip; }
    if package::is(p) { return if vet::protected(p) { Step::Skip } else { Step::Whole }; }
    Step::Into
}

/// Of everything a rule found, keep only what may be offered: not in the cloud, not protected, and, where the rule names
/// no program of its own, not a folder of an app that runs right now.
pub fn keep_offers(v: &mut Vec<PathBuf>, rule: &Rule, running: &Option<HashSet<String>>) {
    if rule.view { return; }
    let clouds = cloud::known();
    v.retain(|p| !vet::protected(p) && !cloud::holds(p, &clouds) && !(rule.procs.is_empty() && live::owner_runs(p, running)));
}

const CHANGED: &str = "changed since the scan, so scan again";

/// Everything a cleanup must pass before a file moves or goes. Made anew for each cleanup.
pub struct Gate { clouds: Vec<PathBuf>, live: live::Live }
impl Gate {
    pub fn new() -> Gate { access::refresh(); Gate { clouds: cloud::roots(), live: live::Live::new() } }

    /// Something a rule found. The app it belongs to must be closed.
    pub fn rule(&self, f: &Finding, p: &Path) -> Result<(), String> {
        if f.hold != Hold::None { return Err("is only shown".into()); }
        let new = vet::vet(p, false, &self.clouds, &self.live)?;
        // the scan judged it by its age. What is on the known list can be made again, however new it is
        if !f.direct && (new.change > f.seen || (f.guard == GuardMode::Artifact && crate::scan::project_time(p) > f.seen)) { return Err(CHANGED.into()); }
        self.closed(f, p)
    }

    /// Something the user picked from their own folders, in a list that was made at `seen`.
    pub fn own_file(&self, p: &Path, seen: i64) -> Result<(), String> {
        let rel = p.strip_prefix(crate::paths::home()).map_err(|_| "outside your home folder")?;
        let top = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
        if top == "library" || top.starts_with('.') { return Err("belongs to your apps".into()); }
        if vet::vet(p, true, &self.clouds, &self.live)?.write > seen { return Err(CHANGED.into()); }
        Ok(())
    }

    /// An app, or something it left behind.
    pub fn app(&self, app: &Path) -> Result<(), String> { self.app_but(app, &|_| false) }
    /// The same, as if the programs that `but` names had ended already.
    pub fn app_but(&self, app: &Path, but: &dyn Fn(&Path) -> bool) -> Result<(), String> { vet::app(app, &std::fs::canonicalize(app).map_err(|e| e.to_string())?, &self.live, but) }
    /// Only whether other programs use the app. An administrator looks at its files.
    pub fn app_users(&self, app: &Path, but: &dyn Fn(&Path) -> bool) -> Result<(), String> { let real = std::fs::canonicalize(app).map_err(|e| e.to_string())?; self.live.with(|now| vet::quiet(&real, now, &|u| vet::reads_only(u) || but(&u.exe))) }
    /// Programs have ended since the last look.
    pub fn again(&self) { self.live.again(); }
    pub fn leftover(&self, p: &Path) -> Result<(), String> { vet::vet(p, false, &self.clouds, &self.live).map(|_| ()) }

    fn closed(&self, f: &Finding, p: &Path) -> Result<(), String> {
        self.live.with(|now| {
            if now.running.is_none() { return Err("cannot tell which apps are open".into()); }
            if live::any(&f.procs, &now.running) || live::owner_runs(p, &now.running) { return Err("its app is open, so close it first".into()); }
            Ok(())
        })
    }
}
impl Default for Gate { fn default() -> Self { Gate::new() } }

/// Read a property list, XML or binary.
pub fn plist(p: &std::path::Path) -> Option<plist::Dictionary> { plist::Value::from_file(p).ok()?.into_dictionary() }

/// The bundle identifier of a bundle (.app, .xpc, .appex).
pub fn bundle_id(bundle: &std::path::Path) -> Option<String> {
    let d = plist(&bundle.join("Contents/Info.plist")).or_else(|| plist(&bundle.join("Info.plist")))?;
    let id = d.get("CFBundleIdentifier")?.as_string()?.trim();
    (!id.is_empty()).then(|| id.to_string())
}
