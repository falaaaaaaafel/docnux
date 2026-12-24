use rayon::prelude::*;
use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct Usage { pub bytes: u64, pub files: u64, pub newest: i64, pub oldest: i64 }

impl Default for Usage {
    fn default() -> Self { Usage { bytes: 0, files: 0, newest: 0, oldest: i64::MAX } }
}
impl Usage {
    pub fn merge(a: Usage, b: Usage) -> Usage {
        Usage { bytes: a.bytes + b.bytes, files: a.files + b.files, newest: a.newest.max(b.newest), oldest: a.oldest.min(b.oldest) }
    }
    pub fn leaf(md: &Metadata) -> Usage {
        // A file unpacked or downloaded today can carry a modification time from years ago. The change
        // time cannot be set by hand, so the later of the two tells when the file really arrived.
        let t = md.mtime().max(md.ctime());
        #[cfg(target_os = "macos")]
        let t = if demo() { md.mtime() } else { t };
        Usage { bytes: md.blocks() * 512, files: 1, newest: t, oldest: t }
    }
    /// Days since the newest modification (0 for empty).
    pub fn age_days(&self, now: i64) -> f32 {
        if self.files == 0 || self.newest == 0 { return 0.0; }
        ((now - self.newest).max(0) as f32) / 86400.0
    }
}

/// Is this the made-up home folder of `packaging/docmac/demo.sh`? Its files only look old, because nobody can set a change time.
#[cfg(target_os = "macos")]
fn demo() -> bool {
    static DEMO: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DEMO.get_or_init(|| crate::paths::home().join(".docmac-demo").exists())
}

/// Disk usage (allocated blocks) of a path; never follows symlinks, never crosses devices.
pub fn usage(path: &Path) -> Usage {
    match fs::symlink_metadata(path) {
        Ok(md) => usage_md(path, &md, md.dev()),
        Err(_) => Usage::default(),
    }
}

fn usage_md(path: &Path, md: &Metadata, dev: u64) -> Usage {
    if !md.is_dir() { return Usage::leaf(md); }
    let own = md.blocks() * 512;
    #[cfg(target_os = "macos")]
    if !crate::mac::access::may_enter(path) { return Usage { bytes: own, ..Usage::default() }; }
    let rd = match fs::read_dir(path) { Ok(r) => r, Err(_) => return Usage { bytes: own, ..Usage::default() } };
    let entries: Vec<_> = rd.flatten().collect();
    let mut u = entries
        .par_iter()
        .with_min_len(8)
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() && m.dev() != dev => Usage::default(),
            Ok(m) => usage_md(&e.path(), &m, dev),
            Err(_) => Usage::default(),
        })
        .reduce(Usage::default, Usage::merge);
    u.bytes += own;
    u
}

/// Visit every regular file below `root` (parallel). `skip_dir` prunes directories by name.
/// On macOS an app or a library counts as one file, and nothing that is kept in the cloud is visited.
pub fn for_each_file<F, S>(root: &Path, skip_dir: &S, f: &F)
where
    F: Fn(&Path, &Metadata) + Sync,
    S: Fn(&str) -> bool + Sync,
{
    #[cfg(target_os = "macos")]
    if !crate::mac::access::may_enter(root) || crate::mac::cloud::holds(root, &crate::mac::cloud::refresh()) { return; }
    if let Ok(md) = fs::symlink_metadata(root) { visit(root, &md, md.dev(), skip_dir, f); }
}

fn visit<F, S>(path: &Path, md: &Metadata, dev: u64, skip_dir: &S, f: &F)
where
    F: Fn(&Path, &Metadata) + Sync,
    S: Fn(&str) -> bool + Sync,
{
    if md.is_file() { f(path, md); return; }
    if !md.is_dir() { return; }
    let rd = match fs::read_dir(path) { Ok(r) => r, Err(_) => return };
    let entries: Vec<_> = rd.flatten().collect();
    #[cfg(target_os = "macos")]
    if path != crate::paths::home() && entries.iter().any(|e| crate::mac::cloud::sign(&e.file_name())) { return; }
    entries.par_iter().for_each(|e| {
        let Ok(m) = e.metadata() else { return };
        if m.is_dir() {
            if m.dev() != dev { return; }
            if skip_dir(&e.file_name().to_string_lossy()) { return; }
        }
        #[cfg(target_os = "macos")]
        match crate::mac::step(&e.path(), &m) {
            crate::mac::Step::Into => {}
            crate::mac::Step::Whole => { f(&e.path(), &m); return; }
            crate::mac::Step::Skip => return,
        }
        visit(&e.path(), &m, dev, skip_dir, f);
    });
}
