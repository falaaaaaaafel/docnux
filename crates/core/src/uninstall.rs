//! What an app leaves behind, and what became of the apps the user asked to remove. How it is found and removed differs
//! per system, see `apps`.
use crate::apps::App;
use std::path::PathBuf;

/// Why a file is thought to belong to an app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// It carries the name or identifier that only this app has.
    Id = 0,
    /// It is called like the app, which can be a coincidence. Never ticked for the user.
    Name = 1,
    /// The installer (.pkg) wrote down that it put it there.
    Installer = 2,
    /// Something the app starts in the background.
    Service = 3,
    /// Another app that is still here uses it too. Never ticked for the user.
    Shared = 4,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub path: PathBuf,
    pub bytes: u64,
    pub by: By,
    /// Outside the home folder, so only an administrator can move it.
    pub admin: bool,
    /// Goes along with the app.
    pub on: bool,
}
impl Part {
    /// Settings, sign-ins, caches: what a reset clears. Not the pieces that the app needs to run.
    pub fn data(&self) -> bool { !matches!(self.by, By::Installer | By::Service) }
}

/// One app to remove, with the leftovers that go along.
#[derive(Clone, Debug)]
pub struct Job {
    pub app: App,
    pub parts: Vec<Part>,
    /// Only the parts go; the app stays.
    pub reset: bool,
}
impl Job {
    pub fn bytes(&self) -> u64 { (if self.reset { 0 } else { self.app.bytes }) + self.parts.iter().map(|p| p.bytes).sum::<u64>() }
}

/// What became of a job.
#[derive(Clone, Debug, Default)]
pub struct Done { pub name: String, pub ok: bool, pub note: String, pub freed: u64, pub quarantined: u64 }
impl Done {
    pub fn no(job: &Job, why: impl Into<String>) -> Done { Done { name: job.app.name.clone(), note: why.into(), ..Default::default() } }
}
