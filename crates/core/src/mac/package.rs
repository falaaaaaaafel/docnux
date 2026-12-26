//! Folders that Finder shows as one document: apps, photo libraries, projects. DocMac never takes a file out of one.
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::Mutex;

const EXT: &[&str] = &[
    // programs
    "app", "appex", "bundle", "framework", "kext", "mpkg", "plugin", "xcframework", "prefpane", "qlgenerator", "saver", "systemextension", "wdgt", "workflow", "xpc", "component", "vst", "vst3", "aaxplugin",
    // libraries
    "aplibrary", "cocatalog", "fcpbundle", "fcpproject", "imovielibrary", "lrcat-data", "library", "lrdata", "lrlibrary", "migratedaplibrary", "migratedphotolibrary", "musiclibrary", "photolibrary", "photoslibrary", "theater", "tvlibrary",
    // documents
    "abbu", "band", "docset", "dvdmedia", "dtbase2", "dtsparse", "garageband", "graffle", "hype", "icbu", "key", "logicx", "mbox", "mindnode", "numbers", "ofocus", "oo3", "ooutline", "pages", "playground", "playgroundbook", "rtfd", "scptd", "scriv", "sketch", "textbundle", "ulysses",
    // developer
    "dsym", "swiftpm", "xcarchive", "xcappdata", "xcdatamodeld", "xcodeproj", "xcresult", "xcworkspace",
    // disks and virtual machines
    "backupbundle", "parallels", "pvm", "sparsebundle", "utm", "vbox", "vmwarevm",
    // still coming in
    "crdownload", "download", "part",
];

pub fn by_name(name: &OsStr) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| EXT.contains(&e.to_ascii_lowercase().as_str()))
}

/// Does macOS know this kind of folder as one document, because an app that is installed says so? It goes by the
/// extension, so one answer for each is enough. When macOS does not answer, it counts as one.
fn known_to_macos(dir: &Path) -> bool {
    static SEEN: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
    let Some(e) = dir.extension().map(|e| e.to_string_lossy().to_lowercase()) else { return false };
    // "1.2" in a folder called "Tool 1.2"
    if e.is_empty() || e.contains(' ') || e.bytes().all(|b| b.is_ascii_digit()) { return false; }
    if let Some(b) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(&e) { return *b; }
    let b = super::sys::is_package(dir).unwrap_or(true);
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(e, b);
    b
}

/// `dir` must be a folder.
pub fn is(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| (by_name(n) || known_to_macos(dir)) && !(identifier(n) && !["Contents", "Wrapper", "Info.plist"].iter().any(|c| dir.join(c).exists())))
        || dir.join("Contents/Info.plist").exists() || super::sys::bundle_bit(dir)
}

/// Apps name their folders in ~/Library after their identifier, and that can end in "app": `Caches/com.example.app`.
fn identifier(n: &OsStr) -> bool { let n = n.to_string_lossy(); n.ends_with(".app") && n.matches('.').count() >= 2 && !n.contains(' ') }

/// Is any folder above `p`, up to and without `base`, a package?
pub fn inside_one(p: &Path, base: &Path) -> bool {
    p.ancestors().skip(1).take_while(|a| a.starts_with(base) && *a != base).any(is)
}
