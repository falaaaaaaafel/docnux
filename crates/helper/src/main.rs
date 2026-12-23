//! cleanmylinux-helper: tiny privileged executor. Reads ONE JSON request on stdin, writes ONE JSON response.
//! It trusts nothing: every path is validated against a compiled-in allowlist and every
//! command is built from a fixed table with validated arguments (never a shell).
use cleanmylinux_core::{guard, proto::{Request, Response}, walk};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128
        && n.chars().next().map_or(false, |c| c.is_ascii_alphanumeric())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "+_.@:-".contains(c))
}

fn run(bin: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(bin).args(args).env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| format!("{bin}: {e}"))?;
    if out.status.success() { Ok(()) } else {
        let e = String::from_utf8_lossy(&out.stderr);
        Err(format!("{bin} failed: {}", e.lines().last().unwrap_or("")))
    }
}

fn handle(req: Request) -> Response {
    let mut r = Response { ok: true, ..Default::default() };
    match req {
        Request::Ping => r.message = "pong".into(),
        Request::Delete { paths } => {
            let roots = guard::system_roots();
            for p in paths {
                let path = PathBuf::from(&p);
                if path.starts_with("/var/log/journal") { r.errors.push(format!("{p}: dikelola journald")); continue; }
                if let Err(e) = guard::validate_under(&path, &roots) { r.errors.push(format!("{p}: {e}")); continue; }
                let sz = walk::usage(&path).bytes;
                match guard::remove(&path) { Ok(()) => r.freed += sz, Err(e) => r.errors.push(format!("{p}: {e}")) }
            }
        }
        Request::PkgRemove { manager, names } => {
            if names.is_empty() || names.len() > 500 || !names.iter().all(|n| valid_name(n)) { return Response { ok: false, message: "invalid package name".into(), ..Default::default() }; }
            let n: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
            let (bin, mut args): (&str, Vec<&str>) = match manager.as_str() {
                "pacman" => ("pacman", vec!["-Rns", "--noconfirm", "--"]),
                "apt" => ("apt-get", vec!["-y", "purge", "--"]),
                "dnf" => ("dnf", vec!["-y", "remove", "--"]),
                "zypper" => ("zypper", vec!["-n", "rm", "--"]),
                "apk" => ("apk", vec!["del", "--"]),
                "xbps" => ("xbps-remove", vec!["-Ry", "--"]),
                _ => return Response { ok: false, message: "unsupported package manager".into(), ..Default::default() },
            };
            args.extend(n);
            if let Err(e) = run(bin, &args) { r.ok = false; r.message = e; }
        }
        Request::JournalVacuum { max_mb } => {
            let mb = max_mb.clamp(50, 4096);
            if let Err(e) = run("journalctl", &[&format!("--vacuum-size={mb}M")]) { r.ok = false; r.message = e; }
        }
        Request::DockerPrune => { if let Err(e) = run("docker", &["system", "prune", "-f"]) { r.ok = false; r.message = e; } }
        Request::FlatpakUnused => { if let Err(e) = run("flatpak", &["uninstall", "--unused", "-y", "--noninteractive"]) { r.ok = false; r.message = e; } }
        Request::SnapOld => {
            let out = Command::new("snap").args(["list", "--all"]).env("LC_ALL", "C").output();
            if let Ok(o) = out {
                for l in String::from_utf8_lossy(&o.stdout).lines().skip(1) {
                    let t: Vec<&str> = l.split_whitespace().collect();
                    if t.len() >= 4 && l.contains("disabled") && valid_name(t[0]) && t[2].chars().all(|c| c.is_ascii_digit()) {
                        if let Err(e) = run("snap", &["remove", t[0], &format!("--revision={}", t[2])]) { r.errors.push(e); }
                    }
                }
            }
        }
        Request::ResetFailed => { if let Err(e) = run("systemctl", &["reset-failed"]) { r.ok = false; r.message = e; } }
        Request::RestartUnit { name } => {
            let ok_name = valid_name(&name) && name.ends_with(".service");
            if !ok_name { return Response { ok: false, message: "invalid unit name".into(), ..Default::default() }; }
            if let Err(e) = run("systemctl", &["restart", "--", &name]) { r.ok = false; r.message = e; }
        }
        Request::RemoveLock { manager } => {
            let busy = |names: &[&str]| std::fs::read_dir("/proc").map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())
                && std::fs::read_to_string(e.path().join("comm")).map(|c| names.contains(&c.trim())).unwrap_or(false))).unwrap_or(true);
            match manager.as_str() {
                "pacman" => {
                    if busy(&["pacman", "yay", "paru", "pamac", "octopi"]) { return Response { ok: false, message: "pacman is running, lock not removed".into(), ..Default::default() }; }
                    if let Err(e) = std::fs::remove_file("/var/lib/pacman/db.lck") { if e.kind() != std::io::ErrorKind::NotFound { r.ok = false; r.message = e.to_string(); } }
                }
                "apt" => {
                    if busy(&["apt", "apt-get", "dpkg", "aptitude", "unattended-upgr", "packagekitd"]) { return Response { ok: false, message: "apt/dpkg is running, lock not removed".into(), ..Default::default() }; }
                    for f in ["/var/lib/dpkg/lock-frontend", "/var/lib/dpkg/lock", "/var/lib/apt/lists/lock", "/var/cache/apt/archives/lock"] { let _ = std::fs::remove_file(f); }
                    if let Err(e) = run("dpkg", &["--configure", "-a"]) { r.ok = false; r.message = e; }
                }
                _ => return Response { ok: false, message: "unsupported package manager".into(), ..Default::default() },
            }
        }
        Request::DpkgRepair => { if let Err(e) = run("dpkg", &["--configure", "-a"]) { r.ok = false; r.message = e; } }
        Request::NtpSync => { if let Err(e) = run("timedatectl", &["set-ntp", "true"]) { r.ok = false; r.message = e; } }
        Request::Fstrim => {
            let o = Command::new("fstrim").args(["-av"]).env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").output();
            match o { Ok(o) if o.status.success() => r.message = String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).collect::<Vec<_>>().join("; "),
                      Ok(o) => { r.ok = false; r.message = String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("fstrim failed").to_string(); }
                      Err(e) => { r.ok = false; r.message = e.to_string(); } }
        }
        Request::Smart => {
            let list = Command::new("lsblk").args(["-dno", "NAME,TYPE"]).output();
            let mut out = vec![];
            if let Ok(o) = list {
                for l in String::from_utf8_lossy(&o.stdout).lines() {
                    let t: Vec<&str> = l.split_whitespace().collect();
                    if t.len() == 2 && t[1] == "disk" && valid_name(t[0]) {
                        let res = Command::new("smartctl").args(["-H", &format!("/dev/{}", t[0])]).env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").output();
                        let txt = res.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
                        let verdict = if txt.contains("PASSED") || txt.contains("OK") && txt.contains("overall-health") { "PASSED" } else if txt.contains("FAILED") { "FAILED" } else { "unknown" };
                        out.push(format!("{}: {}", t[0], verdict));
                    }
                }
            }
            r.message = if out.is_empty() { "no disks detected".into() } else { out.join(" · ") };
        }
        Request::DropCaches => {
            unsafe { libc::sync(); }
            if let Err(e) = std::fs::write("/proc/sys/vm/drop_caches", "3") { r.ok = false; r.message = e.to_string(); }
        }
    }
    r
}

fn main() {
    if unsafe { libc::geteuid() } != 0 {
        println!("{}", serde_json::to_string(&Response { ok: false, message: "helper harus dijalankan sebagai root (via pkexec)".into(), ..Default::default() }).unwrap());
        std::process::exit(1);
    }
    let mut s = String::new();
    let _ = std::io::stdin().take(4 * 1024 * 1024).read_to_string(&mut s);
    let resp = match serde_json::from_str::<Request>(&s) {
        Ok(req) => handle(req),
        Err(e) => Response { ok: false, message: format!("invalid request: {e}"), ..Default::default() },
    };
    println!("{}", serde_json::to_string(&resp).unwrap());
}
