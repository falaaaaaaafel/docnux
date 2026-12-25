//! The Uninstaller page: which apps are ticked, what they leave behind, and removing them together.
use crate::*;
use docnux_core::uninstall::{Done, Job, Part};
use std::collections::HashMap;

/// The view with files of apps that are gone (macOS).
const GONE: i32 = 2;

#[derive(Default)]
pub struct Page {
    all: Vec<App>,
    gone: Option<Vec<App>>,
    /// Rows on the page, as places in `all` or `gone`.
    view: Vec<usize>,
    /// Ticked apps, by key. They stay ticked while a search hides them.
    picked: HashSet<String>,
    parts: HashMap<String, Vec<Part>>,
    /// Files that the user ticked or left out, by app. The list is made anew after every removal.
    chosen: HashMap<(String, PathBuf), bool>,
    looking: HashSet<String>,
    /// The app whose files are listed in the drawer.
    open: Option<App>,
}
use apps::App;

fn list<'a>(ui: &MainWindow, p: &'a Page) -> &'a [App] { if ui.global::<AppState>().get_app_view() == GONE { p.gone.as_deref().unwrap_or(&[]) } else { &p.all } }
fn picked<'a>(ui: &MainWindow, p: &'a Page) -> Vec<&'a App> { list(ui, p).iter().filter(|x| p.picked.contains(&x.key())).collect() }
/// Do the leftovers go along? Of an app that is gone there is nothing else.
fn with_parts(ui: &MainWindow) -> bool { let a = ui.global::<AppState>(); a.get_app_left() || a.get_app_view() == GONE }
impl Page {
    fn keep(&mut self, k: String, mut v: Vec<Part>) {
        for f in &mut v { if let Some(on) = self.chosen.get(&(k.clone(), f.path.clone())) { f.on = *on; } }
        self.parts.insert(k, v);
    }
}
fn on(p: &Page, app: &App) -> Vec<Part> { p.parts.get(&app.key()).into_iter().flatten().filter(|x| x.on).cloned().collect() }

pub fn open(ui: &MainWindow, st: &mut State) { if st.apps.all.is_empty() && !ui.global::<AppState>().get_apps_busy() { load(ui, st); } }

/// Read the list anew. What was ticked and is still there stays ticked.
pub fn load(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    if a.get_apps_busy() { return; }
    a.set_apps_busy(true);
    let d = st.distro.clone();
    let gone = a.get_app_view() == GONE;
    std::thread::spawn(move || {
        let all = apps::list(&d);
        let rest = if gone { Some(os::gone(&all)) } else { None };
        post(move |ui, st| {
            let p = &mut st.apps;
            p.all = all; p.parts.clear(); p.looking.clear();
            p.gone = rest.map(|v| v.into_iter().map(|(app, parts)| { p.keep(app.key(), parts); app }).collect());
            let there: HashSet<String> = p.all.iter().chain(p.gone.iter().flatten()).map(|x| x.key()).collect();
            p.picked.retain(|k| there.contains(k));
            let a = ui.global::<AppState>();
            a.set_apps_busy(false);
            // the view can have changed while the list was read
            if a.get_app_view() == GONE && st.apps.gone.is_none() { load(ui, st); }
            filter(ui, st);
            look(ui, st);
        });
    });
}

fn row(p: &Page, x: &App) -> AppRow { AppRow { name: ss(&x.name), desc: ss(os::app_desc(x)), size: ss(fmt::bytes(x.bytes)), kind: ss(os::app_kind(x)), checked: p.picked.contains(&x.key()) } }

pub fn filter(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let q = a.get_app_query().to_lowercase();
    let v = list(ui, &st.apps);
    let idle = a.get_app_view() == 1;
    let mut view: Vec<usize> = v.iter().enumerate().filter(|(_, x)| (!idle || os::rarely_used(x)) && (q.is_empty() || x.name.to_lowercase().contains(&q) || x.desc.to_lowercase().contains(&q))).map(|(i, _)| i).collect();
    match a.get_app_sort() {
        1 => view.sort_by_key(|i| v[*i].name.to_lowercase()),
        2 => view.sort_by_key(|i| os::last_used(&v[*i])), // never opened comes first
        _ => {}
    }
    view.truncate(600);
    st.apps.view = view;
    st.last_click = None;
    show(ui, st);
}

/// Bring the rows, the drawer and the receipt up to date.
fn show(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let v = list(ui, &st.apps);
    if let Some(m) = sync(a.get_apps(), st.apps.view.iter().map(|i| row(&st.apps, &v[*i])).collect()) { a.set_apps(m); }
    let picks = picked(ui, &st.apps);
    let left = with_parts(ui);
    let files: Vec<Part> = picks.iter().flat_map(|x| on(&st.apps, x)).collect();
    a.set_app_count(picks.len() as i32);
    a.set_app_name(ss(picks.first().map_or("", |x| x.name.as_str())));
    a.set_app_left_count(files.len() as i32);
    a.set_app_brew(picks.iter().filter(|x| os::app_way(x) == 1).count() as i32);
    a.set_app_admin(picks.iter().filter(|x| os::app_way(x) == 2 || (left && on(&st.apps, x).iter().any(|p| p.admin))).count() as i32);
    let own: u64 = if a.get_app_view() == GONE { 0 } else { picks.iter().map(|x| x.bytes).sum() };
    a.set_app_sum(ss(fmt::bytes(own + if left { files.iter().map(|p| p.bytes).sum() } else { 0 })));
    let waits = |k: &str| st.apps.looking.contains(k);
    a.set_app_looking(picks.iter().any(|x| waits(&x.key())) || st.apps.open.as_ref().is_some_and(|x| waits(&x.key())));
    if let Some(x) = &st.apps.open {
        let parts = st.apps.parts.get(&x.key()).map(|v| v.as_slice()).unwrap_or(&[]);
        a.set_parts_size(ss(fmt::bytes(parts.iter().filter(|p| p.on).map(|p| p.bytes).sum())));
        a.set_parts_reset(a.get_mac() && a.get_app_view() != GONE && parts.iter().any(|p| p.data()));
        let rows = parts.iter().map(|p| PartRow { name: ss(p.path.file_name().unwrap_or_default().to_string_lossy()), place: ss(p.path.parent().map(tilde).unwrap_or_default()), size: ss(fmt::bytes(p.bytes)), tag: p.by as i32, admin: p.admin, checked: p.on }).collect();
        if let Some(m) = sync(a.get_parts(), rows) { a.set_parts(m); }
    }
    receipt(ui, st);
}

/// One app is itemised file by file, several are one line each.
pub fn lines(ui: &MainWindow, st: &State) -> Vec<(String, u64)> {
    let p = &st.apps;
    let gone = ui.global::<AppState>().get_app_view() == GONE;
    let left = with_parts(ui);
    let own = |x: &App| if gone { 0 } else { x.bytes };
    match picked(ui, p)[..] {
        [x] => {
            let head = (!gone).then(|| (x.name.clone(), x.bytes));
            head.into_iter().chain(on(p, x).into_iter().filter(|_| left).map(|f| (tilde(&f.path), f.bytes))).collect()
        }
        ref v => v.iter().map(|x| (x.name.clone(), own(x) + if left { on(p, x).iter().map(|f| f.bytes).sum() } else { 0 })).collect(),
    }
}

/// Look for what the ticked apps leave behind, as far as that is not known yet.
fn look(ui: &MainWindow, st: &mut State) {
    let p = &mut st.apps;
    let want: Vec<App> = p.all.iter().filter(|x| p.picked.contains(&x.key())).chain(p.open.iter()).filter(|x| { let k = x.key(); !p.parts.contains_key(&k) && !p.looking.contains(&k) }).cloned().collect();
    if want.is_empty() { show(ui, st); return; }
    p.looking.extend(want.iter().map(|x| x.key()));
    show(ui, st);
    std::thread::spawn(move || {
        for x in want {
            let parts = apps::parts(&x);
            post(move |ui, st| { let k = x.key(); if st.apps.looking.remove(&k) { st.apps.keep(k, parts); show(ui, st); } });
        }
    });
}

/// The app in row `i` of the page.
pub fn row_app<'a>(ui: &MainWindow, st: &'a State, i: usize) -> Option<&'a App> { list(ui, &st.apps).get(*st.apps.view.get(i)?) }
/// The file in row `i` of the drawer.
pub fn part(st: &State, i: usize) -> Option<&Part> { st.apps.parts.get(&st.apps.open.as_ref()?.key())?.get(i) }
/// Take out what is on the ignore list by now.
pub fn left_out(ui: &MainWindow, st: &mut State) {
    let left = docnux_core::ignore::now();
    let p = &mut st.apps;
    let stays = |x: &App| !left.app(os::app_id(x)) && os::offered(&os::app_place(x));
    p.all.retain(&stays);
    if let Some(v) = &mut p.gone { v.retain(&stays); }
    for v in p.parts.values_mut() { v.retain(|f| os::offered(&f.path)); }
    let there: HashSet<String> = p.all.iter().chain(p.gone.iter().flatten()).map(|x| x.key()).collect();
    p.picked.retain(|k| there.contains(k));
    if p.open.as_ref().is_some_and(|x| !there.contains(&x.key())) { close_parts(ui, st); }
    filter(ui, st);
}

fn pick(p: &mut Page, k: String, on: bool) { if on { p.picked.insert(k); } else { p.picked.remove(&k); } }

pub fn toggle(ui: &MainWindow, st: &mut State, i: i32) {
    if busy(ui) { return; }
    let len = st.apps.view.len();
    let Some((i, span)) = pick::click(ui, st, i, len) else { return };
    let keys: Vec<String> = { let v = list(ui, &st.apps); st.apps.view.iter().map(|j| v[*j].key()).collect() };
    let to = !st.apps.picked.contains(&keys[i]);
    for j in span { pick(&mut st.apps, keys[j].clone(), to); }
    look(ui, st);
}

pub fn all(ui: &MainWindow, st: &mut State, to: bool) {
    if busy(ui) { return; }
    let keys: Vec<String> = { let v = list(ui, &st.apps); st.apps.view.iter().map(|j| v[*j].key()).collect() };
    // "Clear" means everything, also what a search hides
    if to { for k in keys { pick(&mut st.apps, k, true); } } else { st.apps.picked.clear(); }
    look(ui, st);
}
fn busy(ui: &MainWindow) -> bool { let a = ui.global::<AppState>(); a.get_apps_busy() || a.get_app_working() }

pub fn view(ui: &MainWindow, st: &mut State, v: i32) {
    let a = ui.global::<AppState>();
    let old = a.get_app_view();
    if old == v || a.get_app_working() { return; }
    a.set_app_view(v);
    // an app and the files of another that is gone are two different questions
    if v == GONE || old == GONE { st.apps.picked.clear(); a.set_app_query(ss("")); }
    if v == GONE && st.apps.gone.is_none() { load(ui, st); }
    filter(ui, st);
}

pub fn open_parts(ui: &MainWindow, st: &mut State, i: i32) {
    let Some(x) = st.apps.view.get(i as usize).and_then(|j| list(ui, &st.apps).get(*j)).cloned() else { return };
    let a = ui.global::<AppState>();
    a.set_parts(model(vec![])); a.set_parts_reset(false);
    a.set_parts_title(ss(&x.name)); a.set_parts_sub(ss(os::app_desc(&x)));
    st.apps.open = Some(x);
    a.set_parts_open(true);
    look(ui, st);
}
pub fn close_parts(ui: &MainWindow, st: &mut State) { ui.global::<AppState>().set_parts_open(false); st.apps.open = None; show(ui, st); }

pub fn toggle_part(ui: &MainWindow, st: &mut State, i: i32) {
    let Some(k) = st.apps.open.as_ref().map(|x| x.key()) else { return };
    let Some(f) = st.apps.parts.get_mut(&k).and_then(|v| v.get_mut(i as usize)) else { return };
    f.on = !f.on;
    let on = f.on;
    let path = f.path.clone();
    st.apps.chosen.insert((k, path), on);
    // that switch is for all apps, so one tick does not turn it on
    if on && !with_parts(ui) { toast(ui, st, "Ticked, but leftovers only go along while “Remove leftovers too” is on"); }
    show(ui, st);
}

/// The ticked apps, ready to be removed.
pub fn jobs(ui: &MainWindow, st: &State) -> Vec<Job> {
    let gone = ui.global::<AppState>().get_app_view() == GONE;
    let left = with_parts(ui);
    picked(ui, &st.apps).into_iter().map(|x| Job { app: x.clone(), parts: if left { on(&st.apps, x) } else { vec![] }, reset: gone }).collect()
}
/// The app in the drawer stays, its ticked data goes.
pub fn reset_job(st: &State) -> Option<Job> {
    let app = st.apps.open.clone()?;
    let parts: Vec<Part> = on(&st.apps, &app).into_iter().filter(|p| p.data()).collect();
    (!parts.is_empty()).then_some(Job { app, parts, reset: true })
}

/// What still runs of the apps in the question.
#[derive(Clone, Default)]
pub struct Busy { pub open: Vec<String>, pub sync: Vec<String>, pub helpers: Vec<String>, pub finder: Vec<String> }

fn asked(st: &State) -> Vec<Job> { match &st.pending { Some(Ask::Uninstall(v)) => v.clone(), Some(Ask::Reset(j)) => vec![j.clone()], _ => vec![] } }

/// Keep the question up to date while it is open: an app can be quit, or opened, in the meantime.
pub fn watch(ui: &MainWindow, st: &mut State) {
    show_busy(ui, Busy::default());
    ui.global::<AppState>().set_ask_quitting(false);
    st.ask_ticks = 0;
    if !ui.global::<AppState>().get_mac() || st.cfg.dry_run || asked(st).is_empty() { st.ask_timer.stop(); return; }
    look_busy(st);
    st.ask_timer.start(TimerMode::Repeated, Duration::from_millis(1500), || { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if !a.get_ask_open() { st.ask_timer.stop(); return; }
        // an app that asks about unsaved work can take long, so it can be asked again
        st.ask_ticks += 1;
        if st.ask_ticks > 4 { a.set_ask_quitting(false); }
        look_busy(st);
    }); });
}
fn look_busy(st: &State) {
    let jobs = asked(st);
    std::thread::spawn(move || { let b = os::busy(&jobs); post(move |ui, _| if ui.global::<AppState>().get_ask_open() { show_busy(ui, b); }); });
}
fn show_busy(ui: &MainWindow, b: Busy) {
    let a = ui.global::<AppState>();
    a.set_ask_running_count(b.open.len() as i32);
    a.set_ask_running(ss(names(&b.open))); a.set_ask_sync(ss(names(&b.sync))); a.set_ask_helpers(ss(names(&b.helpers))); a.set_ask_finder(ss(names(&b.finder)));
}
/// The first few, and how many more there are.
fn names(v: &[String]) -> String { if v.len() > 5 { format!("{}, +{}", v[..4].join(", "), v.len() - 4) } else { v.join(", ") } }
pub fn quit(ui: &MainWindow, st: &mut State) {
    ui.global::<AppState>().set_ask_quitting(true);
    st.ask_ticks = 0;
    let jobs = asked(st);
    std::thread::spawn(move || os::quit(&jobs));
}
pub fn reveal(st: &State) { let jobs = asked(st); std::thread::spawn(move || os::reveal(&jobs)); }

/// Takes the jobs themselves: the list can be read anew while the question is open.
pub fn run(ui: &MainWindow, st: &mut State, jobs: Vec<Job>, verb: &'static str) {
    let a = ui.global::<AppState>();
    if a.get_app_working() { return; }
    a.set_app_working(true);
    let d = st.distro.clone(); let cfg = st.cfg.clone();
    std::thread::spawn(move || {
        let done = apps::remove(jobs, &cfg, &d);
        post(move |ui, st| {
            let a = ui.global::<AppState>();
            a.set_app_working(false);
            let good: Vec<&Done> = done.iter().filter(|x| x.ok).collect();
            let sum: u64 = good.iter().map(|x| x.freed).sum();
            st.snd.play(if good.len() == done.len() { sound::Sfx::Success } else if good.is_empty() { sound::Sfx::Error } else { sound::Sfx::Warn });
            // a sentence more is something that the user has to know
            if done.iter().all(|x| x.ok && !x.note.contains(". ")) {
                let what = match &good[..] { [x] => format!("{}: {}", x.name, x.note), v => format!("{} apps {verb}, {}", v.len(), fmt::bytes(sum)) };
                toast(ui, st, &if cfg.dry_run { format!("Dry run: {} would go", fmt::bytes(sum)) } else { what });
            } else {
                let rows = done.iter().map(|x| (x.name.clone(), x.note.clone(), x.ok)).collect();
                show_results(ui, &format!("{} of {} {verb}", good.len(), done.len()), rows);
            }
            if !cfg.dry_run {
                st.apps.picked.clear();
                // `load` reads the files of apps that are gone only while they are shown
                st.apps.gone = None;
                load(ui, st);
            }
        });
    });
}
