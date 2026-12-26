//! What apps are allowed to do: camera, microphone, your files. macOS keeps this in two lists that only Full Disk Access
//! opens. DocMac reads them and never writes to them: `tccutil`, a tool of macOS, takes a permission back.
use super::{access, live};
use crate::paths::home;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What `tccutil` calls the services of one line, and the page of System Settings. The order is that of the page.
pub const KINDS: &[(&[&str], &str)] = &[
    (&["Camera"], "Privacy_Camera"), (&["Microphone"], "Privacy_Microphone"), (&["ScreenCapture", "AudioCapture"], "Privacy_ScreenCapture"),
    (&["SystemPolicyAllFiles"], "Privacy_AllFiles"), (&["Accessibility", "PostEvent"], "Privacy_Accessibility"), (&["ListenEvent"], "Privacy_ListenEvent"),
    (&["SystemPolicyDocumentsFolder", "SystemPolicyDesktopFolder", "SystemPolicyDownloadsFolder", "SystemPolicyRemovableVolumes", "SystemPolicyNetworkVolumes"], "Privacy_FilesAndFolders"),
    (&["Photos", "PhotosAdd"], "Privacy_Photos"), (&["AddressBook"], "Privacy_Contacts"), (&["Calendar"], "Privacy_Calendars"), (&["Reminders"], "Privacy_Reminders"),
    (&["AppleEvents"], "Privacy_Automation"), (&["SystemPolicyAppBundles"], "Privacy_AppBundles"), (&["SpeechRecognition"], "Privacy_SpeechRecognition"),
    (&["BluetoothAlways"], "Privacy_Bluetooth"), (&["MediaLibrary"], "Privacy_Media"), (&["Willow"], "Privacy_HomeKit"), (&["DeveloperTool"], "Privacy_DevTools"),
];

/// Something one app may do.
#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    /// In `KINDS`.
    pub kind: usize,
    pub client: String,
    pub services: Vec<String>,
    /// The apps it may control.
    pub targets: Vec<String>,
    pub name: String,
    /// Where the app is, when macOS knows.
    pub app: Option<PathBuf>,
    /// Can it be taken back here? If not, System Settings can.
    pub free: bool,
}

fn dbs() -> [PathBuf; 2] { let db = "Library/Application Support/com.apple.TCC/TCC.db"; [home().join(db), Path::new("/").join(db)] }

/// Rows of the access table: service, who, is it a path, for which other app.
type Row = (String, String, bool, String);
fn rows(db: &Path) -> Result<Vec<Row>, String> {
    // 2 is allowed, 3 is allowed for a part, such as some photos
    const ASK: &str = "select service, client, client_type, indirect_object_identifier from access where auth_value in (2, 3)";
    let o = Command::new("/usr/bin/sqlite3").args(["-init", "/dev/null", "-batch", "-readonly", "-separator", "\u{1f}"]).arg(db).arg(ASK).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if !o.status.success() { return Err("the list of permissions cannot be read".into()); }
    Ok(parse(&String::from_utf8_lossy(&o.stdout)))
}
fn parse(s: &str) -> Vec<Row> {
    s.lines().filter_map(|l| { let f: Vec<&str> = l.split('\u{1f}').collect(); let [service, client, kind, to] = f[..] else { return None }; Some((service.strip_prefix("kTCCService")?.into(), client.into(), kind != "0", to.into())) }).collect()
}

/// By line of the page and app: the services, and what it may control.
type Held = BTreeMap<(usize, String, bool), (Vec<String>, Vec<String>)>;
fn held(v: Vec<Row>) -> Held {
    let mut m = Held::new();
    for (service, client, path, to) in v {
        let Some(kind) = KINDS.iter().position(|k| k.0.contains(&service.as_str())) else { continue };
        let e = m.entry((kind, client, path)).or_default();
        if !e.0.contains(&service) { e.0.push(service); }
        if to != "UNUSED" && !to.is_empty() && !e.1.contains(&to) { e.1.push(to); }
    }
    m
}
fn look() -> Result<Held, String> {
    if !access::refresh() { return Err("DocMac needs Full Disk Access for this".into()); }
    let mut v = vec![];
    for db in dbs() { v.extend(rows(&db)?); }
    Ok(held(v))
}

/// Where macOS finds the app with this identifier.
fn place(id: &str) -> Option<PathBuf> { let u = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?; Some(PathBuf::from(u.path()?.to_string())).filter(|p| p.is_dir()) }
fn name_of(app: &Path) -> String { app.file_stem().unwrap_or_default().to_string_lossy().into_owned() }

/// An identifier that `tccutil` takes for exactly one app. Without one it would take the permission from every app.
fn valid(id: &str) -> bool { id.contains('.') && !id.starts_with(['.', '-']) && !id.ends_with('.') && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')) }

/// Every permission that an app has, as System Settings shows them.
pub fn list() -> Result<Vec<Grant>, String> {
    let mut places: BTreeMap<String, Option<PathBuf>> = BTreeMap::new();
    let mut find = |id: &str| places.entry(id.to_string()).or_insert_with(|| if valid(id) { place(id) } else { None }).clone();
    let mut v = vec![];
    for ((kind, client, path), (services, to)) in look()? {
        // an app of its own can also be written down by its path
        let app = if path { Path::new(&client).ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf).filter(|p| p.is_dir()) } else { find(&client) };
        // parts of macOS without a window. System Settings leaves them out as well
        if client.starts_with("com.apple.") && app.is_none() { continue; }
        if path && ["/System/", "/usr/libexec/", "/usr/sbin/"].iter().any(|d| client.starts_with(d)) { continue; }
        let name = app.as_deref().map(name_of).unwrap_or_else(|| if path { Path::new(&client).file_name().unwrap_or_default().to_string_lossy().into_owned() } else { client.clone() });
        let targets = to.iter().map(|t| find(t).as_deref().map(name_of).unwrap_or_else(|| t.clone())).collect();
        // `tccutil` only knows apps that macOS can find. DocMac does not take away its own
        let free = !path && app.is_some() && valid(&client) && client != crate::BUNDLE_ID;
        v.push(Grant { kind, client, services, targets, name, app, free });
    }
    v.sort_by_key(|g| (g.kind, g.name.to_lowercase()));
    Ok(v)
}

/// Take permissions back, and look whether macOS did. An app that is open can keep one until it is closed.
pub fn revoke(v: &[Grant]) -> Vec<Result<bool, String>> {
    let said: Vec<Result<(), String>> = v.iter().map(|g| {
        if !g.free || !valid(&g.client) || g.client == crate::BUNDLE_ID { return Err("only System Settings can change this".into()); }
        for s in g.services.iter().filter(|s| KINDS[g.kind].0.contains(&s.as_str())) {
            let o = Command::new("/usr/bin/tccutil").args(["reset", s, &g.client]).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
            if !o.status.success() { return Err("macOS refused. Switch it off in System Settings".into()); }
        }
        Ok(())
    }).collect();
    let now = look();
    let running = live::running();
    v.iter().zip(said).map(|(g, r)| {
        r?;
        let now = now.as_ref().map_err(|e| e.clone())?;
        if now.contains_key(&(g.kind, g.client.clone(), false)) { return Err("macOS kept it. Switch it off in System Settings".into()); }
        Ok(live::name_runs(&g.client, &running))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_lists() {
        let s = "kTCCServiceCamera\u{1f}us.zoom.xos\u{1f}0\u{1f}UNUSED\nkTCCServiceAppleEvents\u{1f}com.a.b\u{1f}0\u{1f}com.apple.finder\nkTCCServiceAppleEvents\u{1f}com.a.b\u{1f}0\u{1f}com.apple.systemevents\nkTCCServiceLiverpool\u{1f}com.apple.x\u{1f}0\u{1f}UNUSED\nbroken\nkTCCServiceSystemPolicyDesktopFolder\u{1f}com.a.b\u{1f}0\u{1f}UNUSED\nkTCCServiceSystemPolicyDocumentsFolder\u{1f}com.a.b\u{1f}0\u{1f}UNUSED\nkTCCServiceCamera\u{1f}/bin/bash\u{1f}1\u{1f}UNUSED";
        let m = held(parse(s));
        assert_eq!(m.len(), 4);
        assert_eq!(m[&(11, "com.a.b".into(), false)].1, ["com.apple.finder", "com.apple.systemevents"]);
        assert_eq!(m[&(6, "com.a.b".into(), false)].0.len(), 2);
        assert!(m.contains_key(&(0, "/bin/bash".into(), true)));
    }
    #[test]
    fn one_app_at_a_time() {
        for yes in ["us.zoom.xos", "com.google.Chrome", "com.todesktop.230313mzl4w4u92", "org.a_b.c-d"] { assert!(valid(yes), "{yes}"); }
        for no in ["", ".", "zoom", "-x.y", ".a.b", "a.b.", "a b.c", "/bin/bash", "a.b;c", "a.b\n"] { assert!(!valid(no), "{no}"); }
    }
    #[test]
    fn a_line_is_in_one_place() {
        let all: Vec<&str> = KINDS.iter().flat_map(|k| k.0.iter().copied()).collect();
        assert_eq!(all.len(), all.iter().collect::<std::collections::HashSet<_>>().len());
    }
}
