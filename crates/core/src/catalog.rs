//! The rule catalog: what Docnux knows how to clean, adapted to the host distro.
use crate::distro::Distro;
#[cfg(not(target_os = "macos"))]
use crate::paths::{cache, config, data, home};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cat { Cache, Logs, Temp, Packages, Trash, Crash, Containers, Dev, Browsers, Privacy, Personal }

impl Cat {
    pub fn label(self) -> &'static str {
        match self {
            Cat::Cache => "App caches", Cat::Logs => "Logs", Cat::Temp => "Temporary files",
            Cat::Packages => "Packages", Cat::Trash => "Trash", Cat::Crash => "Crash dumps",
            Cat::Containers => "Containers", Cat::Dev => "Developer", Cat::Browsers => "Browsers",
            Cat::Privacy => "Privacy", Cat::Personal => "Your data",
        }
    }
    /// 0 System, 1 Apps, 2 Developer, 3 Privacy
    pub fn group(self) -> u8 {
        match self {
            Cat::Logs | Cat::Temp | Cat::Packages | Cat::Trash | Cat::Crash | Cat::Personal => 0,
            Cat::Cache => 1,
            Cat::Containers | Cat::Dev => 2,
            Cat::Browsers | Cat::Privacy => 3,
        }
    }
    pub fn color(self) -> u8 { self as u8 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope { User, System }

#[derive(Clone, Debug)]
pub enum Filter { All, Rotated, Ext(&'static [&'static str]), Names(&'static [&'static str]), Starts(&'static [&'static str]) }

impl Filter {
    pub fn matches(&self, name: &str) -> bool {
        match self {
            Filter::All => true,
            Filter::Names(n) => n.contains(&name),
            Filter::Starts(s) => s.iter().any(|x| name.starts_with(x)),
            Filter::Ext(e) => e.iter().any(|x| name.ends_with(x)),
            Filter::Rotated => {
                [".gz", ".xz", ".bz2", ".zst", ".old"].iter().any(|e| name.ends_with(e))
                    || name.rsplit_once('.').map_or(false, |(_, x)| !x.is_empty() && x.len() <= 3 && x.bytes().all(|b| b.is_ascii_digit()))
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum Source {
    Children { roots: Vec<PathBuf>, filter: Filter, own_only: bool, depth: u8, exclude: Vec<PathBuf> },
    Orphans, OldKernels, Journal, Docker, FlatpakUnused, SnapOld, BuildArtifacts,
    /// What `find` returns, all of it directly in one of `roots`.
    #[cfg(target_os = "macos")]
    Found { roots: Vec<PathBuf>, find: fn() -> Vec<PathBuf>, guard: crate::scan::GuardMode },
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub id: String, pub name: String, pub desc: String,
    pub cat: Cat, pub scope: Scope,
    pub regen: f32, pub sens: f32, pub min_age_days: f32,
    pub procs: Vec<&'static str>,
    pub src: Source,
    /// Safe items may be deleted right away. On macOS only the rules marked `.known()` have this.
    pub direct: bool,
    /// Never picked for the user.
    pub manual: bool,
    /// Only shown, never removed.
    pub view: bool,
    /// Needs Full Disk Access on macOS.
    pub locked: bool,
}

pub(crate) fn rule(id: &str, name: &str, desc: &str, cat: Cat, scope: Scope, regen: f32, sens: f32) -> Rule {
    Rule { id: id.into(), name: name.into(), desc: desc.into(), cat, scope, regen, sens, min_age_days: 0.0, procs: vec![],
           direct: cfg!(not(target_os = "macos")), manual: false, view: false, locked: false,
           src: Source::Children { roots: vec![], filter: Filter::All, own_only: false, depth: 1, exclude: vec![] } }
}
impl Rule {
    pub(crate) fn roots(mut self, r: Vec<PathBuf>) -> Self { if let Source::Children { roots, .. } = &mut self.src { *roots = r; } self }
    pub(crate) fn filter(mut self, f: Filter) -> Self { if let Source::Children { filter, .. } = &mut self.src { *filter = f; } self }
    pub(crate) fn depth(mut self, d: u8) -> Self { if let Source::Children { depth, .. } = &mut self.src { *depth = d; } self }
    #[cfg(not(target_os = "macos"))]
    fn own(mut self) -> Self { if let Source::Children { own_only, .. } = &mut self.src { *own_only = true; } self }
    pub(crate) fn age(mut self, d: f32) -> Self { self.min_age_days = d; self }
    pub(crate) fn procs(mut self, p: &[&'static str]) -> Self { self.procs = p.to_vec(); self }
    pub(crate) fn special(mut self, s: Source) -> Self { self.src = s; self }
}
#[cfg(target_os = "macos")]
impl Rule {
    pub(crate) fn exclude(mut self, x: Vec<PathBuf>) -> Self { if let Source::Children { exclude, .. } = &mut self.src { *exclude = x; } self }
    pub(crate) fn known(mut self) -> Self { self.direct = true; self }
    pub(crate) fn manual(mut self) -> Self { self.manual = true; self }
    pub(crate) fn view(mut self) -> Self { self.view = true; self.manual = true; self }
    pub(crate) fn locked(mut self) -> Self { self.locked = true; self }
}

pub(crate) fn subdirs(base: PathBuf, tail: &str) -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten() {
            let p = if tail.is_empty() { e.path() } else { e.path().join(tail) };
            if p.is_dir() { v.push(p); }
        }
    }
    v
}

#[cfg(target_os = "macos")]
pub fn build(_: &Distro) -> Vec<Rule> { crate::mac::rules::build() }

#[cfg(not(target_os = "macos"))]
pub fn build(d: &Distro) -> Vec<Rule> {
    let h = home();
    let c = cache();
    let dt = data();
    let cf = config();
    let p = |s: &str| PathBuf::from(s);
    let mut r: Vec<Rule> = vec![];
    use Cat::*; use Scope::*;

    // ---------- System ----------
    r.push(rule("trash", "Trash", "Files you deleted that still take up space.", Trash, User, 0.55, 0.30)
        .roots(vec![dt.join("Trash/files"), dt.join("Trash/info"), dt.join("Trash/expunged")]));
    r.push(rule("thumbs", "Thumbnails", "Image previews that are regenerated automatically.", Cache, User, 0.97, 0.0)
        .roots(vec![c.join("thumbnails"), h.join(".thumbnails")]));
    r.push(rule("xsession", "User session logs", "Old X/Wayland session logs.", Logs, User, 0.9, 0.05)
        .roots(vec![h.clone()]).filter(Filter::Names(&[".xsession-errors", ".xsession-errors.old", ".wayland-errors"])));
    r.push(rule("xorglog", "User Xorg logs", "Per-user X server logs.", Logs, User, 0.9, 0.0)
        .roots(vec![dt.join("xorg")]).age(2.0));
    r.push(rule("tmp", "Temporary files (/tmp)", "Your files untouched for >10 days and not open anywhere.", Temp, User, 0.85, 0.10)
        .roots(vec![p("/tmp")]).own().age(10.0));
    r.push(rule("vartmp", "Temporary files (/var/tmp)", "System temp files untouched for >30 days.", Temp, System, 0.8, 0.10)
        .roots(vec![p("/var/tmp")]).age(30.0));
    r.push(rule("varlog", "Old system logs", "Rotated logs (.gz, .1, .old) in /var/log.", Logs, System, 0.9, 0.05)
        .roots(vec![p("/var/log")]).filter(Filter::Rotated).depth(3).age(1.0));
    if d.journald {
        r.push(rule("journal", "systemd journal", "Trim the system journal down to 200 MB.", Logs, System, 0.9, 0.05).special(Source::Journal));
    }
    r.push(rule("coredump", "Crash dumps", "Core dumps & crash reports.", Crash, System, 0.95, 0.10)
        .roots(vec![p("/var/lib/systemd/coredump"), p("/var/crash")]));
    r.push(rule("usercrash", "User crash reports", "Desktop app crash reports.", Crash, User, 0.95, 0.10)
        .roots(vec![dt.join("sentry"), dt.join("abrt"), c.join("drkonqi")]));

    // package caches
    r.push(rule("pkg-pacman", "pacman package cache", "Installed .pkg.tar packages (>30 days old).", Packages, System, 0.8, 0.0)
        .roots(vec![p("/var/cache/pacman/pkg")]).filter(Filter::Ext(&[".pkg.tar.zst", ".pkg.tar.xz", ".pkg.tar.gz", ".pkg.tar", ".part"])).age(30.0));
    r.push(rule("pkg-apt", "apt package cache", "Downloaded .deb files.", Packages, System, 0.9, 0.0)
        .roots(vec![p("/var/cache/apt/archives")]).filter(Filter::Ext(&[".deb"])));
    r.push(rule("pkg-dnf", "dnf/yum package cache", "Cached metadata & RPMs.", Packages, System, 0.9, 0.0)
        .roots(vec![p("/var/cache/dnf"), p("/var/cache/yum"), p("/var/cache/PackageKit")]));
    r.push(rule("pkg-zypper", "zypper package cache", "RPMs downloaded by zypper.", Packages, System, 0.9, 0.0)
        .roots(vec![p("/var/cache/zypp/packages")]));
    r.push(rule("pkg-apk", "apk package cache", "Alpine apk cache.", Packages, System, 0.9, 0.0).roots(vec![p("/var/cache/apk")]));
    r.push(rule("pkg-xbps", "xbps package cache", "Void xbps cache.", Packages, System, 0.9, 0.0).roots(vec![p("/var/cache/xbps")]));
    r.push(rule("aur", "AUR helper cache", "paru/yay build cache.", Packages, User, 0.85, 0.0)
        .roots(vec![c.join("paru/clone"), c.join("yay")]).age(14.0));
    r.push(rule("orphans", "Orphaned packages", "Dependencies that are no longer needed.", Packages, System, 0.35, 0.05).special(Source::Orphans));
    r.push(rule("oldkernels", "Old kernels", "Old kernel images other than the running one.", Packages, System, 0.3, 0.05).special(Source::OldKernels));
    if d.flatpak {
        r.push(rule("flatpak-unused", "Unused Flatpak runtimes", "Runtimes no app depends on.", Packages, System, 0.6, 0.0).special(Source::FlatpakUnused));
    }
    if d.snap {
        r.push(rule("snap-old", "Old Snap revisions", "Disabled snap revisions.", Packages, System, 0.6, 0.0).special(Source::SnapOld));
        r.push(rule("snap-cache", "snapd cache", "Cached snap downloads.", Packages, System, 0.95, 0.0).roots(vec![p("/var/lib/snapd/cache")]));
    }

    // ---------- Apps ----------
    r.push(rule("flatpak-cache", "Flatpak app caches", "Per-app Flatpak caches.", Cache, User, 0.9, 0.02)
        .roots(subdirs(h.join(".var/app"), "cache")));
    r.push(rule("snap-user", "Snap app caches", "Caches in ~/snap.", Cache, User, 0.85, 0.02)
        .roots(subdirs(h.join("snap"), "common/.cache")));
    r.push(rule("electron", "Electron & Chromium app caches", "GPU/Code caches in Electron apps.", Cache, User, 0.95, 0.0)
        .roots(["Code", "Slack", "discord", "Cursor", "VSCodium", "obsidian", "Signal", "Spotify", "Element"].iter()
            .flat_map(|n| ["Cache", "CachedData", "Code Cache", "GPUCache", "DawnCache"].iter().map(move |k| (n, k)))
            .map(|(n, k)| cf.join(n).join(k)).collect())
        .procs(&["code", "codium", "slack", "discord", "cursor", "spotify", "signal-desktop", "element-desktop", "obsidian", "electron"]));
    r.push(rule("ms-cache", "Mesa/GPU shader cache", "Shader caches rebuilt by the driver.", Cache, User, 0.9, 0.0)
        .roots(vec![c.join("mesa_shader_cache"), c.join("nvidia"), c.join("radv_builtin_shaders"), c.join("AMD")])
        .age(7.0));
    // unknown apps put unknown things here, so it is never pre-selected and goes through Quarantine
    let generic = rule("user-cache", "Other user caches", "Contents of ~/.cache not covered by other rules, untouched for >7 days.", Cache, User, 0.6, 0.3)
        .roots(vec![c.clone()]).age(7.0);
    // (exclusion list filled below)

    // ---------- Developer ----------
    r.push(rule("cargo", "Cargo cache", "Registry cache & crate sources (re-downloaded when needed).", Dev, User, 0.8, 0.0)
        .roots(vec![h.join(".cargo/registry/cache"), h.join(".cargo/registry/src"), h.join(".cargo/git/checkouts")]).age(30.0));
    r.push(rule("npm", "npm/yarn/pnpm cache", "JavaScript package cache.", Dev, User, 0.85, 0.0)
        .roots(vec![h.join(".npm/_cacache"), c.join("yarn"), c.join("pnpm"), dt.join("pnpm/store"), h.join(".yarn/cache")]).age(14.0));
    r.push(rule("pip", "pip & Python cache", "pip, poetry and uv wheel caches.", Dev, User, 0.9, 0.0)
        .roots(vec![c.join("pip"), c.join("pypoetry"), c.join("uv"), c.join("pre-commit")]).age(14.0));
    r.push(rule("go", "Go cache", "Go build cache & modules.", Dev, User, 0.85, 0.0)
        .roots(vec![c.join("go-build"), h.join("go/pkg/mod/cache")]).age(14.0));
    r.push(rule("jvm", "Gradle/Ivy cache", "JVM build cache.", Dev, User, 0.7, 0.0)
        .roots(vec![h.join(".gradle/caches"), h.join(".gradle/daemon"), h.join(".ivy2/cache")]).age(30.0));
    // may hold artifacts installed locally with `mvn install`, which no server can give back
    r.push(rule("maven", "Maven repository", "Downloaded and locally installed artifacts.", Dev, User, 0.5, 0.2)
        .roots(vec![h.join(".m2/repository")]).age(30.0));
    r.push(rule("jetbrains", "JetBrains cache", "IDE indexes & caches.", Dev, User, 0.85, 0.0)
        .roots(vec![c.join("JetBrains"), c.join("Google")]).age(7.0).procs(&["idea", "pycharm", "clion", "webstorm", "rustrover", "goland"]));
    r.push(rule("ccache", "ccache / sccache", "C/C++/Rust compilation cache.", Dev, User, 0.9, 0.0)
        .roots(vec![c.join("ccache"), c.join("sccache"), h.join(".ccache")]).age(14.0));
    r.push(rule("artifacts", "Stale build artifacts", "node_modules, target, .venv from projects untouched for a long time.", Dev, User, 0.75, 0.0)
        .special(Source::BuildArtifacts));
    if d.docker {
        r.push(rule("docker", "Docker (dangling)", "Dangling images and build cache. Containers and volumes are never touched.", Containers, System, 0.6, 0.1).special(Source::Docker));
    }
    r.push(rule("podman", "Podman/Buildah cache", "Temporary rootless container layers.", Containers, User, 0.8, 0.0)
        .roots(vec![c.join("containers"), c.join("buildah")]).age(14.0));

    // ---------- Browsers & Privacy ----------
    let br = |id: &str, name: &str, dir: &str, procs: &[&'static str]| {
        rule(id, name, "Cached pages & media, re-downloaded when needed.", Browsers, User, 0.92, 0.12)
            .roots(vec![c.join(dir)]).procs(procs)
    };
    r.push(br("b-chrome", "Google Chrome cache", "google-chrome", &["chrome", "google-chrome"]));
    r.push(br("b-chromium", "Chromium cache", "chromium", &["chromium"]));
    r.push(br("b-brave", "Brave cache", "BraveSoftware", &["brave"]));
    r.push(br("b-edge", "Microsoft Edge cache", "microsoft-edge", &["msedge"]));
    r.push(br("b-vivaldi", "Vivaldi cache", "vivaldi", &["vivaldi-bin", "vivaldi"]));
    r.push(br("b-opera", "Opera cache", "opera", &["opera"]));
    r.push(rule("b-firefox", "Firefox cache", "Per-profile Firefox cache2.", Browsers, User, 0.92, 0.12)
        .roots(subdirs(c.join("mozilla/firefox"), "cache2")).procs(&["firefox", "firefox-bin", "Isolated Web Co"]));
    r.push(rule("b-librewolf", "LibreWolf/Zen cache", "cache2 of Firefox-based browsers.", Browsers, User, 0.92, 0.12)
        .roots([subdirs(c.join("librewolf"), "cache2"), subdirs(c.join("zen"), "cache2")].concat()).procs(&["librewolf", "zen"]));
    r.push(rule("recent", "Recent files list", "History of recently opened documents.", Privacy, User, 0.6, 0.55)
        .roots(vec![dt.clone()]).filter(Filter::Names(&["recently-used.xbel"])));
    r.push(rule("recent-kde", "KDE recent documents", "KDE document history.", Privacy, User, 0.6, 0.55)
        .roots(vec![dt.join("RecentDocuments")]));
    r.push(rule("shellhist", "Shell & REPL history", "bash/zsh/python/less/psql history. Cannot be regenerated.", Privacy, User, 0.05, 0.90)
        .roots(vec![h.clone()]).filter(Filter::Names(&[".bash_history", ".zsh_history", ".python_history", ".lesshst", ".viminfo",
            ".wget-hsts", ".node_repl_history", ".psql_history", ".mysql_history", ".sqlite_history"])));
    r.push(rule("fishhist", "fish history", "fish shell command history.", Privacy, User, 0.05, 0.90)
        .roots(vec![dt.join("fish")]).filter(Filter::Names(&["fish_history"])));

    // generic cache last, excluding everything claimed by other rules
    let mut claimed: Vec<PathBuf> = vec![];
    for x in &r { if let Source::Children { roots, .. } = &x.src { claimed.extend(roots.iter().filter(|p| p.starts_with(&c) && **p != c).cloned()); } }
    let mut generic = generic;
    if let Source::Children { exclude, .. } = &mut generic.src { *exclude = claimed; }
    r.push(generic);

    // drop file-rules with no existing root (keeps scans and UI lean)
    r.retain(|x| match &x.src {
        Source::Children { roots, .. } => roots.iter().any(|p| p.exists()),
        _ => true,
    });
    r
}
