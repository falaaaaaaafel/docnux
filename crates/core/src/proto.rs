use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Ping,
    Delete { paths: Vec<String> },
    PkgRemove { manager: String, names: Vec<String> },
    JournalVacuum { max_mb: u64 },
    DockerPrune,
    FlatpakUnused,
    SnapOld,
    DropCaches,
    ResetFailed,
    RestartUnit { name: String },
    RemoveLock { manager: String },
    DpkgRepair,
    NtpSync,
    Fstrim,
    Smart,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Response {
    pub ok: bool,
    pub freed: u64,
    pub errors: Vec<String>,
    pub message: String,
}

/// Roots the privileged helper may delete inside (never the roots themselves).
pub const SYSTEM_ROOTS: &[&str] = &[
    "/var/cache/pacman/pkg", "/var/cache/apt/archives", "/var/cache/dnf", "/var/cache/yum",
    "/var/cache/zypp/packages", "/var/cache/apk", "/var/cache/xbps", "/var/cache/PackageKit",
    "/var/log", "/var/tmp", "/tmp", "/var/lib/systemd/coredump", "/var/crash", "/var/lib/snapd/cache",
];

/// DocMac has no helper: it never asks for an administrator password, and so it cannot touch system folders.
#[cfg(target_os = "macos")]
pub fn helper_path() -> Option<PathBuf> { None }

#[cfg(not(target_os = "macos"))]
pub fn helper_path() -> Option<PathBuf> {
    let mut cands = vec![];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() { cands.push(d.join("docnux-helper")); }
    }
    for d in ["/usr/libexec/docnux", "/usr/lib/docnux", "/usr/local/libexec/docnux"] {
        cands.push(PathBuf::from(d).join("docnux-helper"));
    }
    cands.into_iter().find(|p| p.is_file())
}

/// Send a request to the privileged helper (through pkexec unless already root).
pub fn call(req: &Request) -> Result<Response, String> {
    if cfg!(target_os = "macos") { return Err("DocMac never works as administrator".into()); }
    let helper = helper_path().ok_or("docnux-helper not found")?;
    let mut cmd = if crate::paths::uid() == 0 {
        Command::new(&helper)
    } else {
        let mut c = Command::new("pkexec");
        c.arg(&helper);
        c
    };
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("failed to start helper: {e}"))?;
    let body = serde_json::to_vec(req).map_err(|e| e.to_string())?;
    // when the password prompt is cancelled nobody reads this; the exit code below says why
    let _ = child.stdin.take().ok_or("stdin")?.write_all(&body);
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.stdout.is_empty() {
        return Err(match out.status.code() {
            Some(126) => "authorization was cancelled".into(),
            Some(127) => "authorization failed".into(),
            _ => "helper did not respond".into(),
        });
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("unreadable helper response: {e}"))
}

/// Human-readable title + the exact command(s) a request runs (shown before the user confirms).
pub fn describe(r: &Request) -> (String, String) {
    match r {
        Request::ResetFailed => ("Clear failed unit state".into(), "systemctl reset-failed".into()),
        Request::RestartUnit { name } => (format!("Restart {name}"), format!("systemctl restart {name}")),
        Request::RemoveLock { manager } => match manager.as_str() {
            "pacman" => ("Remove the stale pacman lock".into(), "rm /var/lib/pacman/db.lck   (only if no pacman process is running)".into()),
            _ => ("Fix the stale apt/dpkg lock".into(), "dpkg --configure -a".into()),
        },
        Request::DpkgRepair => ("Finish pending package configuration".into(), "dpkg --configure -a".into()),
        Request::NtpSync => ("Enable automatic time sync".into(), "timedatectl set-ntp true".into()),
        Request::Fstrim => ("TRIM all SSDs".into(), "fstrim -av".into()),
        Request::Smart => ("Check disk health (SMART)".into(), "smartctl -H /dev/<disk>".into()),
        Request::DropCaches => ("Drop the page cache".into(), "sync; echo 3 > /proc/sys/vm/drop_caches".into()),
        _ => ("Operation".into(), String::new()),
    }
}
