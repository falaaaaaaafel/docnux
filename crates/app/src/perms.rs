//! The permissions tab of the Privacy page: which app may use the camera, read your files and so on (macOS).
use crate::*;

/// Something one app may do, see `docnux_core::mac::perms::Grant`.
#[derive(Clone, Default)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct Right {
    /// Which permission, as `AppState.perm-name` counts them.
    pub kind: usize,
    pub client: String, pub services: Vec<String>, pub targets: Vec<String>, pub name: String, pub app: Option<PathBuf>,
    /// Can it be taken back here? If not, only in System Settings.
    pub free: bool,
    pub on: bool,
}

#[derive(Default)]
pub struct Page {
    all: Vec<Right>,
    /// What the rows are: a place in `all`, or a heading.
    view: Vec<Option<usize>>,
    busy: bool,
    pub open: bool,
}
impl Page {
    fn picked(&self) -> impl Iterator<Item = &Right> { self.all.iter().filter(|r| r.on) }
    fn search(&mut self, want: &str) {
        let want = want.trim().to_lowercase();
        self.view.clear();
        let mut last = None;
        for (i, r) in self.all.iter().enumerate().filter(|(_, r)| want.is_empty() || r.name.to_lowercase().contains(&want) || r.client.to_lowercase().contains(&want)) {
            if last != Some(r.kind) { self.view.push(None); last = Some(r.kind); }
            self.view.push(Some(i));
        }
    }
}

fn title(ui: &MainWindow, kind: usize) -> SharedString { ui.global::<AppState>().invoke_perm_name(kind as i32) }

pub fn show(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    st.perms.search(&a.get_perm_query());
    let p = &st.perms;
    let next = |i: usize| p.view[i..].iter().flatten().next().map(|x| &p.all[*x]);
    let rows = p.view.iter().enumerate().map(|(i, v)| match v {
        None => { let k = next(i).map_or(0, |r| r.kind); PermRow { head: true, name: title(ui, k), sub: ss(p.view[i + 1..].iter().take_while(|x| x.is_some()).count().to_string()), ..PermRow::default() } }
        Some(x) => {
            let r = &p.all[*x];
            let own = r.client == docnux_core::BUNDLE_ID;
            let (note, sub) = if own { (3, String::new()) } else if !r.targets.is_empty() { (1, r.targets.join(", ")) } else if let Some(app) = &r.app { (0, tilde(app)) } else if r.client.starts_with('/') { (0, r.client.clone()) } else { (2, String::new()) };
            PermRow { head: false, name: ss(&r.name), sub: ss(sub), note, checked: r.on, free: r.free }
        }
    }).collect();
    if let Some(m) = sync(a.get_perms(), rows) { a.set_perms(m); }
    a.set_perm_count(p.all.len() as i32); a.set_perm_sel(p.picked().count() as i32);
    receipt(ui, st);
}
/// What the receipt lists: the app, and what it may do.
pub fn lines(ui: &MainWindow, st: &State) -> Vec<(String, SharedString)> { st.perms.picked().map(|r| (r.name.clone(), title(ui, r.kind))).collect() }

/// Read the lists of macOS again, and keep the ticks.
pub fn load(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let full = os::full_disk();
    a.set_full_disk(full);
    if !full || st.perms.busy { show(ui, st); return; }
    st.perms.busy = true;
    a.set_perm_busy(true);
    std::thread::spawn(|| { let r = os::rights(); post(move |ui, st| loaded(ui, st, r)); });
}
fn loaded(ui: &MainWindow, st: &mut State, r: Result<Vec<Right>, String>) {
    let a = ui.global::<AppState>();
    st.perms.busy = false;
    st.last_click = None;
    a.set_perm_busy(false); a.set_perm_done(true);
    match r {
        Ok(mut v) => {
            for r in &mut v { r.on = r.free && st.perms.picked().any(|o| o.kind == r.kind && o.client == r.client); }
            a.set_perm_error(ss(""));
            st.perms.all = v;
        }
        Err(e) => { a.set_perm_error(ss(e)); st.perms.all.clear(); }
    }
    show(ui, st);
}

pub fn tab(ui: &MainWindow, st: &mut State, open: bool) {
    let a = ui.global::<AppState>();
    st.perms.open = open;
    st.last_click = None;
    a.set_priv_tab(open as i32);
    if open { load(ui, st); } else { receipt(ui, st); }
}

pub fn toggle(ui: &MainWindow, st: &mut State, i: i32) {
    if st.perms.busy { return; }
    let len = st.perms.view.len();
    let Some((i, span)) = pick::click(ui, st, i, len) else { return };
    let p = &mut st.perms;
    let Some(x) = p.view[i] else { return };
    if !p.all[x].free { return; }
    let to = !p.all[x].on;
    for x in p.view[span].iter().flatten() { let r = &mut p.all[*x]; r.on = to && r.free; }
    show(ui, st);
}
/// Everything a search left on the page, or nothing at all.
pub fn all(ui: &MainWindow, st: &mut State, to: bool) {
    if st.perms.busy { return; }
    let p = &mut st.perms;
    if to { for x in p.view.iter().flatten() { let r = &mut p.all[*x]; r.on = r.free; } } else { for r in &mut p.all { r.on = false; } }
    show(ui, st);
}
/// Open the page of System Settings that a row is about.
pub fn settings(st: &State, i: i32) { if let Some(Some(x)) = usize::try_from(i).ok().and_then(|i| st.perms.view.get(i)) { os::open_right(st.perms.all[*x].kind); } }

pub fn revoke(ui: &MainWindow, st: &mut State) {
    let v: Vec<Right> = st.perms.picked().cloned().collect();
    if v.is_empty() || st.perms.busy { return; }
    let n = v.len();
    let many = if n == 1 { "permission" } else { "permissions" };
    if st.cfg.dry_run { toast(ui, st, &format!("Dry run: {n} {many} would be revoked")); return; }
    st.perms.busy = true;
    ui.global::<AppState>().set_perm_busy(true);
    std::thread::spawn(move || {
        let r = os::revoke(&v);
        let now = os::rights();
        post(move |ui, st| {
            let good = r.iter().filter(|x| x.is_ok()).count();
            st.snd.play(if good == n { sound::Sfx::Success } else { sound::Sfx::Warn });
            let msg = format!("Revoked {good} {}", if good == 1 { "permission" } else { "permissions" });
            // an app that is open can keep it until it is closed
            if good == n && !r.iter().any(|x| *x == Ok(true)) { toast(ui, st, &msg); } else {
                let rows = v.iter().zip(&r).map(|(g, r)| (format!("{}: {}", g.name, title(ui, g.kind)), match r { Ok(false) => "Revoked".into(), Ok(true) => "Revoked. The app is open, so it can last until you quit it".into(), Err(e) => e.clone() }, r.is_ok())).collect();
                show_results(ui, &msg, rows);
            }
            loaded(ui, st, now);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_search_keeps_the_headings_of_what_is_left() {
        let r = |kind, name: &str| Right { kind, name: name.into(), client: format!("com.x.{name}"), ..Right::default() };
        let mut p = Page { all: vec![r(0, "Zoom"), r(0, "Meet"), r(1, "Zoom"), r(3, "Backup")], ..Page::default() };
        p.search("");
        assert_eq!(p.view, [None, Some(0), Some(1), None, Some(2), None, Some(3)]);
        p.search("zoo");
        assert_eq!(p.view, [None, Some(0), None, Some(2)]);
        p.search("nothing");
        assert!(p.view.is_empty());
    }
}
