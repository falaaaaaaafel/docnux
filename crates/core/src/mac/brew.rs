//! Apps that Homebrew installed. Homebrew has to remove them again, or it goes on thinking that they are there.
use crate::{distro::which, fmt, paths};
use std::collections::HashMap;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const ROOMS: &[&str] = &["/opt/homebrew/Caskroom", "/usr/local/Caskroom"];

/// App in Applications -> cask. Homebrew leaves a link to each app it put there.
pub fn casks() -> HashMap<PathBuf, String> {
    let mut m = HashMap::new();
    let list = |d: &Path| -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect() };
    for cask in ROOMS.iter().flat_map(|r| list(Path::new(r))) {
        let Some(token) = cask.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        for f in list(&cask).iter().flat_map(|v| list(v)) { if let Ok(to) = std::fs::read_link(f) { m.insert(to, token.clone()); } }
    }
    m
}

pub fn valid(cask: &str) -> bool { !cask.is_empty() && !cask.starts_with('-') && cask.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'@' | b'.' | b'_' | b'+')) }

/// Will Homebrew ask for a password? Its own copy of the recipe tells: these steps need one.
pub fn asks(cask: &str) -> bool {
    fn recipes(d: &Path, name: &str, depth: u8) -> Vec<PathBuf> {
        std::fs::read_dir(d).into_iter().flatten().flatten().flat_map(|e| {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) { if depth < 4 { recipes(&p, name, depth + 1) } else { vec![] } }
            else if p.file_stem().is_some_and(|n| n == name) && p.extension().is_some_and(|e| e == "rb" || e == "json") { vec![p] } else { vec![] }
        }).collect()
    }
    valid(cask) && ROOMS.iter().flat_map(|r| recipes(&Path::new(r).join(cask).join(".metadata"), cask, 0)).filter_map(|p| std::fs::read_to_string(p).ok()).any(|s| needs(&s))
}
fn needs(recipe: &str) -> bool {
    // what `zap` lists is not part of a plain uninstall
    let s = recipe.split("zap ").next().and_then(|s| s.split("\"zap\"").next()).unwrap_or("");
    s.lines().map(|l| l.trim_start()).any(|l| l.starts_with("pkg ")) || ["pkgutil:", "launchctl:", "delete:", "kext:", "sudo: true", "\"pkg\":", "\"pkgutil\":", "\"launchctl\":", "\"delete\":", "\"kext\":"].iter().any(|k| s.contains(k))
}

pub fn uninstall(cask: &str) -> Result<(), String> {
    if !valid(cask) { return Err("unknown cask".into()); }
    let brew = which("brew").ok_or("Homebrew was not found")?;
    // without a terminal, a cask that needs a password fails instead of asking for one
    let o = Command::new(brew).args(["uninstall", "--cask", cask]).env("HOMEBREW_NO_AUTO_UPDATE", "1").env("HOMEBREW_NO_ENV_HINTS", "1").env("SUDO_ASKPASS", "/usr/bin/false")
        .stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if o.status.success() { return Ok(()); }
    let e = String::from_utf8_lossy(&o.stderr).into_owned();
    Err(if e.contains("sudo") || e.contains("password") { PASSWORD.into() } else { e.lines().find(|l| l.starts_with("Error")).unwrap_or("Homebrew could not remove it").to_string() })
}
pub const PASSWORD: &str = "Homebrew needs your password for this app";

fn quoted(p: &Path) -> String { format!("'{}'", p.to_string_lossy().replace('\'', r"'\''")) }

/// Homebrew asks for the password in Terminal, so open it with the command, and wait until it is done or the window is closed.
pub fn in_terminal(casks: &[String], wait: Duration) -> Result<(), String> {
    if casks.is_empty() || !casks.iter().all(|c| valid(c)) { return Err("unknown cask".into()); }
    let brew = PathBuf::from(which("brew").ok_or("Homebrew was not found")?);
    let dir = paths::app_data().join("terminal");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|e| e.to_string())?;
    let (file, done) = (dir.join("uninstall.command"), dir.join(format!("done-{}-{}", std::process::id(), fmt::now())));
    std::fs::write(&file, script(&brew, casks, &done)).and_then(|_| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700))).map_err(|e| e.to_string())?;
    let opened = Command::new("/usr/bin/open").args(["-a", "Terminal"]).arg(&file).status().is_ok_and(|s| s.success());
    if !opened { return Err("Terminal did not open".into()); }
    let start = std::time::Instant::now();
    while start.elapsed() < wait && !done.exists() { std::thread::sleep(Duration::from_millis(500)); }
    let ended = std::fs::remove_file(&done).is_ok();
    let _ = std::fs::remove_file(&file);
    if ended { Ok(()) } else { Err("Terminal is still busy with it".into()) }
}

pub fn script(brew: &Path, casks: &[String], done: &Path) -> String {
    format!("#!/bin/sh\ntrap 'echo x > {}' EXIT\ntrap 'exit 1' HUP INT TERM\nclear\necho 'Homebrew may ask for the password of your Mac. DocMac does not see it.'\necho\n{} uninstall --cask {}\necho\necho 'You can close this window and go back to DocMac.'\n",
        quoted(done).replace('\'', r"'\''"), quoted(brew), casks.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn password() {
        assert!(!needs("cask \"x\" do\n  app \"X.app\"\n  uninstall quit: \"com.example.x\"\n  zap trash: \"~/Library/x\", delete: \"/Library/x\"\nend"));
        assert!(needs("cask \"x\" do\n  pkg \"X.pkg\"\nend") && needs("  uninstall launchctl: \"com.example.x\"") && needs(r#"{"artifacts":[{"pkg":["X.pkg"]}]}"#));
    }
    #[test]
    fn terminal_script() {
        let d = std::env::temp_dir().join(format!("docmac it's {}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (f, done) = (d.join("a.command"), d.join("done"));
        std::fs::write(&f, script(Path::new("/bin/echo"), &["one".into(), "two@3".into()], &done)).unwrap();
        let o = Command::new("/bin/sh").arg(&f).output().unwrap();
        assert!(String::from_utf8_lossy(&o.stdout).contains("uninstall --cask one two@3") && done.exists());
        std::fs::remove_dir_all(&d).unwrap();
        assert!(!valid("-x") && !valid("a;b") && !valid("") && valid("google-chrome@beta"));
    }
}
