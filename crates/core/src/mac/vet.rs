//! The last look at a path before it moves to Quarantine or is deleted. Every way out of DocMac passes through `vet`,
//! and it refuses whatever it cannot fully check.
use super::live::{Live, Now};
use super::sys::{How, Use};
use super::{cloud, halt, package, sys};
use crate::paths::{self, home};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Component, Path, PathBuf};

/// Never touched, whatever is inside. Lower case, because the disk does not tell upper from lower case.
const NEVER: &[&str] = &[
    // secrets
    ".ssh", ".gnupg", ".password-store", ".aws", ".azure", ".kube", ".docker", ".config/gcloud", ".config/gh", ".config/op", ".config/sops", ".config/age", ".local/share/keyrings",
    "library/keychains", "library/accounts", "library/cookies", "library/identityservices", "library/passes", "library/application support/com.apple.tcc",
    // letters, people, photos, dates
    "library/mail", "library/messages", "library/calendars", "library/reminders", "library/photos", "library/application support/addressbook", "library/application support/callhistorydb",
    "library/application support/callhistorytransactions", "library/application support/mobilesync", "library/safari",
    // kept by macOS
    "library/assistant", "library/autosave information", "library/biome", "library/containermanager", "library/daemon containers", "library/duetexpertcenter", "library/homekit", "library/intelligenceplatform",
    "library/metadata", "library/personalizationportrait", "library/sharing", "library/shortcuts", "library/suggestions", "library/trial",
    "library/application support/knowledge", "library/application support/com.apple.sharedfilelist",
    // in the cloud
    "library/mobile documents", "library/cloudstorage", "library/application support/clouddocs", "library/application support/fileprovider", "library/caches/cloudkit",
];

/// Apple's own apps keep letters, notes and more in these. Only the folders in `rules` may be cleaned.
const APPLE_BOXES: &[&str] = &["library/containers/com.apple.", "library/group containers/group.com.apple.", "library/group containers/com.apple."];
const APPLE_OPEN: &[&str] = &["library/containers/com.apple.mail/data/library/mail downloads/", "library/containers/com.apple.safari/data/library/caches/"];

/// Password managers and wallets, wherever their name shows up in ~/Library or in a hidden folder.
const SECRET: &[&str] = &["1password", "agilebits", "bitwarden", "dashlane", "enpass", "keepass", "keeper security", "lastpass", "nordpass", "protonpass", "proton pass", "strongbox", "authy", "yubico",
    "electrum", "exodus", "ledger live", "trezor", "metamask", "bitcoin", "monero", "wasabi wallet"];
const SECRET_EXT: &[&str] = &["photoslibrary", "photolibrary", "migratedphotolibrary", "aplibrary", "migratedaplibrary", "lrlibrary", "lrcat", "lrcat-data", "cocatalog", "cocatalogdb", "cosessiondb",
    "enpassdb", "psafe3", "keychain", "keychain-db", "kdbx", "kdb", "agilekeychain", "opvault", "1pif", "1pux"];

/// Does the name alone say that it holds photos or passwords?
pub fn secret_name(p: &Path) -> bool { p.extension().is_some_and(|e| SECRET_EXT.contains(&e.to_string_lossy().to_lowercase().as_str())) }

/// The one list that no rule, page or setting can overrule. `rel` is relative to the home folder.
pub fn never(rel: &Path) -> bool {
    let s = rel.to_string_lossy().to_lowercase();
    let parts: Vec<&str> = s.split('/').filter(|x| !x.is_empty()).collect();
    // the home folder itself, and the folders that macOS puts in it and in Library
    if parts.is_empty() || (parts.len() == 2 && parts[0] == "library") { return true; }
    if parts.len() == 1 && ["library", "applications", "desktop", "documents", "downloads", "movies", "music", "pictures", "public", "sites", ".trash", ".config", ".local", ".cache", ".cfusertextencoding"].contains(&parts[0]) { return true; }
    let under = |base: &str| s == base || s.strip_prefix(base).is_some_and(|r| r.starts_with('/'));
    if NEVER.iter().any(|n| under(n)) && !super::traces::recent(&s) { return true; }
    if APPLE_BOXES.iter().any(|b| s.starts_with(b)) && !APPLE_OPEN.iter().any(|o| s.starts_with(o) && s.len() > o.len()) { return true; }
    if parts.iter().any(|p| Path::new(p).extension().and_then(|e| e.to_str()).is_some_and(|e| SECRET_EXT.contains(&e))) { return true; }
    (parts[0] == "library" || parts[0].starts_with('.')) && secret(&parts)
}

/// Is one of these folders, in lower case, named after a password manager or a wallet?
pub fn secret(parts: &[&str]) -> bool { parts.iter().any(|p| SECRET.iter().any(|x| p.contains(x))) }

/// `never`, for an absolute path. Anything outside the home folder is out of bounds, and so is DocMac's own data and
/// everything that holds it.
pub fn protected(p: &Path) -> bool {
    let h = home();
    let Ok(rel) = p.strip_prefix(&h) else { return true };
    let own = paths::app_data();
    never(rel) || own.starts_with(p) || p.starts_with(&own)
}

fn show(e: std::io::Error) -> String {
    match e.raw_os_error() {
        Some(libc::EPERM) => "macOS does not allow it".into(),
        Some(libc::EACCES) => "no permission".into(),
        Some(libc::EDEADLK) => "is only in the cloud".into(),
        _ => e.to_string(),
    }
}

/// When the files of an item last changed: `write` is their contents, `change` also counts a move or a new owner.
#[derive(Clone, Copy, Debug, Default)]
pub struct Newest { pub write: i64, pub change: i64 }

/// The last time someone wrote to the file, or put a new one in its place.
pub fn written(md: &fs::Metadata) -> i64 { md.mtime().max(std::os::macos::fs::MetadataExt::st_birthtime(md)) }

/// Look at everything below `p`. One file that is locked, foreign, in the cloud or cannot be read keeps the whole item.
/// `own` is true for something from the user's own folders, where the name of a folder tells that it is synced.
/// `owner` is who everything must belong to, or `None` when an administrator looks.
fn inside(p: &Path, md: &fs::Metadata, dev: u64, own: bool, owner: Option<u32>, depth: u32, new: &mut Newest) -> Result<(), String> {
    let at = |why: &str| format!("{} {why}", p.file_name().unwrap_or_default().to_string_lossy());
    if md.dev() != dev { return Err(at("is on another disk")); }
    if owner.is_some_and(|o| md.uid() != o) { return Err(at("belongs to someone else")); }
    if sys::dataless(md) { return Err(at("is only in the cloud")); }
    if sys::locked(md) { return Err(at("is locked")); }
    let t = md.file_type();
    if t.is_socket() || t.is_fifo() || t.is_block_device() || t.is_char_device() { return Err(at("is in use by a program")); }
    if secret_name(p) { return Err(at("may hold photos or passwords")); }
    if !t.is_dir() {
        // the same time that the scan goes by, see `Usage::leaf`
        new.change = new.change.max(md.mtime()).max(md.ctime());
        new.write = new.write.max(written(md));
        return Ok(());
    }
    if depth > 200 { return Err(at("has too many folders inside each other")); }
    if cloud::marked(p) || (own && cloud::named(p)) { return Err(at("belongs to a cloud drive")); }
    for e in fs::read_dir(p).map_err(show)? {
        let e = e.map_err(show)?;
        if cloud::sign(&e.file_name()) { return Err(at("belongs to a cloud drive")); }
        inside(&e.path(), &e.metadata().map_err(show)?, dev, own, owner, depth + 1, new)?;
    }
    Ok(())
}

/// May `p` move or go? `live` says what runs and what is open.
pub fn vet(p: &Path, own: bool, cloud_roots: &[PathBuf], live: &Live) -> Result<Newest, String> {
    let real = place(p)?;
    if protected(p) { return Err("protected".into()); }
    if cloud::holds(p, cloud_roots) { return Err("is kept in the cloud".into()); }
    if package::inside_one(p, &home()) { return Err("is part of an app or a library".into()); }
    look(p, &real, own, Some(paths::uid()), live, &|_| false)
}

/// The second half of `vet`, for an app the user asked to remove, which is not in the home folder. Programs that `but`
/// names do not count.
pub fn app(p: &Path, real: &Path, live: &Live, but: &dyn Fn(&Path) -> bool) -> Result<(), String> { look(p, real, false, Some(paths::uid()), live, &|u| reads_only(u) || but(&u.exe)).map(|_| ()) }

/// Something in the Trash of another disk, see `disks`.
pub fn thrown_away(p: &Path, live: &Live) -> Result<Newest, String> { look(p, p, false, Some(paths::uid()), live, &|_| false) }

/// The same for an administrator, who may move what belongs to someone else. `p` must not lead through a link.
pub fn foreign(p: &Path, app: bool, live: &Live) -> Result<(), String> { look(p, p, false, None, live, &|u| app && reads_only(u)).map(|_| ()) }

fn look(p: &Path, real: &Path, own: bool, owner: Option<u32>, live: &Live, but: &dyn Fn(&Use) -> bool) -> Result<Newest, String> {
    let md = fs::symlink_metadata(p).map_err(show)?;
    if md.file_type().is_symlink() { return Err("is a link".into()); }
    let dev = p.parent().and_then(|d| fs::symlink_metadata(d).ok()).ok_or("no parent folder")?.dev();
    let mut new = Newest::default();
    inside(p, &md, dev, own, owner, 0, &mut new)?;
    // last, because a large folder takes a while to walk through
    live.with(|now| quiet(real, now, but)).map(|_| new)
}

const IN_USE: &str = "is in use";
/// Was it refused because a program uses it? That can pass in a moment.
pub fn busy(e: &str) -> bool { e.starts_with(IN_USE) }

/// Parts of macOS that look at the signature of an app and keep the file open for hours after the app was quit. They
/// read the program and nothing else, and nobody can quit them. Only an administrator without the protection of macOS
/// could put another program in these places.
const READERS: &[&str] = &["/System/Library/PrivateFrameworks/TCC.framework/Support/tccd", "/System/Library/PrivateFrameworks/TCC.framework/Versions/A/Support/tccd", "/usr/sbin/securityd", "/usr/libexec/syspolicyd"];
/// Is it one of those, and does it only read?
pub fn reads_only(u: &Use) -> bool { u.how == How::Read && READERS.iter().any(|r| &*u.exe == Path::new(r)) }

/// No disk is mounted below `real`, and no program works there, apart from the uses that `but` knows.
pub fn quiet(real: &Path, now: &Now, but: &dyn Fn(&Use) -> bool) -> Result<(), String> {
    let mounts = sys::mounts().ok_or("cannot tell which disks are connected")?;
    if mounts.iter().any(|m| m.starts_with(real)) { return Err("contains a mounted disk".into()); }
    if now.running.is_none() { return Err("cannot tell which apps are open".into()); }
    let open = now.open.as_ref().ok_or("cannot tell which files are open")?;
    match open.iter().find(|u| u.path.starts_with(real) && !but(u)) { Some(u) => Err(format!("{IN_USE} by {}", halt::name(&u.exe))), None => Ok(()) }
}

/// Where `p` really is. A path that is written in an odd way, or that leads through a link, is refused.
fn place(p: &Path) -> Result<PathBuf, String> {
    if !p.is_absolute() || !p.components().all(|c| matches!(c, Component::RootDir | Component::Normal(_))) { return Err("abnormal path".into()); }
    let h = home();
    let rel = p.strip_prefix(&h).map_err(|_| "outside your home folder")?;
    let (parent, name) = (p.parent().ok_or("no parent folder")?, p.file_name().ok_or("no name")?);
    let rh = fs::canonicalize(&h).map_err(show)?;
    // the name as the disk has it as well, because what is protected is known by its name
    let real = if fs::symlink_metadata(p).map_err(show)?.file_type().is_symlink() { fs::canonicalize(parent).map_err(show)?.join(name) } else { fs::canonicalize(p).map_err(show)? };
    // the same place written in other letters (the disk ignores upper and lower case) is still the same place
    if real.to_string_lossy().to_lowercase() != rh.join(rel).to_string_lossy().to_lowercase() { return Err("leads through a link".into()); }
    if never(real.strip_prefix(&rh).map_err(|_| "outside your home folder")?) { return Err("protected".into()); }
    Ok(real)
}
