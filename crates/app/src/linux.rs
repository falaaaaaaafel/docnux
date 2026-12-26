//! What Docnux does on Linux only: the tray icon, polkit and systemd.
use crate::*;

pub fn init() {}
pub fn renderer() {}
pub fn before_scan() {}
pub fn has_display() -> bool { std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some() }
pub fn hidden() -> bool { false }
pub fn full_disk() -> bool { true }
pub fn open_place(_: &str) {}
pub fn open_update(_: &str) {}
#[allow(dead_code)]
pub fn notify(_: String, _: String) {}
pub fn rights() -> Result<Vec<perms::Right>, String> { Ok(vec![]) }
pub fn revoke(_: &[perms::Right]) -> Vec<Result<bool, String>> { vec![] }
pub fn open_right(_: usize) {}
pub fn photos(_: &dupes::Progress) -> Vec<Vec<copies::Photo>> { vec![] }
pub fn photo_places() -> Vec<PathBuf> { vec![] }
pub fn frame(_: &MainWindow) {}
pub fn heat(s: &monitor::Snapshot) -> String { s.temp.map_or(String::new(), |t| format!("{:.0} °C", t)) }
pub fn app_kind(a: &apps::App) -> &'static str { if a.kind == apps::Kind::Flatpak { "Flatpak" } else { "Package" } }
pub fn app_way(_: &apps::App) -> i32 { 0 }
pub fn startup_kind(e: &startup::Entry) -> &'static str {
    match e.kind { startup::Kind::Desktop => if e.system { "System autostart" } else { "Autostart" }, startup::Kind::Systemd => "systemd" }
}
pub fn scheduled(v: i32) -> &'static str { match v { 1 => "Daily scan enabled (systemd user timer)", 2 => "Weekly scan enabled (systemd user timer)", _ => "Scheduled scan disabled" } }

pub fn app_desc(a: &apps::App) -> String { a.desc.clone() }
// what macOS knows about an app, and Linux does not
pub fn last_used(_: &apps::App) -> i64 { 0 }
pub fn rarely_used(_: &apps::App) -> bool { false }
/// Who made it, where it is from (0 App Store, 1 Homebrew, 2 elsewhere) and which kind of plug-in it is.
pub fn app_maker(_: &apps::App) -> &str { "" }
pub fn app_from(_: &apps::App) -> i32 { 0 }
pub fn plugin(_: &apps::App) -> Option<i32> { None }
pub fn plugins() -> Vec<(apps::App, Vec<docnux_core::uninstall::Part>)> { vec![] }
pub fn gone(_: &[apps::App]) -> Vec<(apps::App, Vec<docnux_core::uninstall::Part>)> { vec![] }
/// The package manager asks for the password itself, as it always did.
pub fn needs_admin(_: &Job) -> bool { false }
/// An app that is open is skipped, and the list of results says so.
pub fn busy(_: &[Job]) -> uninst::Busy { uninst::Busy::default() }
pub fn quit(_: &[Job]) {}
pub fn app_id(a: &apps::App) -> &str { &a.id }
pub fn app_place(_: &apps::App) -> PathBuf { PathBuf::new() }
// the menu of a row and the ignore list are DocMac's
pub fn offered(_: &std::path::Path) -> bool { true }
pub fn reveal_file(_: &std::path::Path) {}
pub fn look(_: &std::path::Path) {}
pub fn pick_files() { leave::picked(vec![]); }
pub fn reveal(_: &[Job]) {}
// so is the menu of the icon
pub fn bar_changed(_: &MainWindow, _: &mut State) {}
// what Smart Care on a Mac looks at
pub fn security() -> (usize, usize, usize) { (0, 0, 0) }
pub fn quick_places() -> Vec<PathBuf> { vec![] }
// and the Maintenance page
pub fn care_info() -> care::Info { care::Info::default() }
pub fn care_run(_: &[usize]) -> Result<Vec<(usize, Result<String, String>)>, String> { Ok(vec![]) }
pub fn locked(_: &[i64], _: bool) -> Result<Vec<(i64, Result<quarantine::Restored, String>)>, String> { Ok(vec![]) }

/// Name, tray icon and language of the window. The result has to live as long as the window.
pub fn window(_ui: &MainWindow) -> impl Sized {
    // Lets the desktop match the window with docnux.desktop, and with it the icon (Wayland app_id, X11 WM_CLASS).
    let _ = slint::set_xdg_app_id(std::env::var("FLATPAK_ID").unwrap_or_else(|_| "docnux".into()));
    // Tray is optional: without a panel there is no icon. At login the panel may start after Docnux, so wait for it instead of giving up.
    let tray = { use ksni::blocking::TrayMethods; TrayIcon.assume_sni_available(true).spawn().map_err(|e| eprintln!("tray icon: {e}")).ok() };
    // UI language from the environment (e.g. id_ID.UTF-8 -> "id"); unknown languages fall back to English.
    for v in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(l) = std::env::var(v).ok().filter(|l| !l.is_empty() && l != "C" && l != "POSIX") {
            if let Err(e) = slint::select_bundled_translation(l.split(['_', '.', '@']).next().unwrap_or("")) { eprintln!("translation: {e}"); }
            break;
        }
    }
    tray
}

struct TrayIcon;
impl ksni::Tray for TrayIcon {
    fn id(&self) -> String { "docnux".into() }
    fn title(&self) -> String { "Docnux".into() }
    // Pixels only, no icon name. A name works only where the panel finds the file in its own icon theme:
    // Quickshell, Flatpak, AppImage and installs under /usr/local often do not, and then draw a broken icon.
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let mut px: &[u8] = include_bytes!("../assets/tray.argb");   // see gen_tray.py
        [16, 22, 24, 32, 48, 64].into_iter().map(|n: i32| {
            let (head, rest) = px.split_at((n * n * 4) as usize);
            px = rest;
            ksni::Icon { width: n, height: n, data: head.to_vec() }
        }).collect()
    }
    fn activate(&mut self, _x: i32, _y: i32) { post(|ui, _| { let _ = ui.show(); }); }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        vec![
            StandardItem { label: "Open Docnux".into(), activate: Box::new(|_| post(|ui, _| { let _ = ui.show(); })), ..Default::default() }.into(),
            StandardItem { label: "Run Smart Scan".into(), activate: Box::new(|_| post(|ui, st| { let _ = ui.show(); smart_scan(ui, st); })), ..Default::default() }.into(),
            StandardItem { label: "Quit".into(), icon_name: "application-exit".into(), activate: Box::new(|_| std::process::exit(0)), ..Default::default() }.into(),
        ]
    }
}
