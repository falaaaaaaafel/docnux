//! Folders that macOS keeps locked until the user turns on Full Disk Access. DocMac looks at them only when the
//! permission is there, so it never causes a permission question that the user did not ask for.
use crate::paths::home;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};

const UNKNOWN: u8 = 0;
const YES: u8 = 1;
const NO: u8 = 2;
static STATE: AtomicU8 = AtomicU8::new(UNKNOWN);
static FORCED: AtomicU8 = AtomicU8::new(UNKNOWN);

/// Is Full Disk Access on? The answer is remembered; `refresh` asks again.
pub fn full_disk() -> bool {
    match (FORCED.load(Ordering::Relaxed), STATE.load(Ordering::Relaxed)) {
        (UNKNOWN, UNKNOWN) => refresh(),
        (UNKNOWN, s) => s == YES,
        (f, _) => f == YES,
    }
}

/// The permission has no question of its own. The way to know is to open a file that only it opens. This also puts
/// DocMac in the list in System Settings, switched off.
pub fn refresh() -> bool {
    let db = "Library/Application Support/com.apple.TCC/TCC.db";
    let yes = [home().join(db), Path::new("/").join(db)].iter().any(|p| std::fs::File::open(p).is_ok());
    STATE.store(if yes { YES } else { NO }, Ordering::Relaxed);
    full_disk()
}

/// For tests: pretend the permission is on or off.
#[doc(hidden)]
pub fn force(on: bool) { FORCED.store(if on { YES } else { NO }, Ordering::Relaxed); }

const LOCKED: &[&str] = &[
    ".Trash",
    "Library/Accounts", "Library/Application Support/AddressBook", "Library/Application Support/CallHistoryDB", "Library/Application Support/CallHistoryTransactions",
    "Library/Application Support/CloudDocs", "Library/Application Support/com.apple.TCC", "Library/Application Support/com.apple.sharedfilelist", "Library/Application Support/FileProvider",
    "Library/Application Support/Knowledge", "Library/Application Support/MobileSync", "Library/Assistant", "Library/Autosave Information", "Library/Biome",
    "Library/Caches/CloudKit", "Library/Caches/FamilyCircle", "Library/Caches/com.apple.HomeKit", "Library/Caches/com.apple.Safari", "Library/Caches/com.apple.Safari.SafeBrowsing",
    "Library/Caches/com.apple.containermanagerd", "Library/Caches/com.apple.findmy.fmfcore", "Library/Caches/com.apple.findmy.fmipcore", "Library/Caches/com.apple.homed",
    "Library/Calendars", "Library/CloudStorage", "Library/ContainerManager", "Library/Containers", "Library/Cookies", "Library/CoreFollowUp", "Library/Daemon Containers", "Library/DoNotDisturb",
    "Library/DuetExpertCenter", "Library/Group Containers", "Library/HomeKit", "Library/IdentityServices", "Library/IntelligencePlatform", "Library/Mail", "Library/Messages",
    "Library/Metadata", "Library/Mobile Documents", "Library/PersonalizationPortrait", "Library/Photos", "Library/Reminders", "Library/Safari", "Library/Sharing", "Library/Shortcuts",
    "Library/StatusKit", "Library/Suggestions", "Library/Trial", "Library/Weather",
];

/// Does macOS keep this folder, or one above it, locked?
pub fn is_locked_place(p: &Path) -> bool {
    let h = home();
    let Ok(rel) = p.strip_prefix(&h) else { return false };
    LOCKED.iter().any(|l| rel.starts_with(l)) || rel.components().any(|c| {
        let e = Path::new(c.as_os_str()).extension().and_then(|e| e.to_str()).unwrap_or("");
        ["photoslibrary", "musiclibrary", "tvlibrary"].contains(&e)
    })
}

pub fn locked_places() -> Vec<std::path::PathBuf> { LOCKED.iter().map(|l| home().join(l)).collect() }

pub fn may_enter(dir: &Path) -> bool { full_disk() || !is_locked_place(dir) }
