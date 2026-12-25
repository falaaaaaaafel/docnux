//! Things that other programs load: sounds, previews, panes of System Settings. Their installers rarely come with a way
//! to remove them. Audio drivers are left out, because macOS has them open all the time.
use super::{bundle_id, offered, package, plist, sys};
use crate::apps::{App, Kind};
use crate::uninstall::{By, Part};
use crate::{paths::home, walk};
use rayon::prelude::*;
use std::path::{Component, Path, PathBuf};

struct Sort { dir: &'static str, ends: &'static [&'static str], kind: u8 }
const fn sort(kind: u8, dir: &'static str, ends: &'static [&'static str]) -> Sort { Sort { dir, ends, kind } }
/// The kinds, as the app names them.
pub const AUDIO: u8 = 0;
/// Below a Library folder, in lower case.
const SORTS: &[Sort] = &[
    sort(AUDIO, "audio/plug-ins/components", &["component"]), sort(AUDIO, "audio/plug-ins/vst", &["vst"]), sort(AUDIO, "audio/plug-ins/vst3", &["vst3"]), sort(AUDIO, "audio/plug-ins/clap", &["clap"]),
    sort(1, "internet plug-ins", &["plugin", "webplugin", "bundle"]), sort(2, "quicklook", &["qlgenerator"]), sort(3, "preferencepanes", &["prefpane"]), sort(4, "screen savers", &["saver", "qtz"]),
    sort(5, "input methods", &["app"]), sort(6, "keyboard layouts", &["keylayout", "bundle"]), sort(7, "colorpickers", &["colorpicker"]), sort(8, "spotlight", &["mdimporter"]),
];

/// Which kind of plug-in is `rel`, below a Library folder? Only the plug-in itself, not what is inside it.
fn kind(rel: &Path) -> Option<u8> {
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) { return None; }
    let s = rel.to_str()?.to_lowercase();
    let (dir, name) = s.rsplit_once('/')?;
    let (stem, end) = name.rsplit_once('.')?;
    if stem.is_empty() || stem.starts_with('.') || stem.starts_with("com.apple.") || dir.contains("com.apple.") { return None; }
    SORTS.iter().find(|x| x.ends.contains(&end) && (dir == x.dir || x.kind == AUDIO && dir.strip_prefix(x.dir).and_then(|r| r.strip_prefix('/')).is_some_and(vendor))).map(|x| x.kind)
}
/// Makers of sounds often have a folder of their own.
fn vendor(d: &str) -> bool { !d.contains('/') && !d.starts_with('.') && d != "apple" && !SORTS.iter().any(|x| x.ends.iter().any(|e| d.ends_with(&format!(".{e}")))) }

/// Does an administrator have to move it? `None` when it is no plug-in.
fn whose(p: &Path) -> Option<bool> { if let Ok(r) = p.strip_prefix(home().join("Library")) { kind(r).map(|_| false) } else { kind(p.strip_prefix("/Library").ok()?).map(|_| true) } }
/// May an administrator take this one? It looks at the disk, because what belongs to macOS says so inside.
pub fn system(p: &Path) -> bool { whose(p) == Some(true) && !apple(p) }
fn apple(p: &Path) -> bool { bundle_id(p).is_some_and(|i| i.to_lowercase().starts_with("com.apple.")) || std::fs::symlink_metadata(p).map_or(true, |m| m.file_type().is_symlink() || sys::locked(&m)) }

pub fn list() -> Vec<(App, Vec<Part>)> { list_in(&[home().join("Library"), "/Library".into()]) }
pub fn list_in(libs: &[PathBuf]) -> Vec<(App, Vec<Part>)> {
    let read = |d: &Path| -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect() };
    let mut found: Vec<(PathBuf, u8)> = vec![];
    for l in libs {
        // the disk does not tell upper from lower case, but `read_dir` gives back what was asked for
        for x in SORTS {
            for p in read(&l.join(real(x.dir))) {
                let below = if x.kind == AUDIO && p.is_dir() && !package::is(&p) { read(&p) } else { vec![] };
                found.extend(std::iter::once(p).chain(below).filter_map(|p| { let k = kind(p.strip_prefix(l).ok()?)?; Some((p, k)) }));
            }
        }
    }
    let mut v: Vec<(App, Vec<Part>)> = found.into_par_iter().filter(|(p, _)| !apple(p) && offered(p)).filter_map(|(p, k)| {
        let info = plist(&p.join("Contents/Info.plist")).unwrap_or_default();
        let text = |k: &str| info.get(k).and_then(|v| v.as_string()).unwrap_or("").to_string();
        let all = !p.starts_with(home());
        let bytes = walk::usage(&p).bytes;
        let desc = [text("CFBundleShortVersionString"), text("CFBundleIdentifier"), if all { "for everyone on this Mac".into() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let app = App { name: p.file_stem()?.to_string_lossy().into_owned(), id: String::new(), kind: Kind::Plugin(k), bytes, desc, path: p.clone(), bundle: text("CFBundleIdentifier"), used: 0, idle: false, maker: String::new(), store: false };
        Some((app, vec![Part { path: p, bytes, by: By::Id, admin: all, on: true }]))
    }).collect();
    v.sort_by(|a, b| b.0.bytes.cmp(&a.0.bytes).then(a.0.path.cmp(&b.0.path)));
    v
}
/// As macOS writes these folders.
fn real(dir: &str) -> &str {
    match dir {
        "audio/plug-ins/components" => "Audio/Plug-Ins/Components", "audio/plug-ins/vst" => "Audio/Plug-Ins/VST", "audio/plug-ins/vst3" => "Audio/Plug-Ins/VST3", "audio/plug-ins/clap" => "Audio/Plug-Ins/CLAP",
        "internet plug-ins" => "Internet Plug-Ins", "quicklook" => "QuickLook", "preferencepanes" => "PreferencePanes", "screen savers" => "Screen Savers", "input methods" => "Input Methods",
        "keyboard layouts" => "Keyboard Layouts", "colorpickers" => "ColorPickers", "spotlight" => "Spotlight", d => d,
    }
}

/// May this job go? The plug-in itself, and nothing else.
pub fn check(a: &App, parts: &[Part]) -> Result<(), String> {
    let [p] = parts else { return Err("not a plug-in".into()) };
    if p.path != a.path || whose(&a.path) != Some(p.admin) { return Err("not a plug-in".into()); }
    if std::fs::symlink_metadata(&a.path).is_err() { return Err("no longer exists".into()); }
    if apple(&a.path) { return Err("protected".into()); }
    if plist(&a.path.join("Contents/Info.plist")).and_then(|d| d.get("CFBundleIdentifier")?.as_string().map(String::from)).unwrap_or_default() != a.bundle { return Err("it changed since the list was made".into()); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_plug_in_itself() {
        let k = |s: &str| kind(Path::new(s));
        assert_eq!(k("Audio/Plug-Ins/VST3/Verb.vst3"), Some(AUDIO));
        assert_eq!(k("Audio/Plug-Ins/VST3/Maker/Verb.vst3"), Some(AUDIO));
        assert_eq!(k("PreferencePanes/MySQL.prefPane"), Some(3));
        assert_eq!(k("Input Methods/Squirrel.app"), Some(5));
        for no in ["", "Audio/Plug-Ins/VST3", "Audio/Plug-Ins/HAL/Sound.driver", "Audio/Plug-Ins/VST3/A/B/Verb.vst3", "Audio/Plug-Ins/VST3/A.vst3/Verb.vst3", "Audio/Plug-Ins/VST3/Apple/Verb.vst3", "Audio/Plug-Ins/VST3/Verb.component",
            "PreferencePanes/A/B.prefPane", "PreferencePanes/com.apple.x.prefPane", "PreferencePanes/.prefPane", "PreferencePanes", "../PreferencePanes/A.prefPane", "Preferences/a.plist", "Input Methods/A.app/Contents", "LaunchDaemons/a.plist"] { assert_eq!(k(no), None, "{no}"); }
        for x in SORTS { assert_eq!(real(x.dir).to_lowercase(), x.dir); }
    }
}
