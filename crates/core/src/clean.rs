use crate::catalog::Scope;
use crate::config::Config;
use crate::distro::{Distro, Pkg};
use crate::guard;
use crate::proto::{self, Request};
use crate::quarantine;
use crate::risk::{tier, Tier};
use crate::scan::{Finding, GuardMode, Hold, Target};
use rayon::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Default, Debug, Clone)]
pub struct Report { pub freed: u64, pub removed: usize, pub quarantined: u64, pub errors: Vec<String>, pub dry_run: bool }

fn validate(f: &Finding, p: &std::path::Path) -> Result<(), String> {
    match f.guard {
        GuardMode::Child => guard::validate_child(p, &f.roots),
        GuardMode::Under => guard::validate_under(p, &f.roots),
        GuardMode::Artifact => guard::validate_artifact(p, &f.roots[0]),
        GuardMode::None => Err("no guard mode".into()),
    }
}

pub fn clean(findings: &[&Finding], cfg: &Config, d: &Distro, label: &str, progress: &(dyn Fn(u64) + Sync)) -> Report {
    let mut rep = Report { dry_run: cfg.dry_run, ..Default::default() };
    let freed = AtomicU64::new(0);
    let quarantined = AtomicU64::new(0);
    let errors = Mutex::new(Vec::<String>::new());
    let batch = Mutex::new(quarantine::new_batch(label));
    let removed = std::sync::atomic::AtomicUsize::new(0);
    let mut sys_paths: Vec<String> = vec![];
    let mut sys_bytes = 0u64;
    let mut pkgs: Vec<String> = vec![];
    let mut pkg_bytes = 0u64;
    let mut specials: Vec<(Request, u64)> = vec![];

    // user-scope work, in parallel
    let mut user_jobs: Vec<(&Finding, &crate::scan::Item, PathBuf)> = vec![];
    for f in findings.iter().filter(|f| f.hold == Hold::None) {
        for it in &f.items {
            match &it.target {
                Target::Path(p) => {
                    if f.scope == Scope::System { sys_paths.push(p.to_string_lossy().into_owned()); sys_bytes += it.bytes; }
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
    user_jobs.par_iter().for_each(|(f, it, p)| {
        let ok = validate(f, p);
        #[cfg(target_os = "macos")]
        let ok = ok.and_then(|_| gate.rule(f, p));
        if let Err(e) = ok { errors.lock().unwrap().push(format!("{}: {}", p.display(), e)); return; }
        if cfg.dry_run { freed.fetch_add(it.bytes, Ordering::Relaxed); removed.fetch_add(1, Ordering::Relaxed); return; }
        let permanent = (f.direct && tier(it.risk) == Tier::Safe) || (cfg.quarantine_days == 0 && cfg!(not(target_os = "macos")));
        let res = if permanent { guard::remove(p).map_err(|e| e.to_string()) }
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
    });
    {
        let b = batch.lock().unwrap();
        if !cfg.dry_run { quarantine::commit(&b); }
    }
    rep.freed = freed.load(Ordering::Relaxed);
    rep.removed = removed.load(Ordering::Relaxed);
    rep.quarantined = quarantined.load(Ordering::Relaxed);
    rep.errors = errors.into_inner().unwrap();

    // privileged work: one polkit prompt per kind of request
    let mut sys_reqs: Vec<(Request, u64, usize)> = vec![];
    if !sys_paths.is_empty() { let n = sys_paths.len(); sys_reqs.push((Request::Delete { paths: sys_paths }, sys_bytes, n)); }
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
                rep.errors.extend(r.errors);
                if !r.ok && !r.message.is_empty() { rep.errors.push(r.message); }
            }
            Err(e) => rep.errors.push(e),
        }
        progress(rep.freed);
    }
    rep
}

/// Move what was picked in Space Lens, which can be whole folders. Those always stop in Quarantine first.
pub fn trash_picked(nodes: &[crate::lens::Node], seen: i64, cfg: &Config, label: &str) -> Report {
    let (mut go, mut no) = (vec![], vec![]);
    for n in nodes {
        let ok = crate::lens::may_move(n);
        #[cfg(not(target_os = "macos"))]
        let ok = ok.and_then(|_| if n.path.is_dir() { crate::lens::idle(&n.path) } else { Ok(()) });
        match ok { Ok(()) => go.push((n.path.clone(), n.bytes)), Err(e) => no.push(format!("{}: {e}", n.path.display())) }
    }
    let keep = Config { quarantine_days: cfg.quarantine_days.max(1), ..cfg.clone() };
    let mut rep = trash_seen(&go, seen, if nodes.iter().any(|n| n.is_dir) { &keep } else { cfg }, label);
    rep.errors.extend(no);
    rep
}

/// Move arbitrary user files (duplicates, large files) to quarantine.
pub fn trash_files(paths: &[(PathBuf, u64)], cfg: &Config, label: &str) -> Report { trash_seen(paths, i64::MAX, cfg, label) }

/// Did the file change after `seen`, when the list was made? Docnux goes by the size alone.
pub fn changed(_p: &std::path::Path, _seen: i64) -> bool {
    #[cfg(target_os = "macos")]
    return std::fs::symlink_metadata(_p).map_or(true, |m| crate::mac::vet::written(&m) > _seen);
    #[cfg(not(target_os = "macos"))]
    false
}

/// `trash_files`, for a list that was made at `_seen`. DocMac leaves a file that changed since.
pub fn trash_seen(paths: &[(PathBuf, u64)], _seen: i64, cfg: &Config, label: &str) -> Report {
    let mut rep = Report { dry_run: cfg.dry_run, ..Default::default() };
    let mut b = quarantine::new_batch(label);
    #[cfg(target_os = "macos")]
    let gate = crate::mac::Gate::new();
    for (p, bytes) in paths {
        let ok = guard::validate_under(p, &[crate::paths::home()]);
        #[cfg(target_os = "macos")]
        let ok = ok.and_then(|_| gate.own_file(p, _seen));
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
