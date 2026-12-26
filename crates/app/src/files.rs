//! A list of files with ticks: Large & Old Files, and Media & Downloads. A file stays ticked while a search hides it.
use crate::*;

pub struct File { pub path: PathBuf, pub bytes: u64, pub age: f32, pub sub: String, pub icon: i32, pub on: bool }

#[derive(Default)]
pub struct Files {
    pub all: Vec<File>,
    /// Rows on the page, as places in `all`.
    view: Vec<usize>,
    /// When the list was made.
    pub at: i64,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Which { Large, Media }
use Which::*;

pub fn name(p: &std::path::Path) -> String { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }

/// The order of a list: by size, by name, or what lies there the longest first.
pub fn order(v: &mut [usize], by: i32, bytes: impl Fn(usize) -> u64, name: impl Fn(usize) -> String, age: impl Fn(usize) -> f32) {
    match by { 1 => v.sort_by_cached_key(|i| name(*i).to_lowercase()), 2 => v.sort_by(|a, b| age(*b).total_cmp(&age(*a))), _ => v.sort_by_key(|i| std::cmp::Reverse(bytes(*i))) }
}

impl Files {
    fn sort(&mut self, q: &str, by: i32) {
        let q = q.trim().to_lowercase();
        let mut v: Vec<usize> = (0..self.all.len()).filter(|i| { let f = &self.all[*i]; q.is_empty() || name(&f.path).to_lowercase().contains(&q) || f.sub.to_lowercase().contains(&q) }).collect();
        order(&mut v, by, |i| self.all[i].bytes, |i| name(&self.all[i].path), |i| self.all[i].age);
        self.view = v;
    }
    pub fn picked(&self) -> impl Iterator<Item = &File> { self.all.iter().filter(|f| f.on) }
    /// The file in row `i` of the page.
    pub fn row(&self, i: usize) -> Option<&File> { self.view.get(i).and_then(|i| self.all.get(*i)) }
}

pub fn of(st: &mut State, w: Which) -> &mut Files { match w { Large => &mut st.large, Media => &mut st.media } }
fn busy(ui: &MainWindow, w: Which) -> bool { let a = ui.global::<AppState>(); a.get_moving() || match w { Large => a.get_large_busy(), Media => a.get_media_busy() } }

/// Put the search and the order to work, and show the result.
pub fn show(ui: &MainWindow, st: &mut State, w: Which) {
    let a = ui.global::<AppState>();
    let (q, by) = match w { Large => (a.get_large_query(), a.get_large_sort()), Media => (a.get_media_query(), a.get_media_sort()) };
    st.last_click = None;
    of(st, w).sort(&q, by);
    totals(ui, st, w);
}

/// Bring the ticks, what they add up to and the receipt up to date.
fn totals(ui: &MainWindow, st: &mut State, w: Which) {
    let a = ui.global::<AppState>();
    let l = of(st, w);
    let rows = l.view.iter().map(|i| { let f = &l.all[*i]; FileRow { name: ss(name(&f.path)), sub: ss(&f.sub), size: ss(fmt::bytes(f.bytes)), age: ss(fmt::age(f.age)), checked: f.on, icon: f.icon } }).collect();
    let (n, sum) = (l.picked().count() as i32, ss(fmt::bytes(l.picked().map(|f| f.bytes).sum())));
    let (all, total) = (l.all.len() as i32, ss(fmt::bytes(l.all.iter().map(|f| f.bytes).sum())));
    match w {
        Large => { if let Some(m) = sync(a.get_large(), rows) { a.set_large(m); } a.set_large_sel_count(n); a.set_large_sel_text(sum); a.set_large_count(all); a.set_large_total(total); }
        Media => { if let Some(m) = sync(a.get_media(), rows) { a.set_media(m); } a.set_media_sel_count(n); a.set_media_sel_text(sum); a.set_media_count(all); a.set_media_total(total); }
    }
    receipt(ui, st);
}

pub fn scan(ui: &MainWindow, st: &mut State, w: Which) {
    let a = ui.global::<AppState>();
    if busy(ui, w) { return; }
    *of(st, w) = Files { at: fmt::now(), ..Files::default() };
    match w { Large => { a.set_large_busy(true); a.set_large_query(ss("")); } Media => { a.set_media_busy(true); a.set_media_query(ss("")); } }
    show(ui, st, w);
    let (min, old) = (st.cfg.large_min_mb * 1024 * 1024, st.cfg.artifact_days as f32);
    std::thread::spawn(move || {
        let place = |p: &std::path::Path| p.parent().map(tilde).unwrap_or_default();
        let v: Vec<File> = match w {
            Large => lens::largest(&[paths::home()], min, 150, fmt::now()).into_iter().map(|b| File { sub: place(&b.path), icon: file_icon(&name(&b.path)), bytes: b.bytes, age: b.mtime_days, on: false, path: b.path }).collect(),
            Media => media::scan(30.0f32.min((old / 3.0).max(14.0)), 14.0, old.max(30.0)).into_iter().map(|b| File { sub: format!("{}, {}", b.kind.label(), place(&b.path)),
                icon: if b.path.is_dir() { ic::FOLDER } else { file_icon(&name(&b.path)) }, bytes: b.bytes, age: b.age_days, on: false, path: b.path }).collect(),
        };
        post(move |ui, st| {
            of(st, w).all = v;
            let a = ui.global::<AppState>();
            match w { Large => { a.set_large_busy(false); a.set_large_done(true); } Media => { a.set_media_busy(false); a.set_media_done(true); } }
            show(ui, st, w);
        });
    });
}

pub fn toggle(ui: &MainWindow, st: &mut State, w: Which, i: i32) {
    if busy(ui, w) { return; }
    let len = of(st, w).view.len();
    let Some((i, span)) = pick::click(ui, st, i, len) else { return };
    let l = of(st, w);
    let to = !l.all[l.view[i]].on;
    for j in span { l.all[l.view[j]].on = to; }
    totals(ui, st, w);
}

pub fn all(ui: &MainWindow, st: &mut State, w: Which, to: bool) {
    if busy(ui, w) { return; }
    let l = of(st, w);
    // "Clear" means everything, also what a search hides
    if to { for i in &l.view { l.all[*i].on = true; } } else { for f in &mut l.all { f.on = false; } }
    totals(ui, st, w);
}

pub fn clean(ui: &MainWindow, st: &mut State, w: Which) {
    let l = of(st, w);
    let (list, seen): (Vec<(PathBuf, u64)>, i64) = (l.picked().map(|f| (f.path.clone(), f.bytes)).collect(), l.at);
    if list.is_empty() || busy(ui, w) { return; }
    let dry = st.cfg.dry_run;
    let label = match w { Large => "Large files", Media => "Media & downloads" };
    unless_for_good(ui, st, list.len(), move |ui, st| run_trash(ui, st, move |cfg| clean::trash_seen(&list, seen, cfg, label), move |ui, st, rep| {
        report(ui, st, &rep, dry);
        if dry { return; }
        st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed);
        let l = of(st, w);
        l.all.retain(|f| !f.on || !gone(&f.path));
        for f in &mut l.all { f.on = false; }
        show(ui, st, w);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_search_hides_and_an_order_moves() {
        let f = |p: &str, bytes, age| File { path: p.into(), bytes, age, sub: "~/Downloads".into(), icon: 0, on: false };
        let mut l = Files { all: vec![f("/b.mov", 5, 1.0), f("/A.zip", 9, 3.0), f("/c.mov", 7, 2.0)], ..Files::default() };
        l.sort("", 0); assert_eq!(l.view, [1, 2, 0]);
        l.sort("", 1); assert_eq!(l.view, [1, 0, 2]);
        l.sort("", 2); assert_eq!(l.view, [1, 2, 0]);
        l.sort(" MOV", 0); assert_eq!(l.view, [2, 0]);
        l.sort("downloads", 0); assert_eq!(l.view.len(), 3);
        l.all[1].on = true;
        l.sort("mov", 0);
        assert_eq!(l.picked().count(), 1);
        assert_eq!(l.row(0).unwrap().path, PathBuf::from("/c.mov"));
        assert!(l.row(2).is_none());
    }
}
