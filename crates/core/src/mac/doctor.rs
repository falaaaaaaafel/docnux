//! "Mac Doctor": read-only diagnostics. DocMac never works as administrator, so it points at the place in System Settings
//! instead of offering a fix.
use crate::distro::Distro;
use crate::fmt::bytes;
use crate::monitor::{Heat, Sampler};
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

fn c(id: &'static str, title: &str, detail: impl Into<String>, status: Status) -> Check { Check { id, title: title.into(), detail: detail.into(), status, metric: None, fix: None } }

/// The parts of `system_profiler SPPowerDataType -json` that tell how the battery is: cycles, capacity in percent, condition.
pub fn parse_battery(s: &str) -> Option<(u64, Option<f32>, String)> {
    let v: serde_json::Value = serde_json::from_str(s).ok()?;
    let h = v["SPPowerDataType"].as_array()?.iter().find_map(|x| x.get("sppower_battery_health_info"))?;
    let cap = h["sppower_battery_health_maximum_capacity"].as_str().and_then(|x| x.trim_end_matches('%').trim().parse().ok());
    Some((h["sppower_battery_cycle_count"].as_u64().unwrap_or(0), cap, h["sppower_battery_health"].as_str()?.to_string()))
}

/// Unix time from the name of a backup: 2026-12-24-101500(.backup).
pub fn backup_age(path: &str, now: i64) -> Option<f32> {
    let n = path.trim().rsplit('/').next()?.trim_end_matches(".backup").trim_end_matches(".previous");
    let p: Vec<i64> = n.split('-').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [y, m, d, t] = p[..] else { return None };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_isdst) = ((y - 1900) as i32, (m - 1) as i32, d as i32, (t / 10000) as i32, (t / 100 % 100) as i32, (t % 100) as i32, -1);
    let at = unsafe { libc::mktime(&mut tm) };
    (at > 0).then(|| (now - at).max(0) as f32 / 86400.0)
}

/// How many settings `security` knows.
pub const SETTINGS: usize = 4;
/// Is macOS set to protect itself? A setting that cannot be read is left out.
pub fn security() -> Vec<Check> {
    let mut v: Vec<Check> = vec![];
    let on = |cmd: &str, args: &[&str], want: &str| run_cmd(cmd, args).map(|s| s.contains(want));
    if let Some(ok) = on("fdesetup", &["status"], "FileVault is On") {
        v.push(c("filevault", "FileVault", if ok { "Your disk is encrypted" } else { "Your disk is not encrypted. Turn it on in System Settings, Privacy & Security." }, if ok { Status::Ok } else { Status::Warn }));
    }
    if let Some(ok) = on("spctl", &["--status"], "assessments enabled") {
        v.push(c("gatekeeper", "Gatekeeper", if ok { "macOS checks apps before they open for the first time" } else { "macOS does not check new apps. Turn it on in System Settings, Privacy & Security." }, if ok { Status::Ok } else { Status::Bad }));
    }
    if let Some(ok) = on("csrutil", &["status"], "status: enabled") {
        v.push(c("sip", "System Integrity Protection", if ok { "macOS protects its own files" } else { "macOS does not protect its own files" }, if ok { Status::Ok } else { Status::Bad }));
    }
    if let Some(ok) = on("/usr/libexec/ApplicationFirewall/socketfilterfw", &["--getglobalstate"], "enabled") {
        v.push(c("firewall", "Firewall", if ok { "Incoming connections are checked" } else { "Off. That is fine at home; turn it on if you often use public Wi-Fi." }, Status::Ok));
    }
    v
}

pub fn run(_: &Distro) -> Vec<Check> {
    let mut v: Vec<Check> = vec![];

    // storage
    let (t, u) = crate::lens::disk(&crate::paths::home());
    if t > 0 {
        let f = u as f32 / t as f32;
        let mut x = c("disk", "Disk space", format!("{} used of {} ({:.0}%)", bytes(u), bytes(t), f * 100.0), if f >= 0.95 { Status::Bad } else if f >= 0.85 { Status::Warn } else { Status::Ok });
        x.metric = Some(f);
        v.push(x);
    }
    if let Some(d) = run_cmd("diskutil", &["info", "-plist", "/"]).and_then(|s| plist::Value::from_reader(std::io::Cursor::new(s.into_bytes())).ok()).and_then(|p| p.into_dictionary()) {
        match d.get("SMARTStatus").and_then(|x| x.as_string()) {
            Some("Verified") => v.push(c("smart", "Disk health (SMART)", "The disk reports no problems", Status::Ok)),
            Some("Failing") => v.push(c("smart", "Disk health (SMART)", "The disk expects to fail. Back up your files now.", Status::Bad)),
            _ => {}
        }
    }

    // memory and heat
    let s = Sampler::new().sample(false);
    let mut m = c("mem", "Memory", match s.pressure { 4 => "Memory is running out. Close an app you do not need.", 2 => "Memory is getting tight", _ => "There is enough memory" }, match s.pressure { 4 => Status::Bad, 2 => Status::Warn, _ => Status::Ok });
    m.detail = format!("{}. {} used of {}", m.detail.trim_end_matches('.'), bytes(s.mem_used), bytes(s.mem_total));
    m.metric = Some(s.mem_used as f32 / s.mem_total.max(1) as f32);
    v.push(m);
    if s.swap_used > 0 {
        let big = s.swap_used > s.mem_total;
        v.push(c("swap", "Swap", format!("{} of memory is kept on the disk{}", bytes(s.swap_used), if big { ". Restarting your Mac clears it." } else { "" }), if big { Status::Warn } else { Status::Ok }));
    }
    if let Some(h) = s.heat {
        v.push(c("heat", "Heat", match h { Heat::Normal => "Your Mac is cool enough to run at full speed", Heat::Warm => "Your Mac is warm", Heat::Hot => "Your Mac is hot and runs slower to cool down", Heat::Critical => "Your Mac is too hot. Let it rest in a cooler place." },
            match h { Heat::Normal | Heat::Warm => Status::Ok, Heat::Hot => Status::Warn, Heat::Critical => Status::Bad }));
    }
    if let Some((cycles, cap, health)) = run_cmd("system_profiler", &["SPPowerDataType", "-json"]).and_then(|s| parse_battery(&s)) {
        let good = matches!(health.as_str(), "Good" | "Normal");
        let mut b = c("battery", "Battery", format!("{}{cycles} charge cycles", cap.map_or(String::new(), |c| format!("{c:.0}% of its original capacity, "))) + if good { "" } else { ". macOS recommends a service." }, if good { Status::Ok } else { Status::Warn });
        b.metric = cap.map(|c| c / 100.0);
        v.push(b);
    }
    if s.uptime > 30 * 86400 { v.push(c("uptime", "Last restart", format!("{} days ago. Restarting now and then clears memory and temporary files.", s.uptime / 86400), Status::Warn)); }

    // backup
    let has_disk = run_cmd("tmutil", &["destinationinfo"]).is_some_and(|s| s.contains("Name"));
    v.push(if !has_disk { c("backup", "Time Machine", "No backup disk is set up. Add one in System Settings, General, Time Machine.", Status::Warn) }
        else { match run_cmd("tmutil", &["latestbackup"]).and_then(|s| backup_age(&s, crate::fmt::now())) {
            Some(a) if a > 14.0 => c("backup", "Time Machine", format!("The last backup is {a:.0} days old. Connect your backup disk."), Status::Warn),
            Some(a) => c("backup", "Time Machine", format!("Last backup {}", crate::fmt::age(a)), Status::Ok),
            // the date needs Full Disk Access, or the disk is not connected
            None => c("backup", "Time Machine", "A backup disk is set up", Status::Ok),
        } });

    v.extend(security());

    // network
    let ok = std::thread::spawn(|| "apple.com:443".to_socket_addrs().map(|mut a| a.next().is_some()).unwrap_or(false)).join().unwrap_or(false);
    v.push(c("net", "Internet & DNS", if ok { "Names of websites are found" } else { "Names of websites cannot be found. Check your cable or Wi-Fi, your router, or your DNS settings." }, if ok { Status::Ok } else { Status::Bad }));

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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery() {
        let s = r#"{"SPPowerDataType":[{"_name":"spbattery_information","sppower_battery_health_info":{"sppower_battery_cycle_count":212,"sppower_battery_health":"Good","sppower_battery_health_maximum_capacity":"88%"}},{"_name":"sppower_information"}]}"#;
        assert_eq!(parse_battery(s), Some((212, Some(88.0), "Good".into())));
        assert_eq!(parse_battery(r#"{"SPPowerDataType":[{"_name":"sppower_information"}]}"#), None);
    }
    #[test]
    fn backups() {
        let now = crate::fmt::now();
        assert!(backup_age("/Volumes/.timemachine/X/2020-01-02-101500.backup/2020-01-02-101500.backup", now).unwrap() > 2000.0);
        assert!(backup_age("Unable to locate", now).is_none());
    }
}
