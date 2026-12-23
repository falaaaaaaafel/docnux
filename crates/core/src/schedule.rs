//! Scheduled scans through a systemd *user* timer (no root, no daemon of our own).
use std::path::Path;
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Freq { Off, Daily, Weekly }

fn unit_dir() -> std::path::PathBuf { crate::paths::config().join("systemd/user") }

pub fn current() -> Freq {
    let t = std::fs::read_to_string(unit_dir().join("docnux.timer")).unwrap_or_default();
    let enabled = Command::new("systemctl").args(["--user", "is-enabled", "docnux.timer"]).output().map(|o| o.status.success()).unwrap_or(false);
    if !enabled { Freq::Off } else if t.contains("OnCalendar=weekly") { Freq::Weekly } else if t.contains("OnCalendar=daily") { Freq::Daily } else { Freq::Off }
}

pub fn apply(f: Freq, exe: &Path) -> Result<(), String> {
    let sc = |args: &[&str]| Command::new("systemctl").arg("--user").args(args).output().map_err(|e| e.to_string());
    if f == Freq::Off {
        let _ = sc(&["disable", "--now", "docnux.timer"]);
        return Ok(());
    }
    let d = unit_dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let exe = exe.display().to_string().replace('"', "");
    std::fs::write(d.join("docnux.service"), format!(
        "[Unit]\nDescription=Docnux scheduled scan\n\n[Service]\nType=oneshot\nNice=19\nIOSchedulingClass=idle\nExecStart=\"{exe}\" --scheduled\n")).map_err(|e| e.to_string())?;
    std::fs::write(d.join("docnux.timer"), format!(
        "[Unit]\nDescription=Docnux schedule\n\n[Timer]\nOnCalendar={}\nRandomizedDelaySec=30min\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
        if f == Freq::Daily { "daily" } else { "weekly" })).map_err(|e| e.to_string())?;
    sc(&["daemon-reload"])?;
    let o = sc(&["enable", "--now", "docnux.timer"])?;
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("systemctl failed").to_string()) }
}

/// Replace a timer installed under the app's former name, keeping its frequency.
pub fn migrate_legacy(exe: &Path) {
    let d = unit_dir();
    let old = d.join("cleanmylinux.timer");
    let Ok(t) = std::fs::read_to_string(&old) else { return };
    let on = Command::new("systemctl").args(["--user", "is-enabled", "cleanmylinux.timer"]).output().map(|o| o.status.success()).unwrap_or(false);
    let _ = Command::new("systemctl").args(["--user", "disable", "--now", "cleanmylinux.timer"]).output();
    let _ = std::fs::remove_file(&old);
    let _ = std::fs::remove_file(d.join("cleanmylinux.service"));
    if on { let _ = apply(if t.contains("OnCalendar=weekly") { Freq::Weekly } else { Freq::Daily }, exe); }
}

pub fn notify(title: &str, body: &str) {
    if let Some(n) = crate::distro::which("notify-send") {
        let _ = Command::new(n).args(["-a", "Docnux", "-i", "docnux", title, body]).status();
    }
}
