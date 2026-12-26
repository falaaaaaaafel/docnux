//! What DocMac may offer. Everything not listed here is not offered, and most of what is goes to Quarantine first.
//!
//! `.known()` marks the short list that may be deleted right away: caches that the app or tool named in `.procs()` makes
//! again by itself. It only happens while that app is closed (see `clean`). `.manual()` is never picked for the user,
//! `.view()` is only shown, and `.locked()` needs Full Disk Access.
use super::plist;
use super::{broken, disks, models, system, traces};
use crate::catalog::{rule, subdirs, Cat::*, Filter, Rule, Scope::{System, User}, Source};
use crate::paths::{cache, home};
use crate::scan::GuardMode;
use std::path::{Path, PathBuf};

/// Apple's own caches without `com.apple.` in front. macOS looks after these.
const APPLE: &[&str] = &["CloudKit", "FamilyCircle", "GeoServices", "GameKit", "PassKit", "Metadata", "SiriTTS", "TrustedPeers", "ACMigration", "Animoji", "askpermissiond", "familycircled", "icloudmailagent", "knowledge-agent", "Maps", "ap.adprivacyd.trial"];

pub(super) fn apple(name: &str) -> bool { name.starts_with("com.apple.") || name.starts_with("group.com.apple.") || APPLE.contains(&name) }

/// What macOS and its own apps made in `base`.
fn of_macos(base: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(base).into_iter().flatten().flatten().filter(|e| apple(&e.file_name().to_string_lossy())).map(|e| e.path()).collect()
}

/// Folders in `base` that no part of macOS made.
fn others(base: &Path, tail: &str) -> Vec<PathBuf> {
    subdirs(base.to_path_buf(), "").into_iter().filter(|p| !p.file_name().is_some_and(|n| apple(&n.to_string_lossy()))).map(|p| p.join(tail)).filter(|p| p.is_dir()).collect()
}

pub fn build() -> Vec<Rule> {
    let h = home();
    let l = h.join("Library");
    let c = cache();
    let sup = l.join("Application Support");
    let dev = l.join("Developer");
    let full = super::access::full_disk();
    let mut r: Vec<Rule> = vec![];

    // ---------- System ----------
    r.push(rule("trash", "Trash", "Files you deleted that still take up space.", Trash, User, 0.55, 0.30).roots(vec![h.join(".Trash")]).locked());
    if disks::any() {
        r.push(rule("trash-disks", "Trash on other disks", "What you threw away on disks that are plugged in now. It is deleted for good, because Quarantine is only on this Mac.", Trash, User, 0.0, 0.5)
            .special(Source::Found { roots: vec![], find: disks::thrown_away, guard: GuardMode::Disk }).manual().locked());
    }
    r.push(rule("logs", "App logs", "What apps wrote down about their work, untouched for >7 days.", Logs, User, 0.7, 0.10)
        .roots(vec![l.join("Logs")]).age(7.0).exclude([of_macos(&l.join("Logs")), vec![l.join("Logs/DiagnosticReports"), l.join("Logs/CoreSimulator")]].concat()));
    r.push(rule("crash", "Crash reports", "Reports about apps that quit unexpectedly.", Crash, User, 0.7, 0.10).roots(vec![l.join("Logs/DiagnosticReports")]).age(7.0));
    // for the whole Mac. An administrator has to allow it, so none of it is ever picked for you
    let whole = |id: &str, name: &str, desc: &str, cat, find: fn() -> Vec<PathBuf>| rule(id, name, desc, cat, System, 0.6, 0.2).special(Source::Found { roots: vec![], find, guard: GuardMode::System }).manual();
    r.push(whole("sys-cache", "System caches", "What apps keep for everyone who uses this Mac, untouched for >7 days.", Cache, system::caches));
    r.push(whole("sys-logs", "System logs", "What apps wrote down for the whole Mac, and logs that macOS already put aside, untouched for >7 days.", Logs, system::logs));
    r.push(whole("sys-crash", "System reports", "Reports about programs that stopped or got stuck, older than 7 days.", Crash, system::reports));
    r.push(whole("sys-broken", "Broken system services", "They start with the Mac, but their program is gone.", Cache, system::services));
    r.push(rule("broken-login", "Broken login items", "They start when you log in, but their program is gone.", Cache, User, 0.3, 0.1)
        .special(Source::Found { roots: vec![super::service::own()], find: broken::agents, guard: GuardMode::Child }).age(1.0));
    r.push(rule("broken-prefs", "Broken settings files", "Empty or damaged, so macOS cannot read them any more.", Cache, User, 0.3, 0.1).manual()
        .special(Source::Found { roots: vec![l.join("Preferences")], find: broken::prefs, guard: GuardMode::Child }).age(1.0));
    r.push(rule("ios-update", "iPhone and iPad updates", "Update files that were downloaded for a device.", Packages, User, 0.85, 0.05)
        .roots(["iPhone", "iPad", "iPod"].iter().map(|d| l.join(format!("iTunes/{d} Software Updates"))).collect()).filter(Filter::Ext(&[".ipsw"])));
    r.push(rule("brew", "Homebrew downloads", "Installers and packages that Homebrew already used.", Packages, User, 0.92, 0.0)
        .roots(vec![c.join("Homebrew/downloads"), c.join("Homebrew/Cask"), c.join("Homebrew/bootsnap")]).procs(&["brew", "ruby"]).known());

    // only shown: deleting these by hand can lose them on other devices too, or break a backup
    r.push(rule("ios-backup", "iPhone and iPad backups", "DocMac only shows these. Delete one in Finder: pick the device, then Manage Backups.", Personal, User, 0.0, 1.0)
        .roots(vec![sup.join("MobileSync/Backup")]).view().locked());
    r.push(rule("messages", "Attachments in Messages", "DocMac only shows these. Delete them in Messages, so your conversations stay in order.", Personal, User, 0.0, 1.0)
        .roots(vec![l.join("Messages/Attachments")]).depth(4).view().locked());
    r.push(rule("mail-downloads", "Mail attachments you opened", "Copies that Mail made when you opened an attachment. The message keeps its own.", Personal, User, 0.3, 0.6)
        .roots(vec![l.join("Containers/com.apple.mail/Data/Library/Mail Downloads")]).procs(&["com.apple.mail"]).manual().locked());

    // ---------- Apps ----------
    for (id, name, dir, procs) in ELECTRON {
        r.push(rule(&format!("app-{id}"), &format!("{name} cache"), "Pages and code the app loads again when it needs them.", Cache, User, 0.95, 0.0)
            .roots(["Cache", "CachedData", "Code Cache", "GPUCache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache"].iter().map(|k| sup.join(dir).join(k)).collect()).procs(procs).known());
    }
    r.push(rule("adobe-media", "Adobe media cache", "Previews that Premiere Pro and After Effects make again.", Cache, User, 0.85, 0.05)
        .roots(["Media Cache", "Media Cache Files", "Peak Files"].iter().map(|k| sup.join("Adobe/Common").join(k)).collect()).procs(&["com.adobe.*", "adobe *"]).age(7.0));
    r.push(rule("saved-state", "Saved windows of closed apps", "Which windows an app had open, untouched for >30 days.", Privacy, User, 0.6, 0.25)
        .roots(vec![l.join("Saved Application State")]).age(30.0).exclude(of_macos(&l.join("Saved Application State"))));
    r.push(rule("container-cache", "Caches of App Store apps", "Caches of apps that macOS keeps apart, untouched for >7 days.", Cache, User, 0.6, 0.3)
        .roots(if full { [others(&l.join("Containers"), "Data/Library/Caches"), others(&l.join("Group Containers"), "Library/Caches")].concat() } else { vec![] }).age(7.0).locked());

    // ---------- Developer ----------
    r.push(rule("xcode-derived", "Xcode build data", "DerivedData: builds and indexes that Xcode makes again.", Dev, User, 0.95, 0.0)
        .roots(vec![dev.join("Xcode/DerivedData")]).procs(XCODE).known());
    r.push(rule("xcode-cache", "Xcode caches", "Documentation, previews and packages that Xcode loads again.", Dev, User, 0.93, 0.0)
        .roots(vec![c.join("com.apple.dt.Xcode"), c.join("org.swift.swiftpm")]).procs(XCODE).known());
    r.push(rule("xcode-support", "Xcode device support", "Symbols of devices you connected. Xcode reads them from the device again.", Dev, User, 0.5, 0.35)
        .roots(["iOS", "watchOS", "tvOS", "visionOS", "xrOS"].iter().map(|o| dev.join(format!("Xcode/{o} DeviceSupport"))).collect()).procs(XCODE).manual());
    r.push(rule("xcode-archives", "Xcode archives", "Apps you archived, with the symbols that explain their crash reports. Nothing makes these again.", Dev, User, 0.0, 0.8)
        .roots(vec![dev.join("Xcode/Archives")]).filter(Filter::Ext(&[".xcarchive"])).depth(2).procs(XCODE).manual());
    r.push(rule("simulators", "Simulator devices", "Simulated devices with the apps and data inside them.", Dev, User, 0.1, 0.6)
        .roots(vec![dev.join("CoreSimulator/Devices")]).exclude(vec![dev.join("CoreSimulator/Devices/device_set.plist")])
        .procs(&["com.apple.dt.xcode", "xcodebuild", "com.apple.iphonesimulator", "simulator", "launchd_sim"]).manual());
    r.push(rule("cargo", "Cargo cache", "Registry cache & crate sources (re-downloaded when needed).", Dev, User, 0.8, 0.0)
        .roots(vec![h.join(".cargo/registry/cache"), h.join(".cargo/registry/src"), h.join(".cargo/git/checkouts")]).age(30.0).procs(&["cargo", "rustc", "rust-analyzer"]).known());
    r.push(rule("npm", "npm, Yarn and Bun cache", "JavaScript package cache.", Dev, User, 0.85, 0.0)
        .roots(vec![h.join(".npm/_cacache"), c.join("Yarn"), h.join(".yarn/cache"), h.join(".bun/install/cache")]).age(14.0).procs(&["node", "npm", "yarn", "bun"]).known());
    // projects can share their files with the pnpm store
    r.push(rule("pnpm", "pnpm store", "Packages that pnpm shares between your projects.", Dev, User, 0.7, 0.05).roots(vec![l.join("pnpm/store"), c.join("pnpm")]).age(14.0).procs(&["node", "pnpm"]));
    // pypoetry/virtualenvs next to these holds real environments, not a cache
    r.push(rule("pip", "pip & Python cache", "pip, poetry and uv wheel caches.", Dev, User, 0.9, 0.0)
        .roots(vec![c.join("pip"), c.join("pypoetry/cache"), c.join("pypoetry/artifacts"), h.join(".cache/uv")]).age(14.0).procs(&["python*", "pip*", "poetry", "uv", "uvx"]).known());
    // go keeps the inputs that fuzzing found, and ccache keeps your settings next to its cache
    r.push(rule("go", "Go cache", "Go build cache & modules.", Dev, User, 0.85, 0.0)
        .roots(vec![c.join("go-build"), h.join("go/pkg/mod/cache")]).age(14.0).exclude(vec![c.join("go-build/fuzz")]).procs(&["go", "gopls", "compile", "link"]).known());
    r.push(rule("jvm", "Gradle/Ivy cache", "JVM build cache.", Dev, User, 0.7, 0.0)
        .roots(vec![h.join(".gradle/caches"), h.join(".gradle/daemon"), h.join(".ivy2/cache")]).age(30.0).procs(&["java", "gradle", "com.google.android.studio"]).known());
    r.push(rule("maven", "Maven repository", "Downloaded and locally installed artifacts.", Dev, User, 0.5, 0.2).roots(vec![h.join(".m2/repository")]).age(30.0).procs(&["java", "mvn"]));
    r.push(rule("pods", "CocoaPods and Carthage cache", "Libraries that are downloaded again when needed.", Dev, User, 0.85, 0.0)
        .roots(vec![c.join("CocoaPods"), c.join("org.carthage.CarthageKit")]).age(14.0).procs(&["pod", "ruby", "carthage"]).known());
    r.push(rule("ccache", "ccache / sccache", "C/C++/Rust compilation cache.", Dev, User, 0.9, 0.0)
        .roots(vec![c.join("ccache"), c.join("Mozilla.sccache"), h.join(".ccache")]).exclude(vec![c.join("ccache/ccache.conf"), h.join(".ccache/ccache.conf")]).age(14.0).procs(&["ccache", "sccache", "clang", "clang++", "rustc"]).known());
    // LocalHistory next to the caches is a history of your own edits
    let ide = [subdirs(c.join("JetBrains"), ""), subdirs(c.join("Google"), "").into_iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("AndroidStudio"))).collect()].concat();
    r.push(rule("jetbrains", "JetBrains and Android Studio cache", "IDE indexes & caches. The local history of your files stays.", Dev, User, 0.8, 0.05)
        .exclude(ide.iter().map(|p| p.join("LocalHistory")).collect()).roots(ide).age(7.0)
        .procs(&["com.jetbrains.*", "com.google.android.studio*", "idea", "pycharm", "clion", "webstorm", "rustrover", "goland", "phpstorm", "rider", "rubymine", "datagrip", "studio"]));
    // conversations, settings and projects of these tools are next to their logs, so only the logs are named
    r.push(rule("ai-logs", "Logs of AI tools", "What Claude Code, Codex and ChatGPT wrote down or loaded, untouched for >7 days. Your conversations stay.", Dev, User, 0.7, 0.2)
        .roots(vec![c.join("claude-cli-nodejs"), h.join(".claude/debug"), h.join(".codex/log"), c.join("com.openai.chat"), c.join("com.openai.codex")]).age(7.0).procs(&["claude", "codex", "com.openai.chat", "com.openai.codex", "chatgpt"]));
    let ai = |id: &str, name: &str| rule(id, name, "Models you downloaded. Getting them again takes a long download.", Dev, User, 0.3, 0.4).manual();
    r.push(ai("ai-hf", "AI models: Hugging Face").roots(vec![h.join(".cache/huggingface/hub")]).filter(Filter::Starts(&["models--", "datasets--", "spaces--"])));
    r.push(ai("ai-lmstudio", "AI models: LM Studio").roots(vec![h.join(".lmstudio/models"), h.join(".cache/lm-studio/models")]).depth(2).procs(&["ai.elementlabs.lmstudio", "lm studio", "lms"]));
    r.push(ai("ai-gpt4all", "AI models: GPT4All").roots(vec![sup.join("nomic.ai/GPT4All")]).filter(Filter::Ext(&[".gguf"])).procs(&["gpt4all", "io.gpt4all.gpt4all"]));
    r.push(ai("ai-jan", "AI models: Jan").roots(vec![sup.join("Jan/data/llamacpp/models"), sup.join("Jan/data/mlx/models")]).procs(&["jan", "jan.ai.app"]));
    r.push(rule("ai-ollama", "AI models: Ollama", "DocMac only shows these, because they share their files. Remove one in Terminal: ollama rm, then its name.", Dev, User, 0.3, 0.4)
        .special(Source::Found { roots: vec![], find: models::ollama, guard: GuardMode::None }).view());
    r.push(rule("artifacts", "Stale build artifacts", "node_modules, target, .venv from projects untouched for a long time.", Dev, User, 0.75, 0.0).special(Source::BuildArtifacts));

    // ---------- Browsers & Privacy ----------
    for (id, name, dir, procs) in BROWSERS {
        r.push(rule(id, &format!("{name} cache"), "Cached pages & media, re-downloaded when needed.", Browsers, User, 0.92, 0.12).roots(vec![c.join(dir)]).procs(procs).known());
    }
    r.push(rule("b-firefox", "Firefox cache", "Cached pages & media, re-downloaded when needed.", Browsers, User, 0.92, 0.12)
        .roots(subdirs(c.join("Firefox/Profiles"), "cache2")).procs(&["org.mozilla.firefox", "firefox"]).known());
    r.push(rule("b-safari", "Safari cache", "Cached pages & media, re-downloaded when needed.", Browsers, User, 0.85, 0.15)
        .roots(vec![l.join("Containers/com.apple.Safari/Data/Library/Caches"), c.join("com.apple.Safari")]).procs(&["com.apple.safari", "safari"]).locked());
    r.extend(traces::rules());
    r.push(rule("shellhist", "Shell & REPL history", "zsh/bash/python/less/psql history. Cannot be regenerated.", Privacy, User, 0.05, 0.90)
        .roots(vec![h.clone()]).filter(Filter::Names(&[".zsh_history", ".bash_history", ".python_history", ".lesshst", ".viminfo", ".wget-hsts", ".node_repl_history", ".psql_history", ".mysql_history", ".sqlite_history"])).manual());
    r.push(rule("fishhist", "fish history", "fish shell command history.", Privacy, User, 0.05, 0.90).roots(vec![h.join(".local/share/fish")]).filter(Filter::Names(&["fish_history"])).manual());

    // unknown apps put unknown things here, so it comes last, skips what the rules above own, and always goes through Quarantine
    let mut keep: Vec<PathBuf> = vec![c.join("pypoetry"), c.join("JetBrains"), c.join("Google")];
    for x in &r { if let Source::Children { roots, .. } = &x.src { keep.extend(roots.iter().filter(|p| p.starts_with(&c) && **p != c).cloned()); } }
    keep.extend(of_macos(&c));
    r.push(rule("user-cache", "Other app caches", "Contents of ~/Library/Caches not covered by other rules, untouched for >7 days.", Cache, User, 0.6, 0.3).roots(vec![c]).age(7.0).exclude(keep));

    // a locked folder does not even tell whether it exists, so those rules stay
    r.retain(|x| match &x.src { Source::Children { roots, .. } => (x.locked && !full) || roots.iter().any(|p| p.exists()), _ => true });
    r
}

pub(super) type Known = (&'static str, &'static str, &'static str, &'static [&'static str]);
const XCODE: &[&str] = &["com.apple.dt.xcode", "xcode", "xcodebuild", "xcbbuildservice", "swbbuildservice", "swift-build", "swift-package", "sourcekit-lsp"];
/// id, name, folder in Application Support, and the names the app runs under
const ELECTRON: &[Known] = &[
    ("claude", "Claude", "Claude", &["com.anthropic.claudefordesktop", "claude"]),
    ("vscode", "Visual Studio Code", "Code", &["com.microsoft.vscode", "visual studio code"]), ("vscodium", "VSCodium", "VSCodium", &["com.vscodium", "vscodium"]),
    ("cursor", "Cursor", "Cursor", &["com.todesktop.230313mzl4w4u92", "cursor"]), ("slack", "Slack", "Slack", &["com.tinyspeck.slackmacgap", "slack"]),
    ("discord", "Discord", "discord", &["com.hnc.discord", "discord"]), ("obsidian", "Obsidian", "obsidian", &["md.obsidian", "obsidian"]),
    ("signal", "Signal", "Signal", &["org.whispersystems.signal-desktop", "signal"]), ("element", "Element", "Element", &["im.riot.app", "element"]),
    ("notion", "Notion", "Notion", &["notion.id", "notion"]), ("figma", "Figma", "Figma", &["com.figma.desktop", "figma"]),
    ("postman", "Postman", "Postman", &["com.postmanlabs.mac", "postman"]), ("github", "GitHub Desktop", "GitHub Desktop", &["com.github.githubclient", "github desktop"]),
];
/// id, name, folder in Caches, and the names the browser runs under
const BROWSERS: &[Known] = &[
    ("b-chrome", "Google Chrome", "Google/Chrome", &["com.google.chrome", "google chrome"]), ("b-chromium", "Chromium", "Chromium", &["org.chromium.chromium", "chromium"]),
    ("b-brave", "Brave", "BraveSoftware/Brave-Browser", &["com.brave.browser", "brave browser"]), ("b-edge", "Microsoft Edge", "Microsoft Edge", &["com.microsoft.edgemac", "microsoft edge"]),
    ("b-vivaldi", "Vivaldi", "Vivaldi", &["com.vivaldi.vivaldi", "vivaldi"]), ("b-opera", "Opera", "com.operasoftware.Opera", &["com.operasoftware.opera", "opera"]),
    ("b-arc", "Arc", "Arc", &["company.thebrowser.browser", "arc"]),
];

/// A name people recognise, for folders that carry a code instead of one.
pub fn title(rule: &str, p: &Path) -> Option<String> {
    let text = |d: &plist::Dictionary, k: &str| d.get(k).and_then(|v| v.as_string()).map(String::from);
    match rule {
        "simulators" => {
            let d = plist(&p.join("device.plist"))?;
            let os = text(&d, "runtime").and_then(|r| r.rsplit('.').next().map(|x| x.replacen('-', " ", 1).replace('-', "."))).unwrap_or_default();
            Some(format!("{} ({os})", text(&d, "name")?))
        }
        "ios-backup" => {
            let d = plist(&p.join("Info.plist"))?;
            Some(match text(&d, "Product Version") { Some(v) => format!("{} (iOS {v})", text(&d, "Device Name")?), None => text(&d, "Device Name")? })
        }
        "ai-ollama" => models::name(p),
        // models--org--name
        "ai-hf" => { let n = p.file_name()?.to_str()?; let (kind, name) = n.split_once("--")?; Some(if kind == "models" { name.replace("--", "/") } else { format!("{} ({kind})", name.replace("--", "/")) }) }
        "ai-lmstudio" => Some(format!("{}/{}", p.parent()?.file_name()?.to_str()?, p.file_name()?.to_str()?)),
        "xcode-archives" => text(&plist(&p.join("Info.plist"))?, "Name"),
        _ => None,
    }
}

/// The size of something whose own file only says where the rest is.
pub fn bytes(rule: &str, p: &Path) -> Option<u64> { if rule == "ai-ollama" { models::bytes(p) } else { None } }
