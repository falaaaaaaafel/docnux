//! New versions of apps that neither macOS nor Homebrew looks after. The makers of most apps publish a list for the
//! updater inside the app, and the App Store answers for its own apps. DocMac only asks; the app updates itself.
use crate::apps::{self, App};
use crate::feeds::{self, Host};
use crate::mac::{brew, plist};
use std::ffi::CStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub app: PathBuf, pub name: String, pub cask: Option<String>, pub from: String, pub to: String,
    /// Its page in the App Store.
    pub page: Option<u64>,
}
#[derive(Debug, Clone, Default)]
pub struct Answer {
    pub news: Vec<News>,
    /// Apps whose maker was asked.
    pub asked: usize,
    /// Apps that do not say where to ask, such as those that bring an updater of their own.
    pub silent: usize,
    /// Those that were asked without an answer.
    pub failed: Vec<String>,
}

enum Where { Store(String), Sparkle(String), Electron(String) }

const LIMIT: u64 = 8 << 20;
/// Get a page over https. Nothing goes along that says who asks: no settings of the user, no cookies, no name.
fn get(url: &str) -> Option<String> {
    if !url.starts_with("https://") || url.len() > 2000 || url.contains(|c: char| c.is_control() || c == ' ') { return None; }
    let mut c = Command::new("/usr/bin/curl")
        // -q first, or curl reads the settings of the user
        .args(["-q", "-sSfL", "--globoff", "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "5", "--connect-timeout", "6", "--max-time", "15", "--compressed", "--user-agent", "DocMac", "--url", url])
        .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
    let mut b = vec![];
    let read = c.stdout.take().map(|o| o.take(LIMIT + 1).read_to_end(&mut b));
    if b.len() as u64 > LIMIT { let _ = c.kill(); }
    let ok = c.wait().is_ok_and(|s| s.success());
    (ok && matches!(read, Some(Ok(_))) && b.len() as u64 <= LIMIT).then(|| String::from_utf8_lossy(&b).into_owned())
}

fn text(name: &CStr) -> String {
    let mut b = [0u8; 64];
    let mut n = b.len();
    let ok = unsafe { libc::sysctlbyname(name.as_ptr(), b.as_mut_ptr().cast(), &mut n, std::ptr::null_mut(), 0) } == 0;
    if ok { CStr::from_bytes_until_nul(&b).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { String::new() }
}
pub fn host() -> Host { Host { os: text(c"kern.osproductversion"), darwin: text(c"kern.osrelease"), arm: cfg!(target_arch = "aarch64") } }

/// Two letters for the App Store of a country, from "id_ID" or "en_ID@calendar=gregorian".
fn country(locale: &str) -> String {
    let c = locale.split('@').next().unwrap_or("").rsplit(['_', '-']).next().unwrap_or("").to_lowercase();
    if c.len() == 2 && c.bytes().all(|b| b.is_ascii_lowercase()) && locale.contains(['_', '-']) { c } else { "us".into() }
}

/// Where does this app get its news from? `None` when it does not say, or not over a safe connection.
fn source(app: &Path, bundle: &str) -> Option<Where> {
    if app.join("Contents/_MASReceipt/receipt").is_file() {
        return (!bundle.is_empty() && bundle.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))).then(|| Where::Store(bundle.into()));
    }
    if let Some(u) = plist(&app.join("Contents/Info.plist")).and_then(|i| i.get("SUFeedURL")?.as_string().map(|s| s.trim().to_string())).filter(|u| u.starts_with("https://")) { return Some(Where::Sparkle(u)); }
    let yml = app.join("Contents/Resources/app-update.yml");
    if std::fs::metadata(&yml).ok()?.len() > 64 << 10 { return None; }
    feeds::electron_feed(&std::fs::read_to_string(yml).ok()?).map(Where::Electron)
}

/// `None` without an answer, `Some(None)` when there is nothing new.
fn look(a: &App, w: &Where, h: &Host, land: &str) -> Option<Option<News>> {
    let i = plist(&a.path.join("Contents/Info.plist"))?;
    let of = |k: &str| i.get(k).and_then(|v| v.as_string()).unwrap_or("").trim().to_string();
    let (short, build) = (of("CFBundleShortVersionString"), of("CFBundleVersion"));
    let news = |to: String, page| News { app: a.path.clone(), name: a.name.clone(), cask: (a.kind == apps::Kind::Cask).then(|| a.id.clone()),
        // two builds of one version look the same without the number
        from: if short == to && !build.is_empty() { format!("{short} ({build})") } else if short.is_empty() { build.clone() } else { short.clone() }, to, page };
    Some(match w {
        Where::Store(id) => {
            let s = get(&format!("https://itunes.apple.com/lookup?media=software&entity=desktopSoftware&country={land}&bundleId={id}"))?;
            if short.is_empty() { None } else { feeds::store(&s, id, &short, h).map(|(v, page)| news(v, Some(page))) }
        }
        Where::Sparkle(u) => { let s = get(u)?; if build.is_empty() { None } else { feeds::sparkle(&s, &build, h).map(|v| news(v, None)) } }
        Where::Electron(u) => { let s = get(u)?; if short.is_empty() { None } else { feeds::electron(&s, &short, h).map(|v| news(v, None)) } }
    })
}

/// Ask for all apps, a few at a time.
pub fn ask() -> Answer { ask_for(apps::all()) }
pub fn ask_for(list: Vec<PathBuf>) -> Answer {
    let casks = brew::casks();
    let mut r = Answer::default();
    let mut todo = vec![];
    for a in list.into_iter().filter_map(|p| apps::describe(p, &casks)).filter(|a| apps::free(a).is_ok()) {
        match source(&a.path, &a.bundle) { Some(w) => todo.push((a, w)), None => r.silent += 1 }
    }
    r.asked = todo.len();
    let (h, land) = (host(), country(&crate::scan::run_cmd("defaults", &["read", "-g", "AppleLocale"]).unwrap_or_default()));
    let (next, out) = (AtomicUsize::new(0), Mutex::new((vec![], vec![])));
    std::thread::scope(|s| for _ in 0..todo.len().min(8) {
        s.spawn(|| while let Some((a, w)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
            let l = look(a, w, &h, &land);
            let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
            match l { Some(n) => o.0.extend(n), None => o.1.push(a.name.clone()) }
        });
    });
    (r.news, r.failed) = out.into_inner().unwrap_or_else(|e| e.into_inner());
    r.news.sort_by_key(|n| n.name.to_lowercase());
    r.failed.sort();
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_to_ask() {
        for (l, c) in [("id_ID", "id"), ("en_ID@calendar=gregorian", "id"), ("zh-Hans_CN", "cn"), ("en", "us"), ("", "us"), ("es_419", "us")] { assert_eq!(country(l), c, "{l}"); }
        let h = host();
        assert!(h.os.split('.').next().and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n >= 15) && h.darwin.split('.').next().and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n >= 24), "{} {}", h.os, h.darwin);
        for u in ["http://example.com", "file:///etc/hosts", "-o/tmp/x", "https://exa mple.com", "https://example.com/\n"] { assert_eq!(get(u), None, "{u}"); }
        let d = std::env::temp_dir().join(format!("docmac-makers-{}", std::process::id()));
        let app = |name: &str, info: &str, more: &[(&str, &str)]| {
            let a = d.join(name);
            for (f, s) in more.iter().chain([&("Contents/Info.plist", format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>{info}</dict></plist>"#).as_str())]) { let f = a.join(f); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, s).unwrap(); }
            a
        };
        let feed = |u: &str| format!("<key>SUFeedURL</key><string>{u}</string>");
        assert!(matches!(source(&app("a.app", &feed("https://example.com/a.xml"), &[]), "com.a"), Some(Where::Sparkle(u)) if u == "https://example.com/a.xml"));
        assert!(source(&app("b.app", &feed("http://example.com/a.xml"), &[]), "com.b").is_none());
        assert!(matches!(source(&app("c.app", "", &[("Contents/Resources/app-update.yml", "provider: github\nowner: o\nrepo: r\n")]), "com.c"), Some(Where::Electron(_))));
        // the App Store looks after its own, whatever else the app says
        assert!(matches!(source(&app("d.app", &feed("https://example.com/a.xml"), &[("Contents/_MASReceipt/receipt", "x")]), "com.d"), Some(Where::Store(id)) if id == "com.d"));
        assert!(source(&app("e.app", "", &[("Contents/_MASReceipt/receipt", "x")]), "com.d&x=1").is_none());
        assert!(source(&app("f.app", "", &[]), "com.f").is_none());
        let _ = std::fs::remove_dir_all(d);
    }

    /// Needs the internet, so it only runs when asked for: `cargo test -p docnux-core -- --ignored makers --nocapture`
    #[test]
    #[ignore]
    fn real_servers() {
        println!("{:#?}", ask());
        // old versions of apps that are known to answer, one for each kind of server
        let d = std::env::temp_dir().join(format!("docmac-servers-{}", std::process::id()));
        let app = |name: &str, version: &str, info: &str, file: &str, text: &str| {
            let a = d.join(name);
            let info = format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>{version}</string><key>CFBundleVersion</key><string>{version}</string>{info}</dict></plist>"#);
            for (f, s) in [("Contents/Info.plist", info.as_str()), (file, text)] { let f = a.join(f); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, s).unwrap(); }
            a
        };
        let id = |i: &str| format!("<key>CFBundleIdentifier</key><string>{i}</string>");
        let sparkle = "<key>SUFeedURL</key><string>https://iterm2.com/appcasts/final_modern.xml</string>";
        let electron = ("Contents/Resources/app-update.yml", "provider: github\nowner: laurent22\nrepo: joplin\n");
        let store = ("Contents/_MASReceipt/receipt", "x");
        let r = ask_for(vec![
            app("Sparkle.app", "3.0.0", &format!("{}{sparkle}", id("com.example.sparkle")), "Contents/PkgInfo", "APPL"),
            app("Electron.app", "1.0.0", &id("com.example.electron"), electron.0, electron.1),
            app("Store.app", "4.0.0", &id("com.tinyspeck.slackmacgap"), store.0, store.1),
            app("Newest.app", "999.0.0", &format!("{}{sparkle}", id("com.example.newest")), "Contents/PkgInfo", "APPL"),
        ]);
        let _ = std::fs::remove_dir_all(d);
        println!("{r:#?}");
        assert_eq!((r.asked, r.failed.len()), (4, 0));
        assert_eq!(r.news.iter().map(|n| (n.name.as_str(), n.page.is_some())).collect::<Vec<_>>(), [("Electron", false), ("Sparkle", false), ("Store", true)]);
    }
}
