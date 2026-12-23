use crate::catalog::{Cat, Filter, Rule, Scope, Source};
use crate::distro::{Distro, Pkg};
use crate::guard::ARTIFACT_NAMES;
use crate::paths;
use crate::risk::{self, Features};
use crate::walk;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Target { Path(PathBuf), Pkg(String), Journal, Docker, FlatpakUnused, SnapOld }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub target: Target,
    pub name: String,
    pub bytes: u64,
    pub files: u64,
    pub age_days: f32,
    pub risk: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardMode { Child, Under, Artifact, None }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub cat: Cat,
    pub scope: Scope,
    pub regen: f32,
    pub sens: f32,
    pub roots: Vec<PathBuf>,
    pub guard: GuardMode,
    pub items: Vec<Item>,
    pub bytes: u64,
    pub files: u64,
    pub risk: f32,
    pub in_use: bool,
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

#[derive(Clone, Debug)]
pub struct ScanOpts { pub artifact_days: f32 }

pub fn run_cmd(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).env("LC_ALL", "C").stderr(std::process::Stdio::null()).output().ok()?;
    if !out.status.success() { return None; }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn running_procs() -> HashSet<String> {
    let mut s = HashSet::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let n = e.file_name();
            if n.to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(c) = std::fs::read_to_string(e.path().join("comm")) { s.insert(c.trim().to_string()); }
            }
        }
    }
    s
}

fn parse_size(tok: &str) -> u64 {
    let t = tok.trim();
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
    let n: f64 = t[..split].parse().unwrap_or(0.0);
    let u = t[split..].trim().to_ascii_lowercase();
    let m: f64 = match u.chars().next() {
        Some('k') => 1024.0, Some('m') => 1024.0 * 1024.0, Some('g') => 1024f64.powi(3), Some('t') => 1024f64.powi(4), _ => 1.0,
    };
    (n * m) as u64
}

fn skip_special(name: &str) -> bool {
    matches!(name, ".X11-unix" | ".ICE-unix" | ".XIM-unix" | ".font-unix" | ".Test-unix" | "lost+found")
        || name.starts_with("systemd-private-") || name.starts_with("snap-private-tmp")
        || name.starts_with("tmux-") || name.starts_with("ssh-") || name.starts_with("runtime-")
}

fn collect(dir: &Path, depth: u8, filter: &Filter, own: bool, exclude: &[PathBuf], out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if exclude.iter().any(|x| p.starts_with(x) || x.starts_with(&p)) { continue; }
        let Ok(md) = e.metadata() else { continue };
        if md.file_type().is_socket() || md.file_type().is_fifo() || md.file_type().is_block_device() || md.file_type().is_char_device() { continue; }
        if skip_special(&name) { continue; }
        if own && md.uid() != paths::uid() { continue; }
        if depth > 1 {
            if md.is_dir() { if name != "journal" { collect(&p, depth - 1, filter, own, exclude, out); } }
            else if filter.matches(&name) { out.push(p); }
        } else if filter.matches(&name) { out.push(p); }
    }
}

fn mk_item(p: PathBuf, rule: &Rule, in_use: bool, now: i64) -> Option<Item> {
    let u = walk::usage(&p);
    let age = u.age_days(now);
    if age < rule.min_age_days { return None; }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let r = risk::risk(&Features { regen: rule.regen, sens: rule.sens, in_use, age_days: age, bytes: u.bytes });
    Some(Item { target: Target::Path(p), name, bytes: u.bytes, files: u.files, age_days: age, risk: r })
}

fn find_artifacts(dir: &Path, depth: u32, out: &Mutex<Vec<PathBuf>>) {
    if depth > 6 { return; }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let ents: Vec<_> = rd.flatten().collect();
    ents.par_iter().for_each(|e| {
        let Ok(ft) = e.file_type() else { return };
        if !ft.is_dir() { return; }
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if ARTIFACT_NAMES.contains(&name.as_str()) {
            let has = |f: &str| dir.join(f).exists();
            let ok = match name.as_str() {
                "node_modules" => has("package.json"),
                "target" => has("Cargo.toml") || has("pom.xml"),
                ".venv" | "venv" => p.join("pyvenv.cfg").exists(),
                ".gradle" => has("build.gradle") || has("build.gradle.kts") || has("settings.gradle") || has("settings.gradle.kts"),
                ".tox" => has("tox.ini"),
                _ => true,
            };
            if ok { out.lock().unwrap().push(p); }
            return;
        }
        if name.starts_with('.') || matches!(name.as_str(), "snap" | "go" | "Trash") { return; }
        find_artifacts(&p, depth + 1, out);
    });
}

fn project_age(art: &Path, now: i64) -> f32 {
    let Some(parent) = art.parent() else { return 0.0 };
    let mut newest = 0i64;
    for f in ["package.json", "Cargo.toml", "pom.xml", "build.gradle", "build.gradle.kts", "pyproject.toml", "requirements.txt", "tox.ini", ".git/index", ".git/HEAD"] {
        if let Ok(m) = std::fs::metadata(parent.join(f)) { newest = newest.max(m.mtime()); }
    }
    if newest == 0 { if let Ok(m) = std::fs::metadata(parent) { newest = m.mtime(); } }
    ((now - newest).max(0) as f32) / 86400.0
}

fn artifact_regen(name: &str) -> f32 {
    match name { "__pycache__" | ".pytest_cache" | ".mypy_cache" => 1.0, "target" => 0.8, "node_modules" => 0.75, ".venv" | "venv" => 0.6, _ => 0.85 }
}

fn pkg_items(names: Vec<String>, sizes: HashMap<String, u64>, rule: &Rule) -> Vec<Item> {
    names.into_iter().map(|n| {
        let b = sizes.get(&n).copied().unwrap_or(0);
        Item { risk: risk::risk(&Features { regen: rule.regen, sens: 0.05, in_use: false, age_days: 60.0, bytes: b }),
               target: Target::Pkg(n.clone()), name: n, bytes: b, files: 1, age_days: 60.0 }
    }).collect()
}

fn special_items(rule: &Rule, d: &Distro, o: &ScanOpts, now: i64) -> Vec<Item> {
    let single = |t: Target, name: &str, bytes: u64| {
        if bytes < 1_048_576 { return vec![]; }
        vec![Item { target: t, name: name.into(), bytes, files: 1, age_days: 30.0,
            risk: risk::risk(&Features { regen: rule.regen, sens: rule.sens, in_use: false, age_days: 30.0, bytes }) }]
    };
    match &rule.src {
        Source::Journal => {
            let Some(o) = run_cmd("journalctl", &["--disk-usage"]) else { return vec![] };
            let tok = o.split("take up").nth(1).and_then(|s| s.split_whitespace().next()).unwrap_or("0");
            let total = parse_size(tok);
            single(Target::Journal, "systemd journal", total.saturating_sub(200 * 1024 * 1024))
        }
        Source::Docker => {
            let Some(o) = run_cmd("docker", &["system", "df", "--format", "{{.Reclaimable}}"]) else { return vec![] };
            let tot: u64 = o.lines().filter_map(|l| l.split_whitespace().next()).map(|t| {
                let t = t.to_ascii_lowercase();
                let sp = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
                let n: f64 = t[..sp].parse().unwrap_or(0.0);
                let m = match &t[sp..] { "kb" => 1e3, "mb" => 1e6, "gb" => 1e9, "tb" => 1e12, _ => 1.0 };
                (n * m) as u64
            }).sum();
            single(Target::Docker, "Unused Docker resources", tot)
        }
        Source::FlatpakUnused => {
            let Some(o) = run_cmd("flatpak", &["uninstall", "--unused", "--assumeno"]) else { return vec![] };
            let mut tot = 0u64;
            for l in o.lines() {
                let t: Vec<&str> = l.split_whitespace().collect();
                if t.len() >= 2 && t[0].trim_end_matches('.').parse::<u32>().is_ok() {
                    let n = t.len();
                    if n >= 2 && matches!(t[n - 1], "kB" | "MB" | "GB" | "KB" | "bytes") { tot += parse_size(&format!("{}{}", t[n - 2], t[n - 1])); }
                }
            }
            single(Target::FlatpakUnused, "Unused Flatpak runtimes", tot)
        }
        Source::SnapOld => {
            let Some(o) = run_cmd("snap", &["list", "--all"]) else { return vec![] };
            let mut tot = 0u64;
            for l in o.lines().skip(1) {
                let t: Vec<&str> = l.split_whitespace().collect();
                if t.len() >= 4 && l.contains("disabled") {
                    tot += std::fs::metadata(format!("/var/lib/snapd/snaps/{}_{}.snap", t[0], t[2])).map(|m| m.len()).unwrap_or(0);
                }
            }
            single(Target::SnapOld, "Old snap revisions", tot)
        }
        Source::Orphans => match d.pkg {
            Pkg::Pacman => {
                let Some(o) = run_cmd("pacman", &["-Qdtq"]) else { return vec![] };
                let names: Vec<String> = o.lines().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                if names.is_empty() { return vec![]; }
                let mut args = vec!["-Qi"]; args.extend(names.iter().map(|s| s.as_str()));
                let mut sizes = HashMap::new();
                if let Some(o) = run_cmd("pacman", &args) {
                    let mut cur = String::new();
                    for l in o.lines() {
                        if let Some((k, v)) = l.split_once(':') {
                            match k.trim() {
                                "Name" => cur = v.trim().to_string(),
                                "Installed Size" => { let v = v.trim().replace("iB", ""); sizes.insert(cur.clone(), parse_size(&v.replace(' ', ""))); }
                                _ => {}
                            }
                        }
                    }
                }
                pkg_items(names, sizes, rule)
            }
            Pkg::Apt => {
                let Some(o) = run_cmd("apt-get", &["-s", "autoremove"]) else { return vec![] };
                let names: Vec<String> = o.lines().filter_map(|l| l.strip_prefix("Remv ")).filter_map(|l| l.split_whitespace().next()).map(String::from).collect();
                if names.is_empty() { return vec![]; }
                let mut args = vec!["-W", "-f=${Package}\t${Installed-Size}\n"]; args.extend(names.iter().map(|s| s.as_str()));
                let mut sizes = HashMap::new();
                if let Some(o) = run_cmd("dpkg-query", &args) {
                    for l in o.lines() { if let Some((n, s)) = l.split_once('\t') { sizes.insert(n.to_string(), s.trim().parse::<u64>().unwrap_or(0) * 1024); } }
                }
                pkg_items(names, sizes, rule)
            }
            _ => vec![],
        },
        Source::OldKernels => {
            if d.pkg != Pkg::Apt { return vec![]; }
            let cur = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().to_string();
            let Some(o) = run_cmd("dpkg-query", &["-W", "-f=${Status}\t${Package}\t${Installed-Size}\n", "linux-image-[0-9]*"]) else { return vec![] };
            let mut names = vec![]; let mut sizes = HashMap::new();
            for l in o.lines() {
                let t: Vec<&str> = l.split('\t').collect();
                if t.len() == 3 && t[0].ends_with("installed") && !t[0].contains("not-installed") && !cur.is_empty() && !t[1].contains(&cur) {
                    names.push(t[1].to_string()); sizes.insert(t[1].to_string(), t[2].trim().parse::<u64>().unwrap_or(0) * 1024);
                }
            }
            pkg_items(names, sizes, rule)
        }
        Source::BuildArtifacts => {
            let home = paths::home();
            let found = Mutex::new(vec![]);
            find_artifacts(&home, 0, &found);
            let found = found.into_inner().unwrap();
            found.into_par_iter().filter_map(|p| {
                let u = walk::usage(&p);
                let name = p.file_name()?.to_string_lossy().into_owned();
                let age = u.age_days(now).min(project_age(&p, now));
                if age < o.artifact_days { return None; }
                let rel = p.strip_prefix(&home).unwrap_or(&p).display().to_string();
                let r = risk::risk(&Features { regen: artifact_regen(&name), sens: 0.0, in_use: false, age_days: age, bytes: u.bytes });
                Some(Item { target: Target::Path(p), name: rel, bytes: u.bytes, files: u.files, age_days: age, risk: r })
            }).collect()
        }
        _ => vec![],
    }
}

fn scan_rule(rule: &Rule, d: &Distro, o: &ScanOpts, running: &HashSet<String>, now: i64) -> Option<Finding> {
    let in_use = rule.procs.iter().any(|p| running.contains(*p));
    let (mut items, roots, guard) = match &rule.src {
        Source::Children { roots, filter, own_only, depth, exclude } => {
            let mut cands = vec![];
            for r in roots { collect(r, *depth, filter, *own_only, exclude, &mut cands); }
            let items: Vec<Item> = cands.into_par_iter().filter_map(|p| mk_item(p, rule, in_use, now)).collect();
            (items, roots.clone(), if *depth > 1 { GuardMode::Under } else { GuardMode::Child })
        }
        Source::BuildArtifacts => (special_items(rule, d, o, now), vec![paths::home()], GuardMode::Artifact),
        _ => (special_items(rule, d, o, now), vec![], GuardMode::None),
    };
    if items.is_empty() { return None; }
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    let bytes: u64 = items.iter().map(|i| i.bytes).sum();
    let files: u64 = items.iter().map(|i| i.files).sum();
    let rk = if bytes == 0 { items.iter().map(|i| i.risk).sum::<f32>() / items.len() as f32 }
             else { items.iter().map(|i| i.risk * i.bytes as f32).sum::<f32>() / bytes as f32 };
    Some(Finding { id: rule.id.clone(), name: rule.name.clone(), desc: rule.desc.clone(), cat: rule.cat, scope: rule.scope,
        regen: rule.regen, sens: rule.sens, roots, guard, items, bytes, files, risk: rk, in_use })
}

pub fn scan(rules: &[Rule], d: &Distro, o: &ScanOpts, pr: &Progress) -> Vec<Finding> {
    pr.total.store(rules.len(), Ordering::Relaxed);
    pr.done.store(0, Ordering::Relaxed);
    pr.bytes.store(0, Ordering::Relaxed);
    let running = running_procs();
    let now = crate::fmt::now();
    let mut v: Vec<Finding> = rules.par_iter().filter_map(|r| {
        if pr.cancel.load(Ordering::Relaxed) { return None; }
        let f = scan_rule(r, d, o, &running, now);
        pr.done.fetch_add(1, Ordering::Relaxed);
        if let Some(f) = &f { pr.bytes.fetch_add(f.bytes, Ordering::Relaxed); }
        f
    }).collect();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    v
}
