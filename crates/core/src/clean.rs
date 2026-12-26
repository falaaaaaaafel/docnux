use crate::catalog::Scope;
use crate::config::Config;
use crate::distro::{Distro, Pkg};
use crate::guard;
use crate::proto::{self, Request};
use crate::quarantine;
use crate::risk::{tier, Tier};
use crate::scan::{Finding, GuardMode, Hold, Target};
use crate::sqlite;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Default, Debug, Clone)]
pub struct Report { pub freed: u64, pub removed: usize, pub quarantined: u64, pub errors: Vec<String>, pub dry_run: bool }

fn validate(f: &Finding, p: &Path) -> Result<(), String> {
    match f.guard {
        GuardMode::Child => guard::validate_child(p, &f.roots),
        GuardMode::Under => guard::validate_under(p, &f.roots),
        GuardMode::Artifact => guard::validate_artifact(p, &f.roots[0]),
        GuardMode::None => Err("no guard mode".into()),
        // `Gate::rule` looks at these, or an administrator
        #[cfg(target_os = "macos")]
        GuardMode::Disk => Ok(()),
        #[cfg(target_os = "macos")]
        GuardMode::System => Err("only for an administrator".into()),
    }
}

pub fn clean(findings: &[&Finding], cfg: &Config, d: &Distro, label: &str, progress: &(dyn Fn(u64) + Sync)) -> Report {
    let mut rep = Report { dry_run: cfg.dry_run, ..Default::default() };
    let freed = AtomicU64::new(0);
    let quarantined = AtomicU64::new(0);
    let errors = Mutex::new(Vec::<String>::new());
    let batch = Mutex::new(quarantine::new_batch(label));
    let removed = std::sync::atomic::AtomicUsize::new(0);
    let mut sys_paths: Vec<(PathBuf, u64)> = vec![];
    let mut pkgs: Vec<String> = vec![];
    let mut pkg_bytes = 0u64;
    let mut specials: Vec<(Request, u64)> = vec![];

    // user-scope work, in parallel
    let mut user_jobs: Vec<(&Finding, &crate::scan::Item, PathBuf)> = vec![];
    for f in findings.iter().filter(|f| f.hold == Hold::None) {
        for it in &f.items {
            match &it.target {
                Target::Path(p) => {
                    #[cfg(target_os = "macos")]
                    if f.scope == Scope::System && crate::ignore::now().rule(&f.id) { errors.lock().unwrap().push(format!("{}: is on your ignore list", p.display())); continue; }
                    if f.scope == Scope::System { sys_paths.push((p.clone(), it.bytes)); }
                    else { user_jobs.push((f, it, p.clone())); }
                }
                Target::Pkg(n) => { pkgs.push(n.clone()); pkg_bytes += it.bytes; }
                Target::Journal => specials.push((Request::JournalVacuum { max_mb: 200 }, it.bytes)),
                Target::Docker => specials.push((Request::DockerPrune, it.bytes)),
                Target::FlatpakUnused => specials.push((Request::FlatpakUnused, it.bytes)),
                Target::SnapOld => specials.push((Request::SnapOld, it.bytes)),
            }
        }
    }

    #[cfg(target_os = "macos")]
    let gate = crate::mac::Gate::new();
    let all: HashSet<PathBuf> = user_jobs.iter().map(|j| j.2.clone()).collect();
    // what belongs to a database goes after it, and only when that went
    let (then, first): (Vec<_>, Vec<_>) = user_jobs.into_iter().partition(|j| sqlite::of(&j.2).is_some_and(|db| all.contains(&db)));
    let work = |(f, it, p): &(&Finding, &crate::scan::Item, PathBuf)| {
        let ok = validate(f, p).and_then(|_| match sqlite::of(p) {
            Some(db) if !cfg.dry_run && all.contains(&db) => if sqlite::there(&db) { Err("belongs to a database that stays".into()) } else { Ok(()) },
            _ => if sqlite::whole(p, &all) { Ok(()) } else { Err("belongs to a database, and a part of that stays".into()) },
        });
        #[cfg(target_os = "macos")]
        let ok = ok.and_then(|_| gate.rule(f, p));
        if let Err(e) = ok { errors.lock().unwrap().push(format!("{}: {}", p.display(), e)); return; }
        if cfg.dry_run { freed.fetch_add(it.bytes, Ordering::Relaxed); removed.fetch_add(1, Ordering::Relaxed); return; }
        let permanent = f.elsewhere() || (f.direct && tier(it.risk) == Tier::Safe) || (cfg.quarantine_days == 0 && cfg!(not(target_os = "macos")));
        #[cfg(target_os = "macos")]
        let gone = f.elsewhere().then(|| crate::mac::disks::remove(p));
        #[cfg(not(target_os = "macos"))]
        let gone = None;
        let res = if let Some(r) = gone { r } else if permanent { guard::remove(p).map_err(|e| e.to_string()) }
                  else { let mut b = batch.lock().unwrap(); quarantine::stash(&mut b, p, it.bytes) };
        match res {
            Ok(()) => {
                freed.fetch_add(it.bytes, Ordering::Relaxed);
                if !permanent { quarantined.fetch_add(it.bytes, Ordering::Relaxed); }
                removed.fetch_add(1, Ordering::Relaxed);
                progress(freed.load(Ordering::Relaxed));
            }
            Err(e) => errors.lock().unwrap().push(format!("{}: {}", p.display(), e)),
        }
    };
    first.par_iter().for_each(work);
    then.par_iter().for_each(work);
    {
        let b = batch.lock().unwrap();
        if !cfg.dry_run { quarantine::commit(&b); }
    }
    rep.freed = freed.load(Ordering::Relaxed);
    rep.removed = removed.load(Ordering::Relaxed);
    rep.quarantined = quarantined.load(Ordering::Relaxed);
    rep.errors = errors.into_inner().unwrap();

    #[cfg(target_os = "macos")]
    if !cfg.dry_run && rep.removed > 0 && findings.iter().any(|f| f.id == crate::mac::traces::RECENT) { crate::mac::traces::reread(); }
    #[cfg(target_os = "macos")]
    if !sys_paths.is_empty() { crate::mac::system::clean(std::mem::take(&mut sys_paths), cfg, &mut rep); progress(rep.freed); }

    // privileged work: one polkit prompt per kind of request
    let mut sys_reqs: Vec<(Request, u64, usize)> = vec![];
    if !sys_paths.is_empty() { let (n, b) = (sys_paths.len(), sys_paths.iter().map(|x| x.1).sum()); sys_reqs.push((Request::Delete { paths: sys_paths.iter().map(|x| x.0.to_string_lossy().into_owned()).collect() }, b, n)); }
    if !pkgs.is_empty() && d.pkg != Pkg::None {
        let n = pkgs.len();
        sys_reqs.push((Request::PkgRemove { manager: d.pkg.label().into(), names: pkgs }, pkg_bytes, n));
    }
    for (r, b) in specials { sys_reqs.push((r, b, 1)); }
    for (req, bytes, n) in sys_reqs {
        if cfg.dry_run { rep.freed += bytes; rep.removed += n; continue; }
        match proto::call(&req) {
            Ok(r) => {
                let is_delete = matches!(req, Request::Delete { .. });
                if is_delete { if r.freed > 0 { rep.freed += r.freed; rep.removed += n.saturating_sub(r.errors.len()); } }
                else if r.ok { rep.freed += bytes; rep.removed += n; }
                // some packages went, and each of the others has its own line
                else if matches!(req, Request::PkgRemove { .. }) && r.message.is_empty() { let gone = n.saturating_sub(r.errors.len()); rep.freed += bytes * gone as u64 / n.max(1) as u64; rep.removed += gone; }
                rep.errors.extend(r.errors);
                if !r.ok && !r.message.is_empty() { rep.errors.push(r.message); }
            }
            Err(e) => rep.errors.push(e),
        }
        progress(rep.freed);
    }
    rep
}

/// Move what was picked in Space Lens, which can be whole folders. It always stops in Quarantine first.
pub fn trash_picked(nodes: &[crate::lens::Node], seen: i64, cfg: &Config, label: &str) -> Report {
    let (mut go, mut no) = (vec![], vec![]);
    for n in nodes {
        let ok = crate::lens::may_move(n);
        #[cfg(not(target_os = "macos"))]
        let ok = ok.and_then(|_| if n.path.is_dir() { crate::lens::idle(&n.path) } else { Ok(()) });
        match ok { Ok(()) => go.push((n.path.clone(), n.bytes)), Err(e) => no.push(format!("{}: {e}", n.path.display())) }
    }
    let keep = Config { quarantine_days: cfg.quarantine_days.max(1), ..cfg.clone() };
    let mut rep = trash_seen(&go, seen, &keep, label);
    rep.errors.extend(no);
    rep
}

/// Move arbitrary user files (duplicates, large files) to quarantine.
pub fn trash_files(paths: &[(PathBuf, u64)], cfg: &Config, label: &str) -> Report { trash_seen(paths, i64::MAX, cfg, label) }

/// Did the file change after `seen`, when the list was made?
pub fn changed(p: &Path, seen: i64) -> bool {
    #[cfg(target_os = "macos")]
    let at = crate::mac::vet::written;
    // the second one also moves when another file with an old date takes the place
    #[cfg(not(target_os = "macos"))]
    let at = |m: &std::fs::Metadata| { use std::os::unix::fs::MetadataExt; m.mtime().max(m.ctime()) };
    std::fs::symlink_metadata(p).map_or(true, |m| at(&m) > seen)
}
const CHANGED: &str = "changed since the scan";

/// `trash_files`, for a list that was made at `seen`. A file that changed since then stays.
pub fn trash_seen(paths: &[(PathBuf, u64)], seen: i64, cfg: &Config, label: &str) -> Report { trash_if(paths, seen, cfg, label, &|_| Ok(())) }

/// One of several files that are the same or look the same, and those that are to stay, with their sizes.
#[derive(Clone, Debug)]
pub struct Duplicate { pub path: PathBuf, pub bytes: u64, pub stays: Vec<(PathBuf, u64)> }

/// Move duplicates. Right before each of them goes, one of the others has to be there still, as the scan saw it.
pub fn trash_duplicates(v: &[Duplicate], seen: i64, cfg: &Config, label: &str) -> Report {
    let ok = |p: &Path, bytes: u64| crate::dupes::intact(p, bytes) && !changed(p, seen);
    let list: Vec<(PathBuf, u64)> = v.iter().map(|d| (d.path.clone(), d.bytes)).collect();
    trash_if(&list, seen, cfg, label, &|i| {
        let d = &v[i];
        if !ok(&d.path, d.bytes) { return Err(CHANGED.into()); }
        if !d.stays.iter().any(|(s, n)| *s != d.path && ok(s, *n)) { return Err("the copy that was to stay is gone or changed, so this one stays".into()); }
        Ok(())
    })
}

/// `also` is asked about each place in the list right before it goes.
fn trash_if(paths: &[(PathBuf, u64)], seen: i64, cfg: &Config, label: &str, also: &dyn Fn(usize) -> Result<(), String>) -> Report {
    let mut rep = Report { dry_run: cfg.dry_run, ..Default::default() };
    let mut b = quarantine::new_batch(label);
    let held = quarantine::dir();
    #[cfg(target_os = "macos")]
    let gate = crate::mac::Gate::new();
    for (i, (p, bytes)) in paths.iter().enumerate() {
        let ok = guard::validate_under(p, &[crate::paths::home()]).and_then(|_| if p.starts_with(&held) || held.starts_with(p) { Err("is part of the Quarantine".into()) } else { Ok(()) });
        #[cfg(target_os = "macos")]
        let ok = ok.and_then(|_| gate.own_file(p, seen));
        #[cfg(not(target_os = "macos"))]
        let ok = ok.and_then(|_| if changed(p, seen) { Err(CHANGED.into()) } else { Ok(()) });
        let ok = ok.and_then(|_| also(i));
        if let Err(e) = ok { rep.errors.push(format!("{}: {}", p.display(), e)); continue; }
        if cfg.dry_run { rep.freed += bytes; rep.removed += 1; continue; }
        let keep = cfg.quarantine_days > 0 || cfg!(target_os = "macos");
        let r = if !keep { guard::remove(p).map_err(|e| e.to_string()) } else { quarantine::stash(&mut b, p, *bytes) };
        match r { Ok(()) => { rep.freed += bytes; rep.removed += 1; if keep { rep.quarantined += bytes; } }
                  Err(e) => rep.errors.push(format!("{}: {}", p.display(), e)) }
    }
    if !cfg.dry_run { quarantine::commit(&b); }
    rep
}
