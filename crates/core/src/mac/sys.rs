//! The few macOS calls DocMac needs, each behind a safe function. Everything returns `None` when macOS does not answer,
//! so that callers can refuse instead of guessing.
use std::ffi::{CStr, CString, OsStr};
use std::os::macos::fs::MetadataExt;
use std::os::raw::{c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// sys/stat.h
const UF_IMMUTABLE: u32 = 0x2;
const UF_APPEND: u32 = 0x4;
const UF_DATAVAULT: u32 = 0x80;
const SF_IMMUTABLE: u32 = 0x2_0000;
const SF_APPEND: u32 = 0x4_0000;
const SF_RESTRICTED: u32 = 0x8_0000;
const SF_NOUNLINK: u32 = 0x10_0000;
const SF_DATALESS: u32 = 0x4000_0000;

// sys/resource.h
const IOPOL_SCOPE_PROCESS: c_int = 0;
const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: c_int = 3;
const IOPOL_MATERIALIZE_DATALESS_FILES_OFF: c_int = 1;

// sys/proc_info.h: `vnode_fdinfowithpath` starts with a 24 byte `proc_fileinfo`
const PROC_PIDFDVNODEPATHINFO: c_int = 2;
#[repr(C)]
struct FdPath { file: [u64; 3], node: libc::vnode_info_path }
// sys/fcntl.h
const FWRITE: u32 = 2;
// `proc_bsdshortinfo`, which macOS tells about the processes of others as well
const PROC_PIDT_SHORTBSDINFO: c_int = 13;
#[repr(C)]
struct ShortInfo { pid: u32, ppid: u32, pgid: u32, status: u32, comm: [u8; 16], flags: u32, uid: u32, gid: u32, ruid: u32, rgid: u32, svuid: u32, svgid: u32, rfu: u32 }

// sys/codesign.h
const CS_OPS_CDHASH: u32 = 5;
// sys/stdio.h: a link anywhere on the way is an error
const RENAME_NOFOLLOW_ANY: u32 = 0x10;

extern "C" {
    fn setiopolicy_np(kind: c_int, scope: c_int, policy: c_int) -> c_int;
    fn csops(pid: libc::pid_t, op: u32, to: *mut c_void, size: usize) -> c_int;
}

fn cstr(p: &Path) -> Option<CString> { CString::new(p.as_os_str().as_bytes()).ok() }

pub fn never_download() -> bool {
    unsafe { setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_PROCESS, IOPOL_MATERIALIZE_DATALESS_FILES_OFF) == 0 }
}

/// The file has a name and a size here, but its contents are only in the cloud.
pub fn dataless(md: &std::fs::Metadata) -> bool { md.st_flags() & SF_DATALESS != 0 }

/// Locked in Finder, or protected by macOS itself.
pub fn locked(md: &std::fs::Metadata) -> bool {
    md.st_flags() & (UF_IMMUTABLE | UF_APPEND | UF_DATAVAULT | SF_IMMUTABLE | SF_APPEND | SF_RESTRICTED | SF_NOUNLINK) != 0
}

/// Names of the extended attributes of the path itself, not of what a symlink points at.
pub fn xattrs(p: &Path) -> Option<Vec<String>> {
    let c = cstr(p)?;
    for _ in 0..4 {
        let n = unsafe { libc::listxattr(c.as_ptr(), std::ptr::null_mut(), 0, libc::XATTR_NOFOLLOW) };
        if n < 0 { return None; }
        if n == 0 { return Some(vec![]); }
        let mut b = vec![0u8; n as usize + 256];
        let n = unsafe { libc::listxattr(c.as_ptr(), b.as_mut_ptr() as *mut c_char, b.len(), libc::XATTR_NOFOLLOW) };
        if n >= 0 {
            b.truncate(n as usize);
            return Some(b.split(|x| *x == 0).filter(|x| !x.is_empty()).map(|x| String::from_utf8_lossy(x).into_owned()).collect());
        }
        // the list grew between the two calls
        if std::io::Error::last_os_error().raw_os_error() != Some(libc::ERANGE) { return None; }
    }
    None
}

/// Finder's "this folder is one document" bit.
pub fn bundle_bit(p: &Path) -> bool {
    let Some(c) = cstr(p) else { return false };
    let mut b = [0u8; 32];
    let n = unsafe { libc::getxattr(c.as_ptr(), c"com.apple.FinderInfo".as_ptr(), b.as_mut_ptr() as *mut c_void, b.len(), 0, libc::XATTR_NOFOLLOW) };
    n >= 10 && u16::from_be_bytes([b[8], b[9]]) & 0x2000 != 0
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFURLIsPackageKey: *const c_void;
    fn CFURLCreateFromFileSystemRepresentation(alloc: *const c_void, path: *const u8, len: isize, is_dir: u8) -> *const c_void;
    fn CFURLCopyResourcePropertyForKey(url: *const c_void, key: *const c_void, value: *mut *const c_void, error: *mut *const c_void) -> u8;
    fn CFGetTypeID(v: *const c_void) -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(v: *const c_void) -> u8;
    fn CFRelease(v: *const c_void);
}

/// Would Finder show this folder as one document?
pub fn is_package(dir: &Path) -> Option<bool> {
    let b = dir.as_os_str().as_bytes();
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), b.as_ptr(), b.len() as isize, 1);
        if url.is_null() { return None; }
        let mut v: *const c_void = std::ptr::null();
        let ok = CFURLCopyResourcePropertyForKey(url, kCFURLIsPackageKey, &mut v, std::ptr::null_mut());
        CFRelease(url);
        if v.is_null() { return None; }
        let r = (ok != 0 && CFGetTypeID(v) == CFBooleanGetTypeID()).then(|| CFBooleanGetValue(v) != 0);
        CFRelease(v);
        r
    }
}

/// Every mounted volume.
pub fn mounts() -> Option<Vec<PathBuf>> { Some(disks()?.into_iter().map(|d| d.at).collect()) }

/// Something that is mounted: where it is, and what it is.
#[derive(Clone, Debug)]
pub struct Disk { pub at: PathBuf, pub from: String, /// Not on a server
    pub local: bool, pub read_only: bool }

pub fn disks() -> Option<Vec<Disk>> {
    let n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if n <= 0 { return None; }
    let mut v: Vec<libc::statfs> = Vec::with_capacity(n as usize + 16);
    let size = v.capacity() * std::mem::size_of::<libc::statfs>();
    let n = unsafe { libc::getfsstat(v.as_mut_ptr(), size as c_int, libc::MNT_NOWAIT) };
    if n <= 0 || n as usize > v.capacity() { return None; }
    unsafe { v.set_len(n as usize) };
    let all: Vec<Disk> = v.iter().map(|m| Disk {
        at: PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(m.f_mntonname.as_ptr()) }.to_bytes())),
        from: unsafe { CStr::from_ptr(m.f_mntfromname.as_ptr()) }.to_string_lossy().into_owned(),
        local: m.f_flags & libc::MNT_LOCAL as u32 != 0, read_only: m.f_flags & libc::MNT_RDONLY as u32 != 0,
    }).collect();
    // the startup disk is always there, so a list without it is not the whole list
    all.iter().any(|m| m.at == Path::new("/")).then_some(all)
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGWindowOwnerPID: *const c_void;
    static kCGWindowLayer: *const c_void;
    static kCGWindowBounds: *const c_void;
    fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> *const c_void;
    fn CGRectMakeWithDictionaryRepresentation(d: *const c_void, r: *mut [f64; 4]) -> bool;
    fn CFArrayGetCount(a: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(a: *const c_void, i: isize) -> *const c_void;
    fn CFDictionaryGetValue(d: *const c_void, k: *const c_void) -> *const c_void;
    fn CFNumberGetValue(n: *const c_void, kind: isize, to: *mut c_void) -> u8;
}
// CoreGraphics/CGWindow.h, CoreFoundation/CFNumber.h
const ON_SCREEN_ONLY: u32 = 1;
const NO_DESKTOP: u32 = 1 << 4;
const SINT32: isize = 3;

/// The programs that show a window right now. An icon in the menu bar is not one, and neither is a speck that nobody sees.
pub fn windows() -> Option<std::collections::HashSet<i32>> {
    unsafe {
        let list = CGWindowListCopyWindowInfo(ON_SCREEN_ONLY | NO_DESKTOP, 0);
        if list.is_null() { return None; }
        let number = |d, k| { let v = CFDictionaryGetValue(d, k); let mut n = 0i32; (!v.is_null() && CFNumberGetValue(v, SINT32, &mut n as *mut i32 as *mut c_void) != 0).then_some(n) };
        let mut s = std::collections::HashSet::new();
        for i in 0..CFArrayGetCount(list) {
            let d = CFArrayGetValueAtIndex(list, i);
            let (Some(pid), Some(layer)) = (number(d, kCGWindowOwnerPID), number(d, kCGWindowLayer)) else { continue };
            let (b, mut r) = (CFDictionaryGetValue(d, kCGWindowBounds), [0f64; 4]);
            let big = b.is_null() || !CGRectMakeWithDictionaryRepresentation(b, &mut r) || r[2] >= 30.0 && r[3] >= 30.0;
            // plain windows are 0, panels that float 3, questions 8. The Dock begins at 20 and the menu bar at 24
            if big && (0..20).contains(&layer) { s.insert(pid); }
        }
        CFRelease(list);
        Some(s)
    }
}

pub struct Process { pub pid: i32, pub exe: PathBuf }

/// Every process whose program macOS tells us.
pub fn processes() -> Option<Vec<Process>> {
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 { return None; }
    let mut pids = vec![0i32; n as usize + 256];
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr() as *mut c_void, (pids.len() * 4) as c_int) };
    if n <= 0 { return None; }
    pids.truncate(n as usize);
    let mut buf = vec![0u8; 4096];
    let v: Vec<Process> = pids.into_iter().filter(|p| *p > 0).filter_map(|pid| {
        let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) };
        (n > 0).then(|| Process { pid, exe: PathBuf::from(OsStr::from_bytes(&buf[..n as usize])) })
    }).collect();
    // we are running, so a list without us is not the whole list
    let me = std::process::id() as i32;
    v.iter().any(|p| p.pid == me).then_some(v)
}

fn fds(pid: i32) -> Option<Vec<libc::proc_fdinfo>> {
    let one = std::mem::size_of::<libc::proc_fdinfo>();
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if n <= 0 { return None; }
    let mut v: Vec<libc::proc_fdinfo> = Vec::with_capacity(n as usize / one + 32);
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, v.as_mut_ptr() as *mut c_void, (v.capacity() * one) as c_int) };
    if n <= 0 { return None; }
    unsafe { v.set_len((n as usize / one).min(v.capacity())) };
    Some(v)
}

fn node_path(n: &libc::vnode_info_path) -> Option<PathBuf> {
    let c = unsafe { CStr::from_bytes_until_nul(std::slice::from_raw_parts(n.vip_path.as_ptr() as *const u8, 1024)) }.ok()?;
    (!c.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(c.to_bytes())))
}

/// `p` with every name as the disk has it, when it is only written in other letters.
pub fn spelled(p: &Path) -> PathBuf {
    if std::fs::symlink_metadata(p).map_or(true, |m| m.is_symlink()) { return p.into(); }
    std::fs::canonicalize(p).ok().filter(|c| c.to_string_lossy().to_lowercase() == p.to_string_lossy().to_lowercase()).unwrap_or_else(|| p.into())
}

/// The program behind a process.
pub fn program(pid: i32) -> Option<PathBuf> {
    let mut buf = vec![0u8; 4096];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) };
    (n > 0).then(|| PathBuf::from(OsStr::from_bytes(&buf[..n as usize])))
}

/// The user a process runs as.
pub fn owner(pid: i32) -> Option<u32> {
    let mut i: ShortInfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<ShortInfo>() as c_int;
    (unsafe { libc::proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, &mut i as *mut _ as *mut c_void, size) } == size).then_some(i.uid)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How { /// It is the program that runs
    Runs, /// Its working folder
    Dir, Read, Write }
/// A file or folder that a program uses.
#[derive(Clone, Debug)]
pub struct Use { pub path: PathBuf, pub exe: Arc<Path>, pub how: How }

/// Files and folders that your other running programs have open or work in. Programs of the system and of other users
/// do not show theirs, and are left out.
pub fn open_paths() -> Option<Vec<Use>> {
    let me = std::process::id() as i32;
    // reading our own list must work, or an empty answer for the others would mean nothing
    fds(me)?;
    let mut v = vec![];
    for p in processes()?.iter().filter(|p| p.pid != me) {
        let exe: Arc<Path> = Arc::from(p.exe.as_path());
        for f in fds(p.pid).unwrap_or_default().iter().filter(|f| f.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32) {
            let mut i: FdPath = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of::<FdPath>() as c_int;
            if unsafe { libc::proc_pidfdinfo(p.pid, f.proc_fd, PROC_PIDFDVNODEPATHINFO, &mut i as *mut _ as *mut c_void, size) } == size {
                // the first half of the first number is `fi_openflags`
                let how = if i.file[0] as u32 & FWRITE != 0 { How::Write } else { How::Read };
                v.extend(node_path(&i.node).map(|path| Use { path, exe: exe.clone(), how }));
            }
        }
        let mut i: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as c_int;
        if unsafe { libc::proc_pidinfo(p.pid, libc::PROC_PIDVNODEPATHINFO, 0, &mut i as *mut _ as *mut c_void, size) } == size { v.extend(node_path(&i.pvi_cdir).map(|path| Use { path, exe: exe.clone(), how: How::Dir })); }
        v.push(Use { path: p.exe.clone(), exe, how: How::Runs });
    }
    Some(v)
}

/// What identifies the program that runs now, from its signature: 40 hexadecimal digits. macOS keeps it for as long as
/// the program runs, whatever happens to the file.
pub fn code_hash() -> Option<String> {
    let mut h = [0u8; 20];
    let ok = unsafe { csops(libc::getpid(), CS_OPS_CDHASH, h.as_mut_ptr() as *mut c_void, h.len()) } == 0;
    (ok && h != [0; 20]).then(|| h.iter().map(|b| format!("{b:02x}")).collect())
}

/// Rename that fails when something already stands at `to`. For an administrator it also fails when a link is on the
/// way, because someone else could have put it there.
pub fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> { rename_with(from, to, unsafe { libc::geteuid() } == 0) }
fn rename_with(from: &Path, to: &Path, no_links: bool) -> std::io::Result<()> {
    let (Some(a), Some(b)) = (cstr(from), cstr(to)) else { return Err(std::io::ErrorKind::InvalidInput.into()) };
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL | if no_links { RENAME_NOFOLLOW_ANY } else { 0 }) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// `create_dir_all` that never goes through a link, not even one that appears in the meantime.
pub fn make_dirs(p: &Path) -> std::io::Result<()> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let own = |fd: i32| if fd < 0 { Err(std::io::Error::last_os_error()) } else { Ok(unsafe { OwnedFd::from_raw_fd(fd) }) };
    let mut at = own(unsafe { libc::open(c"/".as_ptr(), flags) })?;
    for c in p.components() {
        let n = match c { std::path::Component::RootDir => continue, std::path::Component::Normal(n) => cstr(Path::new(n)).ok_or(std::io::ErrorKind::InvalidInput)?, _ => return Err(std::io::ErrorKind::InvalidInput.into()) };
        let open = || own(unsafe { libc::openat(at.as_raw_fd(), n.as_ptr(), flags) });
        at = match open() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => { if unsafe { libc::mkdirat(at.as_raw_fd(), n.as_ptr(), 0o755) } != 0 { return Err(std::io::Error::last_os_error()); } open()? }
            r => r?,
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nothing_goes_through_a_link() {
        let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("docmac-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("real")).unwrap();
        std::fs::write(d.join("real/x"), "x").unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("link")).unwrap();
        assert!(rename_with(&d.join("link/x"), &d.join("y"), true).is_err() && rename_with(&d.join("real/x"), &d.join("link/y"), true).is_err() && d.join("real/x").exists());
        rename_with(&d.join("real/x"), &d.join("y"), true).unwrap();
        assert!(make_dirs(&d.join("link/a/b")).is_err() && make_dirs(&d.join("y/a")).is_err() && std::fs::read_dir(d.join("real")).unwrap().count() == 0);
        make_dirs(&d.join("real/a/b")).unwrap();
        make_dirs(&d.join("real/a/b")).unwrap();
        // the link itself can move
        rename_with(&d.join("link"), &d.join("real/a/link"), true).unwrap();
        assert!(d.join("real/a/b").is_dir());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
