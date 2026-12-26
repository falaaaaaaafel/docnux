//! Scheduled scans through a LaunchAgent of the user. It scans and notifies, and never deletes.
use crate::paths::{self, home};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Freq { Off, Daily, Weekly }

fn label() -> String { format!("{}.scan", crate::BUNDLE_ID) }
fn file() -> PathBuf { home().join(format!("Library/LaunchAgents/{}.plist", label())) }

pub fn current() -> Freq {
    let Some(d) = crate::mac::plist(&file()) else { return Freq::Off };
    match d.get("StartCalendarInterval").and_then(|x| x.as_dictionary()) { Some(c) if c.contains_key("Weekday") => Freq::Weekly, Some(_) => Freq::Daily, None => Freq::Off }
}

/// An app opened straight from a disk image runs from a place that is gone tomorrow.
fn stays(exe: &Path) -> bool { !exe.starts_with("/Volumes") && !exe.starts_with("/private/var/folders") && !exe.to_string_lossy().contains("/AppTranslocation/") }

pub fn plist_for(f: Freq, exe: &Path) -> plist::Value {
    let mut when = plist::Dictionary::new();
    if f == Freq::Weekly { when.insert("Weekday".into(), 1.into()); }
    when.insert("Hour".into(), 12.into());
    when.insert("Minute".into(), 20.into());
    let mut d = plist::Dictionary::new();
    d.insert("Label".into(), label().into());
    d.insert("ProgramArguments".into(), plist::Value::Array(vec![exe.display().to_string().into(), "--scheduled".into()]));
    // a Mac that slept through the time runs it when it wakes up
    d.insert("StartCalendarInterval".into(), when.into());
    d.insert("ProcessType".into(), "Background".into());
    d.insert("LowPriorityIO".into(), true.into());
    // shown under Login Items as DocMac instead of as a stray file
    d.insert("AssociatedBundleIdentifiers".into(), crate::BUNDLE_ID.into());
    d.into()
}

pub fn apply(f: Freq, exe: &Path) -> Result<(), String> {
    let p = file();
    let domain = format!("gui/{}", paths::uid());
    if f != Freq::Off && !stays(exe) { return Err("move DocMac to Applications first".into()); }
    // macOS reads the file only once, so the old one has to go before a new one comes
    let _ = Command::new("launchctl").args(["bootout", &format!("{domain}/{}", label())]).output();
    if f == Freq::Off { return match std::fs::remove_file(&p) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()), _ => Ok(()) }; }
    std::fs::create_dir_all(p.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    let mut b = vec![];
    plist_for(f, exe).to_writer_xml(&mut b).map_err(|e| e.to_string())?;
    paths::write_atomic(&p, &b).map_err(|e| e.to_string())?;
    let o = Command::new("launchctl").args(["bootstrap", &domain]).arg(&p).output().map_err(|e| e.to_string())?;
    if o.status.success() { return Ok(()); }
    let _ = std::fs::remove_file(&p);
    Err(String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("launchctl failed").to_string())
}

/// DocMac never had another name.
pub fn migrate_legacy(_: &Path) {}

/// The text goes in as an argument, not into the script, so it cannot become part of the script.
pub fn notify(title: &str, body: &str) {
    let _ = Command::new("/usr/bin/osascript").args(["-e", "on run a", "-e", "display notification (item 2 of a) with title (item 1 of a)", "-e", "end run", "--", title, body]).output();
}
