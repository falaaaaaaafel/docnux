//! docnux-helper: tiny privileged executor. Reads ONE JSON request on stdin, writes ONE JSON response.
//! It trusts nothing: every path is validated against a compiled-in allowlist and every
//! command is built from a fixed table with validated arguments (never a shell).
use docnux_core::{guard, proto::{Request, Response}, walk};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128
        && n.chars().next().map_or(false, |c| c.is_ascii_alphanumeric())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "+_.@:-".contains(c))
}

const PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// apt, dnf and zypper silently remove everything that depends on the package as well, which can take a
/// whole desktop with it. Ask them first and refuse when anything beyond `names` would go. The other
/// package managers refuse by themselves, and pacman is asked only to learn why.
fn only_these(manager: &str, names: &[&str]) -> Result<(), String> {
    let ask = |bin: &str, args: &[&str]| Command::new(bin).args(args).args(names).env("PATH", PATH).env("LC_ALL", "C")
        .stdin(Stdio::null()).output().map_err(|e| format!("{bin}: {e}"));
    match manager {
        "apt" => {
            let o = ask("apt-get", &["-s", "purge", "--"])?;
            if !o.status.success() { return Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("apt-get cannot remove this").into()); }
            refuse(&extra_removals(&String::from_utf8_lossy(&o.stdout), names))
        }
        "dnf" | "zypper" => {
            let o = ask("rpm", &["-e", "--test", "--"])?;
            if o.status.success() { return Ok(()); }
            let e = String::from_utf8_lossy(&o.stderr);
            Err(format!("not removed: {}", e.lines().last().unwrap_or("other packages need it").trim().trim_start_matches("error: ")))
        }
        "pacman" => {
            let o = ask("pacman", &["-Rn", "--print", "--"])?;
            if o.status.success() { return Ok(()); }
            let all = format!("{}\n{}", String::from_utf8_lossy(&o.stderr), String::from_utf8_lossy(&o.stdout));
            Err(format!("not removed: {}", all.lines().find(|l| l.contains(" breaks dependency ")).or(all.lines().find(|l| !l.trim().is_empty())).unwrap_or("other packages need it").trim_start_matches(":: ").trim_start_matches("error: ")))
        }
        _ => Ok(()),
    }
}

/// The names that can go together, and why the others cannot. One that would take something else along does not hold up
/// the rest. `Err` when nothing can go.
fn together<'a>(names: &[&'a str], ask: &dyn Fn(&[&str]) -> Result<(), String>) -> Result<(Vec<&'a str>, Vec<String>), String> {
    let Err(all) = ask(names) else { return Ok((names.to_vec(), vec![])) };
    if names.len() == 1 || names.len() > 40 { return Err(all); }
    let mut go: Vec<&str> = vec![];
    let mut no: Vec<(&str, String)> = names.iter().map(|n| (*n, String::new())).collect();
    // one that needs another of them can only go after that one was let through, so look again until nothing changes
    loop {
        let before = go.len();
        no.retain_mut(|(n, why)| { let mut with = go.clone(); with.push(n); match ask(&with) { Ok(()) => { go = with; false } Err(e) => { *why = e; true } } });
        if go.len() == before || no.is_empty() { break; }
    }
    if go.is_empty() { return Err(all); }
    Ok((go, no.into_iter().map(|(n, e)| format!("{n}: {e}")).collect()))
}

fn refuse(extra: &[String]) -> Result<(), String> {
    if extra.is_empty() { return Ok(()); }
    let more = if extra.len() > 3 { format!(" and {} more", extra.len() - 3) } else { String::new() };
    Err(format!("not removed: it would also remove {}{more}", extra.iter().take(3).cloned().collect::<Vec<_>>().join(", ")))
}

/// Packages in an `apt-get -s purge` transcript that were not asked for.
fn extra_removals(transcript: &str, names: &[&str]) -> Vec<String> {
    let bare = |s: &str| s.split(':').next().unwrap_or(s).to_string();
    let asked: Vec<String> = names.iter().map(|n| bare(n)).collect();
    transcript.lines().filter_map(|l| l.strip_prefix("Purg ").or_else(|| l.strip_prefix("Remv ")))
        .filter_map(|l| l.split_whitespace().next()).map(bare)
        .filter(|p| !asked.contains(p))
        // the modules that belong to a kernel image being removed
        .filter(|p| !asked.iter().filter_map(|a| a.strip_prefix("linux-image-")).any(|v| p.starts_with("linux-modules-") && p.ends_with(v)))
        .collect()
}

fn run(bin: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(bin).args(args).env("PATH", PATH).env("LC_ALL", "C").env("DEBIAN_FRONTEND", "noninteractive")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| format!("{bin}: {e}"))?;
    if out.status.success() { Ok(()) } else {
        let e = String::from_utf8_lossy(&out.stderr);
        Err(format!("{bin} failed: {}", e.lines().last().unwrap_or("")))
    }
}

fn held_open(file: &str) -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten()
        .flat_map(|e| std::fs::read_dir(e.path().join("fd")).into_iter().flatten().flatten())
        .any(|f| std::fs::read_link(f.path()).is_ok_and(|l| l == std::path::Path::new(file)))
}

fn handle(req: Request) -> Response {
    let mut r = Response { ok: true, ..Default::default() };
    match req {
        Request::Ping => r.message = "pong".into(),
        Request::Delete { paths } => {
            let roots = guard::system_roots();
            for p in paths {
                let path = PathBuf::from(&p);
                if path.starts_with("/var/log/journal") { r.errors.push(format!("{p}: managed by journald")); continue; }
                if let Err(e) = guard::validate_under(&path, &roots) { r.errors.push(format!("{p}: {e}")); continue; }
                let sz = walk::usage(&path).bytes;
                match guard::remove(&path) { Ok(()) => r.freed += sz, Err(e) => r.errors.push(format!("{p}: {e}")) }
            }
        }
        Request::PkgRemove { manager, names } => {
            if names.is_empty() || names.len() > 500 || !names.iter().all(|n| valid_name(n)) { return Response { ok: false, message: "invalid package name".into(), ..Default::default() }; }
            let n: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
            let (bin, mut args): (&str, Vec<&str>) = match manager.as_str() {
                // only what is on the list: none of these may clear away other packages that nothing needs any more
                "pacman" => ("pacman", vec!["-Rn", "--noconfirm", "--"]),
                "apt" => ("apt-get", vec!["-y", "-o", "APT::Get::AutomaticRemove=false", "purge", "--"]),
                "dnf" => ("dnf", vec!["-y", "--setopt=clean_requirements_on_remove=False", "remove", "--"]),
                "zypper" => ("zypper", vec!["-n", "rm", "--no-clean-deps", "--"]),
                "apk" => ("apk", vec!["del", "--"]),
                "xbps" => ("xbps-remove", vec!["-y", "--"]),
                _ => return Response { ok: false, message: "unsupported package manager".into(), ..Default::default() },
            };
            let go = match together(&n, &|v| only_these(&manager, v)) { Ok((go, no)) => { r.ok = no.is_empty(); r.errors = no; go } Err(e) => return Response { ok: false, message: e, ..Default::default() } };
            args.extend(go);
            if let Err(e) = run(bin, &args) { r.ok = false; r.message = e; }
        }
        Request::JournalVacuum { max_mb } => {
            let mb = max_mb.clamp(50, 4096);
            if let Err(e) = run("journalctl", &[&format!("--vacuum-size={mb}M")]) { r.ok = false; r.message = e; }
        }
        // never `system prune`: it deletes stopped containers together with the data inside them
        Request::DockerPrune => for args in [["image", "prune", "-f"], ["builder", "prune", "-f"]] {
            if let Err(e) = run("docker", &args) { r.ok = false; r.message = e; }
        },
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
                    // pacman keeps the lock file open for as long as it runs, whatever the frontend is called
                    if held_open("/var/lib/pacman/db.lck") || busy(&["pacman", "yay", "paru", "pamac", "pamac-daemon", "octopi", "packagekitd"]) { return Response { ok: false, message: "pacman is running, lock not removed".into(), ..Default::default() }; }
                    if let Err(e) = std::fs::remove_file("/var/lib/pacman/db.lck") { if e.kind() != std::io::ErrorKind::NotFound { r.ok = false; r.message = e.to_string(); } }
                }
                "apt" => {
                    if busy(&["apt", "apt-get", "dpkg", "aptitude", "unattended-upgr", "packagekitd"]) { return Response { ok: false, message: "apt/dpkg is running, lock not removed".into(), ..Default::default() }; }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apt_transcript_reveals_extra_removals() {
        let t = "Reading package lists...\nPurg gnome-shell [46.0]\nPurg gdm3 [46.0] [ubuntu-desktop:amd64 ]\nRemv python3:amd64 [3.12]\n";
        assert_eq!(extra_removals(t, &["python3"]), ["gnome-shell", "gdm3"]);
        assert!(refuse(&extra_removals(t, &["python3"])).is_err());
        assert!(extra_removals("Purg gimp [2.10]\n", &["gimp"]).is_empty());
    }

    #[test]
    fn old_kernel_takes_its_own_modules_only() {
        let t = "Purg linux-modules-extra-6.8.0-40-generic [x]\nPurg linux-image-6.8.0-40-generic [x]\n";
        assert!(extra_removals(t, &["linux-image-6.8.0-40-generic"]).is_empty());
        let t = "Purg linux-image-generic [x]\nPurg linux-image-6.8.0-40-generic [x]\n";
        assert_eq!(extra_removals(t, &["linux-image-6.8.0-40-generic"]), ["linux-image-generic"]);
    }

    #[test]
    fn one_refused_package_does_not_hold_up_the_rest() {
        // "app" needs "lib", and "desktop", which nobody ticked, needs "shell"
        let ask = |v: &[&str]| if v.contains(&"shell") { Err("desktop".to_string()) } else if v.contains(&"lib") && !v.contains(&"app") { Err("app".into()) } else { Ok(()) };
        assert_eq!(together(&["lib", "app"], &ask).unwrap(), (vec!["lib", "app"], vec![]));
        assert_eq!(together(&["lib", "shell", "app"], &ask).unwrap(), (vec!["app", "lib"], vec!["shell: desktop".to_string()]));
        assert!(together(&["shell"], &ask).is_err() && together(&["shell", "lib"], &ask).is_err());
    }

    #[test]
    fn package_names_cannot_be_options() {
        for bad in ["", "-y", "--root=/", "a b", "a;b", "../x"] { assert!(!valid_name(bad), "{bad}"); }
        assert!(valid_name("gtk+3.0") && valid_name("lib32-glibc") && valid_name("foo:i386"));
    }
}

fn main() {
    if unsafe { libc::geteuid() } != 0 {
        println!("{}", serde_json::to_string(&Response { ok: false, message: "the helper must run as root (through pkexec)".into(), ..Default::default() }).unwrap());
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
