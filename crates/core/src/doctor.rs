//! "Linux Doctor": read-only diagnostics + a fixed list of one-click fixes (each shown before it runs).
use crate::distro::{Distro, Pkg};
use crate::proto::Request;
use crate::scan::run_cmd;
use std::net::ToSocketAddrs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status { Ok = 0, Warn = 1, Bad = 2 }

#[derive(Clone, Debug)]
pub struct Check {
    pub id: &'static str,
    pub title: String,
    pub detail: String,
    pub status: Status,
    /// 0..1 gauge to draw (None = no gauge)
    pub metric: Option<f32>,
    pub fix: Option<(String, Request)>,
}

fn c(id: &'static str, title: &str, detail: String, status: Status) -> Check {
    Check { id, title: title.into(), detail, status, metric: None, fix: None }
}

fn proc_running(names: &[&str]) -> bool {
    std::fs::read_dir("/proc").map(|rd| rd.flatten().any(|e| {
        e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())
            && std::fs::read_to_string(e.path().join("comm")).map(|s| names.contains(&s.trim())).unwrap_or(false)
    })).unwrap_or(false)
}

fn disk_check(id: &'static str, title: &str, path: &str, warn: f32, bad: f32) -> Option<Check> {
    let (t, u) = crate::lens::disk(std::path::Path::new(path));
    if t == 0 { return None; }
    let f = u as f32 / t as f32;
    let st = if f >= bad { Status::Bad } else if f >= warn { Status::Warn } else { Status::Ok };
    let mut ch = c(id, title, format!("{} used of {} ({:.0}%)", crate::fmt::bytes(u), crate::fmt::bytes(t), f * 100.0), st);
    ch.metric = Some(f);
    Some(ch)
}

pub fn run(d: &Distro) -> Vec<Check> {
    let mut v: Vec<Check> = vec![];

    // storage
    if let Some(x) = disk_check("disk", "Disk space (/)", "/", 0.80, 0.92) { v.push(x); }
    if std::path::Path::new("/boot").is_dir() {
        if let Some(mut x) = disk_check("boot", "/boot partition", "/boot", 0.80, 0.93) {
            if x.status != Status::Ok { x.detail += ". Kernel updates may fail when it is full."; }
            v.push(x);
        }
    }
    // inodes
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c"/".as_ptr(), &mut s) == 0 && s.f_files > 0 {
            let f = 1.0 - s.f_ffree as f32 / s.f_files as f32;
            let mut ch = c("inode", "Inode", format!("{:.0}% of inodes used", f * 100.0), if f > 0.92 { Status::Bad } else if f > 0.8 { Status::Warn } else { Status::Ok });
            ch.metric = Some(f); v.push(ch);
        }
    }
    // read-only root
    if let Ok(m) = std::fs::read_to_string("/proc/mounts") {
        let ro = m.lines().any(|l| { let t: Vec<&str> = l.split_whitespace().collect(); t.len() > 3 && t[1] == "/" && t[3].split(',').any(|o| o == "ro") });
        v.push(c("rootro", "Root filesystem", if ro { "Mounted read-only, usually a sign of disk errors. Check dmesg and fsck.".into() } else { "Writable (normal)".into() }, if ro { Status::Bad } else { Status::Ok }));
    }
    // memory & swap
    if let Ok(t) = std::fs::read_to_string("/proc/meminfo") {
        let g = |k: &str| t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0) * 1024;
        let (mt, ma, st, sf) = (g("MemTotal:"), g("MemAvailable:"), g("SwapTotal:"), g("SwapFree:"));
        let f = 1.0 - ma as f32 / mt.max(1) as f32;
        let mut m = c("mem", "Memory", format!("{} used of {}", crate::fmt::bytes(mt - ma), crate::fmt::bytes(mt)), if f > 0.92 { Status::Bad } else if f > 0.8 { Status::Warn } else { Status::Ok });
        m.metric = Some(f); v.push(m);
        if st == 0 { v.push(c("swap", "Swap", "No swap/zram. zram is recommended to avoid freezes when RAM fills up.".into(), if mt < 8 << 30 { Status::Warn } else { Status::Ok })); }
        else { let f = (st - sf) as f32 / st as f32; let mut s = c("swap", "Swap", format!("{} used of {}", crate::fmt::bytes(st - sf), crate::fmt::bytes(st)), if f > 0.8 { Status::Warn } else { Status::Ok }); s.metric = Some(f); v.push(s); }
    }
    // thermal
    let mut tmax = 0f32;
    if let Ok(rd) = std::fs::read_dir("/sys/class/thermal") {
        for e in rd.flatten() { if let Some(t) = std::fs::read_to_string(e.path().join("temp")).ok().and_then(|x| x.trim().parse::<f32>().ok()) { tmax = tmax.max(t / 1000.0); } }
    }
    if tmax > 0.0 { let mut t = c("temp", "Temperature", format!("Peak {:.0} °C", tmax), if tmax > 90.0 { Status::Bad } else if tmax > 80.0 { Status::Warn } else { Status::Ok }); t.metric = Some((tmax / 110.0).min(1.0)); v.push(t); }
    // zombies
    let zombies = std::fs::read_dir("/proc").map(|rd| rd.flatten().filter(|e| std::fs::read_to_string(e.path().join("stat")).map(|s| s.rfind(')').map_or(false, |i| s[i + 1..].trim_start().starts_with('Z'))).unwrap_or(false)).count()).unwrap_or(0);
    v.push(c("zombie", "Zombie processes", if zombies == 0 { "None".into() } else { format!("{zombies} zombie processes (parent has not reaped them)") }, if zombies > 5 { Status::Warn } else { Status::Ok }));

    // systemd
    if d.journald {
        let failed: Vec<String> = run_cmd("systemctl", &["--failed", "--no-legend", "--plain", "--no-pager"]).unwrap_or_default().lines().filter_map(|l| l.split_whitespace().next()).map(String::from).collect();
        let mut ch = c("failed", "systemd services", if failed.is_empty() { "All services healthy".into() } else { format!("{} failed: {}", failed.len(), failed.iter().take(4).cloned().collect::<Vec<_>>().join(", ")) }, if failed.is_empty() { Status::Ok } else { Status::Bad });
        if let Some(first) = failed.first() {
            if first.ends_with(".service") && failed.len() == 1 { ch.fix = Some((format!("Restart {first}"), Request::RestartUnit { name: first.clone() })); }
            else { ch.fix = Some(("Reset failed state".into(), Request::ResetFailed)); }
        }
        v.push(ch);
        if let Some(o) = run_cmd("timedatectl", &["show", "-p", "NTPSynchronized", "--value"]) {
            let ok = o.trim() == "yes";
            let mut ch = c("ntp", "Time sync", if ok { "Clock is synchronized with a time server".into() } else { "Clock is not synchronized. HTTPS certificates and logins may break.".into() }, if ok { Status::Ok } else { Status::Warn });
            if !ok { ch.fix = Some(("Enable NTP".into(), Request::NtpSync)); }
            v.push(ch);
        }
        if let Some(o) = run_cmd("systemd-analyze", &[]) {
            if let Some(line) = o.lines().next() {
                let total = line.rsplit('=').next().unwrap_or("").trim().to_string();
                let secs: f32 = total.split_whitespace().map(|t| if let Some(m) = t.strip_suffix("min") { m.parse::<f32>().unwrap_or(0.0) * 60.0 } else if let Some(s) = t.strip_suffix('s') { s.parse::<f32>().unwrap_or(0.0) } else { 0.0 }).sum();
                let slow: Vec<String> = run_cmd("systemd-analyze", &["blame"]).unwrap_or_default().lines().filter(|l| !l.contains(".device")).take(2).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
                let mut b = c("boot", "Boot time", format!("{}, slowest: {}", if total.is_empty() { "?".into() } else { total }, slow.join("; ")), if secs > 90.0 { Status::Bad } else if secs > 45.0 { Status::Warn } else { Status::Ok });
                b.metric = Some((secs / 120.0).min(1.0)); v.push(b);
            }
        }
    }

    // package manager
    match d.pkg {
        Pkg::Pacman => {
            let lock = std::path::Path::new("/var/lib/pacman/db.lck").exists();
            let running = proc_running(&["pacman", "yay", "paru", "pamac", "octopi"]);
            let mut ch = c("lock", "pacman lock", if lock && !running { "db.lck is left over with no pacman running. Installs will fail.".into() } else if lock { "pacman is busy.".into() } else { "No stale lock".into() }, if lock && !running { Status::Bad } else { Status::Ok });
            if lock && !running { ch.fix = Some(("Remove lock".into(), Request::RemoveLock { manager: "pacman".into() })); }
            v.push(ch);
            if let Some(o) = run_cmd("checkupdates", &[]) { let n = o.lines().count(); v.push(c("updates", "Updates available", if n == 0 { "System is up to date".into() } else { format!("{n} packages can be updated (sudo pacman -Syu)") }, if n > 100 { Status::Warn } else { Status::Ok })); }
        }
        Pkg::Apt => {
            let audit = run_cmd("dpkg", &["--audit"]).unwrap_or_default();
            let broken = !audit.trim().is_empty();
            let mut ch = c("lock", "dpkg status", if broken { "Some packages are half-installed (dpkg --audit).".into() } else { "Package database is healthy".into() }, if broken { Status::Bad } else { Status::Ok });
            if broken { ch.fix = Some(("Finish configuration".into(), Request::DpkgRepair)); }
            v.push(ch);
            let locked = ["/var/lib/dpkg/lock-frontend", "/var/lib/apt/lists/lock"].iter().any(|p| std::path::Path::new(p).exists()) && !proc_running(&["apt", "apt-get", "dpkg", "aptitude", "unattended-upgr"]) && std::path::Path::new("/var/lib/dpkg/lock-frontend").exists() && false;
            let _ = locked;
            if let Some(o) = run_cmd("apt", &["list", "--upgradable"]) { let n = o.lines().filter(|l| l.contains("upgradable")).count(); v.push(c("updates", "Updates available", if n == 0 { "System is up to date".into() } else { format!("{n} packages can be updated") }, if n > 100 { Status::Warn } else { Status::Ok })); }
        }
        _ => {}
    }

    // SSD trim hint + SMART (root-only: offered as fixes, not auto-run)
    if let Some(o) = run_cmd("lsblk", &["-dno", "NAME,ROTA,TYPE"]) {
        let ssd = o.lines().any(|l| { let t: Vec<&str> = l.split_whitespace().collect(); t.len() == 3 && t[1] == "0" && t[2] == "disk" });
        if ssd {
            let mut ch = c("trim", "SSD TRIM", "Run periodically to keep the SSD fast.".into(), Status::Ok);
            ch.fix = Some(("Run TRIM".into(), Request::Fstrim)); v.push(ch);
        }
        if crate::distro::which("smartctl").is_some() {
            let mut ch = c("smart", "Disk health (SMART)", "Check SMART status of all disks (needs admin permission).".into(), Status::Ok);
            ch.fix = Some(("Check SMART".into(), Request::Smart)); v.push(ch);
        } else { v.push(c("smart", "Disk health (SMART)", "smartmontools is not installed. Install it to monitor disk lifespan.".into(), Status::Warn)); }
    }

    // network
    let dns = std::thread::spawn(|| "archlinux.org:443".to_socket_addrs().map(|mut a| a.next().is_some()).unwrap_or(false));
    let ok = dns.join().unwrap_or(false);
    v.push(c("net", "Internet & DNS", if ok { "DNS resolved a domain name".into() } else { "Failed to resolve a domain name. Check cable/Wi-Fi, router, or DNS.".into() }, if ok { Status::Ok } else { Status::Bad }));

    // worst first
    v.sort_by(|a, b| (b.status as u8).cmp(&(a.status as u8)));
    v
}

/// 0..100: exponential penalty so one bad finding hurts more than several small warnings.
pub fn score(v: &[Check]) -> u32 {
    let bad = v.iter().filter(|x| x.status == Status::Bad).count() as f32;
    let warn = v.iter().filter(|x| x.status == Status::Warn).count() as f32;
    (100.0 * (-(0.28 * bad + 0.07 * warn)).exp()).round().clamp(0.0, 100.0) as u32
}
