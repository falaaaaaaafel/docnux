//! What DocMac does on macOS only: the menu bar icon, Full Disk Access and System Settings.
use crate::*;
use docnux_core::mac::access;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSColor, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSWindowStyleMask};

/// Before anything reads a file.
pub fn init() { docnux_core::mac::init(); }
/// The permission can come and go while DocMac is open.
pub fn before_scan() { access::refresh(); }
pub fn has_display() -> bool { true }
pub fn full_disk() -> bool { access::refresh() }
/// A closed window: DocMac stays in the menu bar.
pub fn hidden() -> bool { MainThreadMarker::new().is_some_and(|m| NSApplication::sharedApplication(m).isHidden()) }

/// Without a graphics card, as in a virtual machine, macOS imitates OpenGL and the window takes minutes to show.
/// The processor draws it at once, so it does that whenever a card is not certain.
pub fn renderer() {
    if std::env::var_os("SLINT_BACKEND").is_some() || accelerated() { return; }
    if let Err(e) = slint::BackendSelector::new().backend_name("winit".into()).renderer_name("software".into()).select() { eprintln!("renderer: {e}"); }
}
fn accelerated() -> bool {
    use std::ffi::c_void;
    #[link(name = "OpenGL", kind = "framework")]
    unsafe extern "C" {
        fn CGLQueryRendererInfo(displays: u32, info: *mut *mut c_void, count: *mut i32) -> i32;
        fn CGLDescribeRenderer(info: *mut c_void, i: i32, property: i32, value: *mut i32) -> i32;
        fn CGLDestroyRendererInfo(info: *mut c_void) -> i32;
    }
    const ACCELERATED: i32 = 73; // kCGLRPAccelerated
    let (mut info, mut count) = (std::ptr::null_mut(), 0);
    unsafe {
        if CGLQueryRendererInfo(u32::MAX, &mut info, &mut count) != 0 || info.is_null() { return false; }
        let found = (0..count).any(|i| { let mut v = 0; CGLDescribeRenderer(info, i, ACCELERATED, &mut v) == 0 && v != 0 });
        CGLDestroyRendererInfo(info);
        found
    }
}

/// Open an app or a page of System Settings. Only these; nothing that comes from a file name.
pub fn open_place(what: &str) {
    let args: &[&str] = match what {
        "full-disk" => &["x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles"],
        "login-items" => &["x-apple.systempreferences:com.apple.LoginItems-Settings.extension"],
        "updates" => &["x-apple.systempreferences:com.apple.Software-Update-Settings.extension"],
        "ios-backup" => &["-a", "Finder"],
        "messages" => &["-a", "Messages"],
        "h-safari" => &["-a", "Safari"],
        _ => return,
    };
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    std::thread::spawn(move || { let _ = std::process::Command::new("/usr/bin/open").args(args).status(); });
}

/// Open an app, its page in the App Store, or the page of System Settings, to install an update there.
pub fn open_update(what: &str) {
    let page = what.strip_prefix("macappstore://apps.apple.com/app/id").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if !page && !(what.starts_with('/') && what.ends_with(".app") && std::path::Path::new(what).is_dir()) { return open_place(what); }
    let what = what.to_string();
    std::thread::spawn(move || { let _ = std::process::Command::new("/usr/bin/open").arg(what).status(); });
}

/// What apps may do, see `perms`.
pub fn rights() -> Result<Vec<perms::Right>, String> {
    Ok(docnux_core::mac::perms::list()?.into_iter().map(|g| perms::Right { kind: g.kind, client: g.client, services: g.services, targets: g.targets, name: g.name, app: g.app, free: g.free, on: false }).collect())
}
/// Take them back. `true` when the app is open and can keep it until it is closed.
pub fn revoke(v: &[perms::Right]) -> Vec<Result<bool, String>> {
    use docnux_core::mac::perms::{revoke, Grant};
    revoke(&v.iter().map(|r| Grant { kind: r.kind, client: r.client.clone(), services: r.services.clone(), targets: vec![], name: r.name.clone(), app: r.app.clone(), free: r.free }).collect::<Vec<_>>())
}
/// The page of System Settings about one permission.
pub fn open_right(kind: usize) {
    let Some((_, page)) = docnux_core::mac::perms::KINDS.get(kind) else { return };
    let url = format!("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?{page}");
    std::thread::spawn(move || { let _ = std::process::Command::new("/usr/bin/open").arg(url).status(); });
}

pub fn photo_places() -> Vec<PathBuf> { docnux_core::mac::photos::roots() }
/// Photos that look alike, the most to gain first, each with a small copy to show.
pub fn photos(pr: &dupes::Progress) -> Vec<Vec<copies::Photo>> {
    use docnux_core::mac::photos;
    use rayon::prelude::*;
    let mut v = photos::find(&photos::roots(), pr);
    v.sort_by_key(|g| std::cmp::Reverse(g.files.iter().enumerate().filter(|f| f.0 != g.best).map(|f| f.1.bytes).sum::<u64>()));
    v.truncate(400);
    v.into_par_iter().map(|g| { let best = g.best; g.files.into_par_iter().enumerate().map(|(i, p)| {
        let small = photos::small(&p.path, 112).map(|s| (s.w, s.h, s.rgba));
        copies::Photo { path: p.path, bytes: p.bytes, keep: i == best, size: (p.w, p.h), small }
    }).collect() }).collect()
}

/// The title bar takes the colours of the app, not those of the Mac.
pub fn frame(ui: &MainWindow) {
    let Some(m) = MainThreadMarker::new() else { return };
    let t = ui.global::<Theme>();
    let c = t.get_bg().to_argb_u8();
    let part = |v: u8| v as f64 / 255.0;
    let bg = NSColor::colorWithSRGBRed_green_blue_alpha(part(c.red), part(c.green), part(c.blue), 1.0);
    let look = NSAppearance::appearanceNamed(unsafe { if t.get_dark() { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua } });
    for w in NSApplication::sharedApplication(m).windows().iter().filter(|w| w.styleMask().contains(NSWindowStyleMask::Titled)) {
        w.setAppearance(look.as_deref());
        w.setTitlebarAppearsTransparent(true);
        w.setBackgroundColor(Some(&bg));
    }
}

pub fn heat(s: &monitor::Snapshot) -> String { s.heat.map_or(String::new(), |h| h.label().into()) }
pub fn app_kind(a: &apps::App) -> &'static str { match a.kind { apps::Kind::App => "App", apps::Kind::Cask => "Homebrew", apps::Kind::Admin => "Admin", apps::Kind::Gone => "Leftovers", apps::Kind::Plugin(_) => "" } }
/// 0 DocMac moves it to Quarantine, 1 Homebrew removes it, 2 only an administrator can.
pub fn app_way(a: &apps::App) -> i32 { match a.kind { apps::Kind::App | apps::Kind::Gone | apps::Kind::Plugin(_) => 0, apps::Kind::Cask => 1, apps::Kind::Admin => 2 } }
pub fn app_desc(a: &apps::App) -> String { a.desc.clone() }
pub fn last_used(a: &apps::App) -> i64 { a.used }
pub fn rarely_used(a: &apps::App) -> bool { a.idle }
pub fn app_maker(a: &apps::App) -> &str { &a.maker }
/// 0 App Store, 1 Homebrew, 2 elsewhere.
pub fn app_from(a: &apps::App) -> i32 { if a.store { 0 } else if a.kind == apps::Kind::Cask { 1 } else { 2 } }
pub fn plugin(a: &apps::App) -> Option<i32> { if let apps::Kind::Plugin(k) = a.kind { Some(k as i32) } else { None } }
pub fn plugins() -> Vec<(apps::App, Vec<docnux_core::uninstall::Part>)> { docnux_core::mac::plugins::list() }
pub fn gone(all: &[apps::App]) -> Vec<(apps::App, Vec<docnux_core::uninstall::Part>)> { apps::gone(all) }
pub fn needs_admin(j: &Job) -> bool { apps::needs_admin(j) }
/// What still runs of these apps.
pub fn busy(jobs: &[Job]) -> uninst::Busy {
    let mut b = uninst::Busy::default();
    for j in jobs {
        let name = || j.app.name.clone();
        if apps::needs_finder(j) { b.finder.push(name()); continue; }
        let Some(s) = apps::state(j) else { continue };
        if s.sync { b.sync.push(name()); } else if s.open { b.open.push(name()); }
        if !s.sync { b.helpers.extend(s.helpers); }
    }
    b.helpers.sort();
    b.helpers.dedup();
    b
}
/// Ask the apps that are open to quit. One that syncs files is for the user.
pub fn quit(jobs: &[Job]) { for j in jobs { if !apps::needs_finder(j) && apps::state(j).is_some_and(|s| s.open && !s.sync) { apps::quit(j); } } }
/// Show the apps that only Finder can remove.
pub fn reveal(jobs: &[Job]) {
    let v: Vec<PathBuf> = jobs.iter().filter(|j| apps::needs_finder(j)).map(|j| j.app.path.clone()).collect();
    if !v.is_empty() { let _ = std::process::Command::new("/usr/bin/open").arg("-R").args(v).status(); }
}
/// A plug-in is left alone by its place.
pub fn app_id(a: &apps::App) -> &str { if plugin(a).is_some() { "" } else { &a.bundle } }
pub fn app_place(a: &apps::App) -> PathBuf { a.path.clone() }
/// Is it not on the ignore list?
pub fn offered(p: &std::path::Path) -> bool { docnux_core::mac::offered(p) }
pub fn reveal_file(p: &std::path::Path) {
    let p = p.to_path_buf();
    std::thread::spawn(move || { let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(p).status(); });
}
/// Show what is in a file with Quick Look, in a window of its own. One at a time.
pub fn look(p: &std::path::Path) {
    static LAST: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
    let null = std::process::Stdio::null;
    let new = std::process::Command::new("/usr/bin/qlmanage").arg("-p").arg(p).stdin(null()).stdout(null()).stderr(null()).spawn();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut c) = last.take() { let _ = c.kill(); let _ = c.wait(); }
    *last = new.map_err(|e| eprintln!("Quick Look: {e}")).ok();
}
/// Let the user point out what to leave alone, in the dialog of macOS.
pub fn pick_files() {
    let Some(m) = MainThreadMarker::new() else { return };
    let panel = NSOpenPanel::openPanel(m);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(true);
    let p = panel.clone();
    let done = block2::RcBlock::new(move |answer: NSModalResponse| {
        if answer == NSModalResponseOK { leave::picked(p.URLs().iter().filter_map(|u| u.path()).map(|s| PathBuf::from(s.to_string())).collect()); }
    });
    panel.beginWithCompletionHandler(&done);
}
/// Restore batches of the locked Quarantine, or delete them for good. macOS asks for the password.
pub fn locked(ids: &[i64], restore: bool) -> Result<Vec<(i64, Result<quarantine::Restored, String>)>, String> {
    use docnux_core::mac::admin::{self, Answer, Request};
    let ids = ids.to_vec();
    let (req, why) = if restore { (Request::Restore { ids }, "DocMac wants to put files back from its locked Quarantine.") } else { (Request::Purge { ids }, "DocMac wants to delete files in its locked Quarantine for good.") };
    match admin::call(&req, why)? { Answer::Batches(v) => Ok(v), _ => Err("no answer".into()) }
}
/// See `care::Info`.
/// How many of the settings that protect the Mac need a look, how many are fine, and how many cannot be read.
pub fn security() -> (usize, usize, usize) {
    let v = doctor::security();
    let bad = v.iter().filter(|c| c.status != doctor::Status::Ok).count();
    (bad, v.len() - bad, doctor::SETTINGS.saturating_sub(v.len()))
}
/// Where unwanted programs arrive, or make themselves start. Not what is in the cloud, or locked for DocMac.
pub fn quick_places() -> Vec<PathBuf> {
    let (h, cloud) = (paths::home(), docnux_core::mac::cloud::roots());
    [h.join("Downloads"), h.join("Desktop"), h.join("Library/LaunchAgents"), "/Library/LaunchAgents".into(), "/Library/LaunchDaemons".into()].into_iter()
        .filter(|p| p.is_dir() && docnux_core::mac::access::may_enter(p) && !cloud.iter().any(|c| p.starts_with(c))).collect()
}
pub fn care_info() -> care::Info {
    use docnux_core::mac::care::{done, snapshots, Task};
    let d = done();
    care::Info { last: Task::ALL.iter().map(|t| d.get(t).copied()).collect(), snapshots: snapshots() }
}
pub fn care_run(v: &[usize]) -> Result<Vec<(usize, Result<String, String>)>, String> {
    use docnux_core::mac::care::{go, Task};
    let tasks: Vec<Task> = v.iter().filter_map(|i| Task::ALL.get(*i).copied()).collect();
    Ok(go(&tasks)?.into_iter().map(|(t, r)| (Task::ALL.iter().position(|x| *x == t).unwrap_or(0), r)).collect())
}
pub fn startup_kind(e: &startup::Entry) -> &'static str { match e.kind { startup::Kind::Agent => "Launch agent", startup::Kind::Everyone => "Launch agent, all users", startup::Kind::Daemon => "Background service, admin" } }
pub fn scheduled(v: i32) -> &'static str { match v { 1 => "Daily scan enabled", 2 => "Weekly scan enabled", _ => "Scheduled scan disabled" } }

pub fn show(ui: &MainWindow) {
    let _ = ui.show();
    if let Some(m) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(m);
        app.unhide(None);
        #[allow(deprecated)] // the new call needs the app in front to agree, and that is not DocMac's to ask
        app.activateIgnoringOtherApps(true);
    }
}

/// The menu bar icon, and what closing the window does. The result has to live as long as the window.
/// macOS tells Slint the language, so there is nothing to choose here.
pub fn window(ui: &MainWindow) -> impl Sized {
    // closing hides the app, so a click on the Dock icon brings the window back; Quit ends it
    ui.window().on_close_requested(|| {
        if let Some(m) = MainThreadMarker::new() { NSApplication::sharedApplication(m).hide(None); }
        slint::CloseRequestResponse::KeepWindowShown
    });
    std::thread::spawn(|| {
        let mut w = docnux_core::mac::trashed::Watch::default();
        loop {
            // two folders are looked at, and everything else only when something changed there
            std::thread::sleep(Duration::from_secs(20));
            let v = w.look();
            if !v.is_empty() { post(move |ui, st| uninst::trashed(ui, st, v)); }
        }
    });
    bar::start(ui)
}
/// A message of macOS, for when nobody looks at the window.
pub fn notify(title: String, text: String) { std::thread::spawn(move || docnux_core::schedule::notify(&title, &text)); }
pub fn bar_changed(ui: &MainWindow, st: &mut State) { bar::changed(ui, st) }
