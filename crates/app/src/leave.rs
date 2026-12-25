//! What a right-click on a row does: show it in Finder, look inside, or leave it alone from now on (macOS).
use crate::*;
use docnux_core::ignore::{self, Entry, Kind};

/// The lists a row can be in, as `AppState.act` numbers them.
const LARGE: i32 = 0;
const MEDIA: i32 = 1;
const COPIES: i32 = 2;
const APPS: i32 = 3;
const PARTS: i32 = 4;
const DETAILS: i32 = 5;

/// The place of a row, and what goes on the ignore list for it.
fn row(ui: &MainWindow, st: &State, list: i32, i: usize) -> Option<(PathBuf, Entry)> {
    let path = |p: &PathBuf| Some((p.clone(), Entry { kind: Kind::Path, id: p.to_str()?.into(), name: files::name(p) }));
    match list {
        LARGE => path(&st.large.row(i)?.path),
        MEDIA => path(&st.media.row(i)?.path),
        COPIES => path(&copies::now(st).row(i)?.path),
        APPS => { let a = uninst::row_app(ui, st, i)?; let (id, p) = (os::app_id(a), os::app_place(a)); if id.contains('.') { Some((p, Entry { kind: Kind::App, id: id.into(), name: a.name.clone() })) } else { path(&p) } }
        PARTS => path(&uninst::part(st, i)?.path),
        DETAILS => match &st.findings.iter().find(|f| f.id == st.sheet)?.items.get(i)?.target { scan::Target::Path(p) => path(p), _ => None },
        _ => None,
    }
}

/// `what`: 0 show in Finder, 1 look inside, 2 leave alone.
pub fn act(ui: &MainWindow, st: &mut State, list: i32, i: i32, what: i32) {
    let Some((p, e)) = usize::try_from(i).ok().and_then(|i| row(ui, st, list, i)) else { return };
    match what { 0 => os::reveal_file(&p), 1 => os::look(&p), _ => add(ui, st, vec![e]) }
}
/// A whole line of the scan.
pub fn rule(ui: &MainWindow, st: &mut State, id: &str) {
    let Some(f) = st.findings.iter().find(|f| f.id == id) else { return };
    let e = Entry { kind: Kind::Rule, id: f.id.clone(), name: f.name.clone() };
    add(ui, st, vec![e]);
}

pub fn add(ui: &MainWindow, st: &mut State, v: Vec<Entry>) {
    if v.is_empty() { return; }
    // a cleanup has its list already
    if moving(ui) || ui.global::<AppState>().get_scan_state() == 3 || ui.global::<AppState>().get_app_working() { toast(ui, st, "Not added, because something is being removed right now. Try again in a moment"); return; }
    let what = if let [e] = &v[..] { e.name.clone() } else { format!("{} items", v.len()) };
    for e in v { if let Err(e) = ignore::add(e) { toast(ui, st, &format!("Not added: {e}")); return; } }
    show(ui);
    toast(ui, st, &format!("{what} is left alone from now on. Settings has the list"));
    // the lists on the pages follow at once
    st.large.all.retain(|f| os::offered(&f.path));
    st.media.all.retain(|f| os::offered(&f.path));
    for d in [&mut st.dupes, &mut st.photos] { d.drop(|f| !os::offered(&f.path)); }
    let left = ignore::now();
    st.findings.retain_mut(|f| {
        let n = f.items.len();
        f.items.retain(|i| match &i.target { scan::Target::Path(p) => os::offered(p), _ => true });
        scan::keep_whole(&mut f.items);
        if left.any_app(&f.procs) { return false; }
        f.bytes = f.items.iter().map(|i| i.bytes).sum(); f.files = f.items.iter().map(|i| i.files).sum();
        !left.rule(&f.id) && (n == 0 || !f.items.is_empty())
    });
    let there: HashSet<String> = st.findings.iter().map(|f| f.id.clone()).collect();
    st.selected.retain(|id| there.contains(id));
    let a = ui.global::<AppState>();
    if !there.contains(&st.sheet) { a.set_sheet_open(false); } else if a.get_sheet_open() { details(ui, st); }
    files::show(ui, st, files::Which::Large);
    files::show(ui, st, files::Which::Media);
    copies::show(ui, st);
    uninst::left_out(ui, st);
    refresh(ui, st);
}

/// The list in Settings.
pub fn show(ui: &MainWindow) {
    let a = ui.global::<AppState>();
    let l = ignore::now();
    a.set_left_broken(l.broken);
    a.set_left(model(l.entries.iter().map(|e| LeftRow { name: ss(&e.name), kind: e.kind as i32, place: ss(match e.kind { Kind::Path => std::path::Path::new(&e.id).parent().map(tilde).unwrap_or_default(), Kind::App => e.id.clone(), Kind::Rule => String::new() }) }).collect()));
}
pub fn remove(ui: &MainWindow, st: &mut State, i: i32) {
    let Some(e) = ignore::now().entries.get(i as usize).cloned() else { return };
    match ignore::remove(std::slice::from_ref(&e)) { Ok(()) => toast(ui, st, &format!("{} shows up again in the next scan", e.name)), Err(e) => toast(ui, st, &format!("Failed: {e}")) }
    show(ui);
}
pub fn clear(ui: &MainWindow, st: &mut State) {
    if let Err(e) = ignore::clear() { toast(ui, st, &format!("Failed: {e}")); }
    show(ui);
}
/// Files and folders that were picked in the dialog of macOS.
pub fn picked(v: Vec<PathBuf>) {
    post(move |ui, st| { let v = v.iter().filter_map(|p| ignore::path(p)).collect(); add(ui, st, v); });
}
