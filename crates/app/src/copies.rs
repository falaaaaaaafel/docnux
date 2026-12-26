//! The Duplicates page: files that are the same, and photos that look alike, in groups. One of each group always stays.
use crate::*;
use slint::Image;
use std::ops::RangeInclusive;

#[derive(Clone, Default)]
pub struct File {
    pub path: PathBuf, pub bytes: u64, pub on: bool,
    /// The one the scan would keep.
    pub keep: bool,
    /// Of a photo: a small copy, and its size in points.
    pub pic: Option<Image>, pub size: (u32, u32),
}
/// The same as it comes from the scan: a picture for the window can only be made by the thread that draws it.
pub struct Photo { pub path: PathBuf, pub bytes: u64, pub keep: bool, pub size: (u32, u32), pub small: Option<(u32, u32, Vec<u8>)> }
#[derive(Default)]
pub struct Groups {
    pub all: Vec<Vec<File>>,
    /// Rows on the page: a group, and which of its files. `None` is the heading.
    view: Vec<(usize, Option<usize>)>,
    pub at: i64,
    done: bool,
    /// Only Downloads was looked at, for Smart Care.
    part: bool,
    /// Groups that found no place in the list, and what they waste.
    more: (usize, u64),
    /// Folders that DocMac may not look into.
    shut: String,
}
/// More groups than anyone looks through.
const MOST: usize = 400;
/// The list of the tab that is open.
pub fn now(st: &State) -> &Groups { if st.photos_open { &st.photos } else { &st.dupes } }
fn list(st: &mut State) -> &mut Groups { if st.photos_open { &mut st.photos } else { &mut st.dupes } }

fn wasted(g: &[File]) -> u64 { g.iter().filter(|f| !f.keep).map(|f| f.bytes).sum() }
fn first(g: &[File]) -> &File { g.iter().find(|f| f.keep).unwrap_or(&g[0]) }

impl Groups {
    fn sort(&mut self, q: &str, by: i32) {
        let q = q.trim().to_lowercase();
        let mut v: Vec<usize> = (0..self.all.len()).filter(|i| q.is_empty() || self.all[*i].iter().any(|f| tilde(&f.path).to_lowercase().contains(&q))).collect();
        files::order(&mut v, by, |i| wasted(&self.all[i]), |i| files::name(&first(&self.all[i]).path), |_| 0.0);
        self.view = v.into_iter().flat_map(|g| std::iter::once((g, None)).chain((0..self.all[g].len()).map(move |f| (g, Some(f))))).collect();
    }
    pub fn picked(&self) -> impl Iterator<Item = &File> { self.all.iter().flatten().filter(|f| f.on) }
    pub fn row(&self, i: usize) -> Option<&File> { let (g, f) = *self.view.get(i)?; f.map(|f| &self.all[g][f]) }
    /// Tick the rows in `span`, but never the last file of a group. Returns false when something had to stay without a tick.
    fn tick(&mut self, span: RangeInclusive<usize>, to: bool) -> bool {
        let mut all = true;
        for r in span {
            let Some(&(g, Some(f))) = self.view.get(r) else { continue };
            if self.all[g][f].on == to { continue; }
            if to && self.all[g].iter().filter(|f| !f.on).count() <= 1 { all = false; continue; }
            self.all[g][f].on = to;
        }
        all
    }
    /// The ticked files, each with those of its group that have no tick.
    pub fn jobs(&self) -> Vec<clean::Duplicate> {
        self.all.iter().flat_map(|g| { let stays: Vec<(PathBuf, u64)> = g.iter().filter(|f| !f.on).map(|f| (f.path.clone(), f.bytes)).collect(); g.iter().filter(|f| f.on).map(move |f| clean::Duplicate { path: f.path.clone(), bytes: f.bytes, stays: stays.clone() }) }).collect()
    }
    /// Drop files that `gone` names, and groups that are down to one: that is no duplicate any more.
    pub fn drop(&mut self, gone: impl Fn(&File) -> bool) {
        for g in &mut self.all { g.retain(|f| !gone(f)); }
        self.all.retain(|g| g.len() > 1);
        for g in &mut self.all {
            if !g.iter().any(|f| f.keep) { let i = g.iter().position(|f| !f.on).unwrap_or(0); g[i].keep = true; }
            // the one without a tick can be the one that went
            if g.iter().all(|f| f.on) { for f in g.iter_mut() { f.on &= !f.keep; } }
        }
    }
}

fn busy(ui: &MainWindow) -> bool { let a = ui.global::<AppState>(); a.get_dupe_busy() || a.get_moving() }

/// Put the search and the order to work, and show the result.
pub fn show(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    st.last_click = None;
    list(st).sort(&a.get_dupe_query(), a.get_dupe_sort());
    a.set_dupe_done(now(st).done); a.set_dupe_part(now(st).part);
    totals(ui, st);
}

fn totals(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let photos = st.photos_open;
    let d = now(st);
    let rows = d.view.iter().map(|(g, f)| {
        let v = &d.all[*g];
        match f {
            None => { let n = files::name(&first(v).path); DupRow { kind: 0, icon: file_icon(&n), title: ss(n), sub: ss(""), copies: v.len() as i32, size: ss(fmt::bytes(wasted(v))), checked: false, keep: false, last: false, photo: photos, pic: Image::default() } }
            Some(i) => { let f = &v[*i]; DupRow { kind: 1, title: ss(if photos { files::name(&f.path) } else { String::new() }), sub: ss(if photos { format!("{} × {} · {}", f.size.0, f.size.1, tilde(f.path.parent().unwrap_or(&f.path))) } else { tilde(&f.path) }), copies: 0, size: ss(fmt::bytes(f.bytes)), checked: f.on, keep: f.keep, icon: 0, last: i + 1 == v.len(), photo: photos, pic: f.pic.clone().unwrap_or_default() } }
        }
    }).collect();
    if let Some(m) = sync(a.get_dupes(), rows) { a.set_dupes(m); }
    a.set_dupe_groups((d.all.len() + d.more.0) as i32); a.set_dupe_wasted(ss(fmt::bytes(d.all.iter().map(|g| wasted(g)).sum::<u64>() + d.more.1)));
    a.set_dupe_shut(ss(&d.shut));
    a.set_dupe_sel_text(ss(fmt::bytes(d.picked().map(|f| f.bytes).sum()))); a.set_dupe_sel_count(d.picked().count() as i32);
    let d = &st.dupes;
    a.set_files_done(d.done); a.set_files_part(d.part); a.set_files_found((d.all.len() + d.more.0) as i32); a.set_files_shut(ss(&d.shut));
    a.set_files_count(d.picked().count() as i32); a.set_files_text(ss(fmt::bytes(d.picked().map(|f| f.bytes).sum())));
    receipt(ui, st);
}

pub fn scan(ui: &MainWindow, st: &mut State) { look(ui, st, roots(), false); }
/// For Smart Care: the same files in Downloads. A list of all your folders is worth more, so that one stays.
pub fn downloads(ui: &MainWindow, st: &mut State) {
    if busy(ui) || (st.dupes.done && !st.dupes.part) { return; }
    tab(ui, st, false);
    look(ui, st, vec![paths::home().join("Downloads")], true);
}

fn look(ui: &MainWindow, st: &mut State, places: Vec<PathBuf>, part: bool) {
    let a = ui.global::<AppState>();
    if busy(ui) { return; }
    let photos = st.photos_open;
    // on a Mac a copy without a tick stays without one: the next scan is no reason to take it after all
    let off: HashSet<PathBuf> = if a.get_mac() { now(st).all.iter().flatten().filter(|f| !f.on).map(|f| f.path.clone()).collect() } else { HashSet::new() };
    *list(st) = Groups { at: fmt::now(), part, ..Groups::default() };
    a.set_dupe_busy(true); a.set_dupe_query(ss(""));
    show(ui, st);
    let pr = Arc::new(dupes::Progress::default()); st.dup_prog = pr.clone();
    let p2 = pr.clone();
    st.dup_timer.start(TimerMode::Repeated, Duration::from_millis(150), move || { ctx(|ui, _| {
        let a = ui.global::<AppState>();
        a.set_dupe_phase(p2.phase.load(Ordering::Relaxed) as i32); a.set_dupe_scanned(p2.scanned.load(Ordering::Relaxed) as i32);
    }); });
    let min = st.cfg.dup_min_kb * 1024;
    std::thread::spawn(move || {
        // the first look can wait for an answer to macOS
        let no: Vec<String> = if photos { os::photo_places() } else { places.clone() }.iter().filter(|p| std::fs::read_dir(p).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)).map(|p| files::name(p)).collect();
        let mut more = (0, 0);
        let v: Vec<Vec<Photo>> = if photos { os::photos(&pr) } else {
            let mut found = dupes::find(&places, min, &pr);
            let rest = found.split_off(found.len().min(MOST));
            more = (rest.len(), rest.iter().map(|g| g.size * (g.files.len() as u64 - 1)).sum());
            found.into_iter().map(|g| { let (bytes, keep) = (g.size, g.keep); g.files.into_iter().enumerate().map(|(i, f)| Photo { path: f.path, bytes, keep: i == keep, size: (0, 0), small: None }).collect() }).collect()
        };
        post(move |ui, st| {
            st.dup_timer.stop();
            let pic = |(w, h, b): (u32, u32, Vec<u8>)| (b.len() == w as usize * h as usize * 4).then(|| Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(&b, w, h)));
            let d = list(st);
            // no photo is ticked: which of two is the better one is up to you
            d.all = v.into_iter().map(|g| g.into_iter().map(|p| File { bytes: p.bytes, on: !photos && !p.keep && !off.contains(&p.path), path: p.path, keep: p.keep, pic: p.small.and_then(pic), size: p.size }).collect()).collect();
            d.done = true; d.more = more; d.shut = no.join(", ");
            ui.global::<AppState>().set_dupe_busy(false);
            show(ui, st);
        });
    });
}

/// Open the other tab.
pub fn tab(ui: &MainWindow, st: &mut State, photos: bool) {
    if busy(ui) { return; }
    let a = ui.global::<AppState>();
    st.photos_open = photos;
    a.set_dupe_tab(photos as i32); a.set_dupe_query(ss(""));
    show(ui, st);
}

/// Where your own files are.
fn roots() -> Vec<PathBuf> {
    let home = paths::home();
    let v: Vec<PathBuf> = ["Documents", "Downloads", "Pictures", "Music", "Videos", "Movies", "Desktop", "Dokumen", "Unduhan", "Gambar", "Musik"].iter().map(|d| home.join(d)).filter(|p| p.is_dir()).collect();
    if v.is_empty() { vec![home] } else { v }
}

pub fn toggle(ui: &MainWindow, st: &mut State, i: i32) {
    if busy(ui) { return; }
    let len = now(st).view.len();
    let Some((i, span)) = pick::click(ui, st, i, len) else { return };
    let Some(f) = now(st).row(i) else { return };
    let to = !f.on;
    if !list(st).tick(span, to) { toast(ui, st, "One of each always stays"); }
    totals(ui, st);
}

pub fn all(ui: &MainWindow, st: &mut State, to: bool) {
    if busy(ui) { return; }
    // all of them, except the copy that the scan chose to keep. "Clear" also reaches what a search hides
    let d = list(st);
    if to { let v = d.view.clone(); for (g, f) in v { if let Some(f) = f { let f = &mut d.all[g][f]; f.on = !f.keep; } } } else { for f in d.all.iter_mut().flatten() { f.on = false; } }
    totals(ui, st);
}

pub fn clean(ui: &MainWindow, st: &mut State) {
    let photos = st.photos_open;
    let (list, seen, dry) = (now(st).jobs(), now(st).at, st.cfg.dry_run);
    if list.is_empty() || busy(ui) { return; }
    unless_for_good(ui, st, list.len(), move |ui, st| run_trash(ui, st, move |cfg| clean::trash_duplicates(&list, seen, cfg, if photos { "Similar photos" } else { "Duplicates" }), move |ui, st, rep| {
        report(ui, st, &rep, dry);
        if dry { return; }
        st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed);
        forget_gone(ui, st);
    }));
}
/// Drop what is no longer there. It can stand in both lists.
pub fn forget_gone(ui: &MainWindow, st: &mut State) {
    for d in [&mut st.dupes, &mut st.photos] {
        d.drop(|f| gone(&f.path));
        // there are more, which only a new scan can list
        if d.all.is_empty() && d.more.0 > 0 { d.done = false; d.more = (0, 0); }
    }
    show(ui, st);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn groups(v: &[&[(&str, bool)]]) -> Groups {
        let mut g = Groups { all: v.iter().map(|g| g.iter().enumerate().map(|(i, (p, on))| File { path: p.into(), bytes: 7, on: *on, keep: i == 0, ..File::default() }).collect()).collect(), ..Groups::default() };
        g.sort("", 0);
        g
    }
    fn on(g: &Groups) -> Vec<bool> { g.all.iter().flatten().map(|f| f.on).collect() }

    #[test]
    fn each_copy_knows_what_stays() {
        let v = groups(&[&[("/a", true), ("/b", false), ("/c", true)], &[("/d", false), ("/e", true)]]).jobs();
        let got: Vec<(&str, Vec<&str>)> = v.iter().map(|d| (d.path.to_str().unwrap(), d.stays.iter().map(|p| p.0.to_str().unwrap()).collect())).collect();
        assert_eq!(got, [("/a", vec!["/b"]), ("/c", vec!["/b"]), ("/e", vec!["/d"])]);
    }

    #[test]
    fn one_copy_always_stays() {
        let mut g = groups(&[&[("/a", false), ("/b", false), ("/c", false)], &[("/d", false), ("/e", false)]]);
        // rows: heading, a, b, c, heading, d, e
        assert!(!g.tick(0..=6, true));
        assert_eq!(on(&g), [true, true, false, true, false]);
        // the one that stays can be another one
        assert!(g.tick(1..=1, false));
        assert!(g.tick(3..=3, true));
        assert_eq!(on(&g), [false, true, true, true, false]);
        assert!(!g.tick(1..=1, true));
        assert!(g.tick(0..=6, false));
        assert_eq!(on(&g), [false; 5]);
    }

    #[test]
    fn what_went_leaves_no_group_of_one() {
        let mut g = groups(&[&[("/a", false), ("/b", true), ("/c", true)], &[("/d", false), ("/e", true)]]);
        g.drop(|f| ["/b", "/e"].contains(&f.path.to_str().unwrap()));
        assert_eq!((g.all.len(), on(&g)), (1, vec![false, true]));
        // the copy that was to stay went: another one takes its place, without a tick
        let mut g = groups(&[&[("/a", false), ("/b", true), ("/c", true)]]);
        g.drop(|f| f.path.to_str() == Some("/a"));
        assert_eq!(on(&g), [false, true]);
        assert!(g.all[0][0].keep);
    }

    #[test]
    fn a_search_shows_whole_groups() {
        let mut g = groups(&[&[("/x/a.png", false), ("/y/a.png", true)], &[("/z/b.png", false), ("/z/c.png", true)]]);
        g.sort("/Y/", 0);
        assert_eq!(g.view, [(0, None), (0, Some(0)), (0, Some(1))]);
        assert_eq!(g.picked().count(), 2);
    }
}
