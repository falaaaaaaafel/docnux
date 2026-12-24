//! Folders that Finder shows as one document: apps, photo libraries, projects. DocMac never takes a file out of one.
use std::ffi::OsStr;
use std::path::Path;

const EXT: &[&str] = &[
    // programs
    "app", "appex", "bundle", "framework", "kext", "plugin", "prefpane", "qlgenerator", "saver", "systemextension", "wdgt", "workflow", "xpc", "component", "vst", "vst3", "aaxplugin",
    // libraries
    "aplibrary", "cocatalog", "fcpbundle", "fcpproject", "imovielibrary", "lrcat-data", "lrdata", "lrlibrary", "migratedaplibrary", "migratedphotolibrary", "musiclibrary", "photolibrary", "photoslibrary", "theater", "tvlibrary",
    // documents
    "band", "dtbase2", "dtsparse", "garageband", "graffle", "key", "logicx", "mindnode", "numbers", "oo3", "pages", "playground", "playgroundbook", "rtfd", "scptd", "scriv", "sketch", "ulysses",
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

/// `dir` must be a folder.
pub fn is(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| by_name(n) && !(identifier(n) && !["Contents", "Wrapper", "Info.plist"].iter().any(|c| dir.join(c).exists())))
        || dir.join("Contents/Info.plist").exists() || super::sys::bundle_bit(dir)
}

/// Apps name their folders in ~/Library after their identifier, and that can end in "app": `Caches/com.example.app`.
fn identifier(n: &OsStr) -> bool { let n = n.to_string_lossy(); n.ends_with(".app") && n.matches('.').count() >= 2 && !n.contains(' ') }

/// Is any folder above `p`, up to and without `base`, a package?
pub fn inside_one(p: &Path, base: &Path) -> bool {
    p.ancestors().skip(1).take_while(|a| a.starts_with(base) && *a != base).any(is)
}
