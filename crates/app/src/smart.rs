//! Smart Care on a Mac: five parts on one page, each with what it found, and one button for all that have a tick.
//! Only the cleanup has a tick from the start. What needs a password, or moves files of yours, waits for a tick by you.
use crate::*;

// in the order of the page, and of the lists in the settings
pub const CLEANUP: usize = 0;
pub const PROTECTION: usize = 1;
pub const PERFORMANCE: usize = 2;
pub const APPS: usize = 3;
pub const FILES: usize = 4;

/// The cleanup cannot be switched off: without it there would be no page.
fn shown(c: &Config, part: usize) -> bool { part == CLEANUP || c.smart_show[part] }
/// The parts that only look have no tick.
fn ticked(c: &Config, part: usize) -> bool { shown(c, part) && c.smart_tick[part] && part != PROTECTION && part != APPS }

/// A list is being made or worked on that the button would use.
fn busy(ui: &MainWindow) -> bool {
    let a = ui.global::<AppState>();
    a.get_smart_busy() || matches!(a.get_scan_state(), 1 | 3) || a.get_dupe_busy() || a.get_moving() || a.get_care_busy()
}

pub fn show(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    a.set_smart_on(model((0..5).map(|i| ticked(&st.cfg, i)).collect()));
    a.set_smart_show(model((0..5).map(|i| shown(&st.cfg, i)).collect()));
}

/// Look at every part. This only reads.
pub fn scan(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    if busy(ui) { return; }
    a.set_smart_done(true); a.set_smart_list(false);
    start_scan(ui, st);
    if shown(&st.cfg, PROTECTION) { protection(ui); }
    if shown(&st.cfg, PERFORMANCE) { care::open(); }
    if shown(&st.cfg, APPS) { start_updates(ui, st, false); }
    if shown(&st.cfg, FILES) { copies::downloads(ui, st); }
}

/// The settings that protect the Mac, and with ClamAV the places where unwanted programs arrive.
fn protection(ui: &MainWindow) {
    let a = ui.global::<AppState>();
    if a.get_guard_busy() { return; }
    a.set_guard_busy(true);
    std::thread::spawn(|| {
        let (bad, good, lost) = os::security();
        let places = if malware::clamav_available() { os::quick_places() } else { vec![] };
        post(move |ui, st| {
            let a = ui.global::<AppState>();
            a.set_guard_busy(false); a.set_guard_done(true); a.set_guard_bad(bad as i32); a.set_guard_good(good as i32); a.set_guard_lost(lost as i32);
            if !places.is_empty() { start_malware(ui, st, places, false); }
        });
    });
}

pub fn toggle(ui: &MainWindow, st: &mut State, i: i32) {
    let i = i as usize;
    if busy(ui) || i >= 5 { return; }
    st.cfg.smart_tick[i] = !st.cfg.smart_tick[i]; st.cfg.save();
    show(ui, st);
    receipt(ui, st);
}

pub fn switch(ui: &MainWindow, st: &mut State, i: i32, on: bool) {
    let Some(x) = st.cfg.smart_show.get_mut(i as usize) else { return };
    *x = on; st.cfg.save();
    show(ui, st);
}

/// Open the page that shows what a part found.
pub fn review(ui: &MainWindow, st: &mut State, i: i32) {
    let a = ui.global::<AppState>();
    match i as usize {
        CLEANUP => { a.set_smart_list(true); st.last_click = None; receipt(ui, st); }
        PROTECTION if a.get_mal_rows().row_count() > 0 || (a.get_guard_bad() == 0 && a.get_mal_available()) => nav(ui, st, 14),
        PROTECTION => { nav(ui, st, 12); if !a.get_doctor_done() { start_doctor(ui, st); } }
        PERFORMANCE => nav(ui, st, 16),
        APPS => nav(ui, st, 15),
        _ => { copies::tab(ui, st, false); nav(ui, st, 3); }
    }
}
/// Back from the list to the cards.
pub fn back(ui: &MainWindow, st: &mut State) { ui.global::<AppState>().set_smart_list(false); st.last_click = None; receipt(ui, st); }

/// What the button will do, for the receipt: names and what they add up to.
pub fn lines(ui: &MainWindow, st: &State) -> Vec<(String, String)> {
    let a = ui.global::<AppState>();
    let name = |i: usize| a.get_smart_names().row_data(i).unwrap_or_default().to_string();
    let mut v = vec![];
    let mut sum = 0;
    if ticked(&st.cfg, CLEANUP) { let (b, n) = totals(st, 2); if n > 0 { sum += b; v.push((name(CLEANUP), fmt::bytes(b))); } }
    if ticked(&st.cfg, FILES) { let (b, n) = st.dupes.picked().fold((0, 0), |(b, n), f| (b + f.bytes, n + 1)); if n > 0 { sum += b; v.push((name(FILES), fmt::bytes(b))); } }
    if ticked(&st.cfg, PERFORMANCE) { v.extend(care::ticked(ui).iter().filter_map(|i| a.get_care_names().row_data(*i)).map(|n| (n.to_string(), String::new()))); }
    a.set_smart_count(v.len() as i32); a.set_smart_total(ss(fmt::bytes(sum)));
    v
}

struct Work { rules: Vec<Finding>, copies: Vec<clean::Duplicate>, seen: i64, tasks: Vec<usize> }

pub fn run(ui: &MainWindow, st: &mut State) {
    if busy(ui) { return; }
    let on = |i: usize| ticked(&st.cfg, i);
    let w = Work {
        rules: if on(CLEANUP) { picked(st, 2) } else { vec![] },
        copies: if on(FILES) { st.dupes.jobs() } else { vec![] }, seen: st.dupes.at,
        tasks: if on(PERFORMANCE) { care::ticked(ui) } else { vec![] },
    };
    if w.rules.is_empty() && w.copies.is_empty() && w.tasks.is_empty() { return; }
    // One question for all of it. A second one in the same place could be answered by a double click on the first
    let (far, dry) = (far(&w.rules), st.cfg.dry_run);
    let snaps = w.tasks.contains(&care::SNAPSHOTS) && !dry;
    let run = move |ui: &MainWindow, st: &mut State| go(ui, st, w);
    if far > 0 && !dry { ask(ui, st, 7, "", Ask::Files(far, Box::new(run))); ui.global::<AppState>().set_ask_snaps(snaps); }
    else if snaps { ask(ui, st, 8, "", Ask::Files(1, Box::new(run))) } else { run(ui, st) }
}

fn go(ui: &MainWindow, st: &mut State, w: Work) {
    if busy(ui) { toast(ui, st, BUSY); return; }
    let a = ui.global::<AppState>();
    let (cfg, d, dry) = (st.cfg.clone(), st.distro.clone(), st.cfg.dry_run);
    // each list is locked on its own page as well
    let (rules, copies, tasks) = (!w.rules.is_empty(), !w.copies.is_empty(), !w.tasks.is_empty());
    a.set_smart_busy(true);
    if rules { a.set_scan_state(3); }
    if copies { a.set_moving(true); }
    if tasks { a.set_care_busy(true); }
    std::thread::spawn(move || {
        let r = rules.then(|| clean::clean(&w.rules.iter().collect::<Vec<_>>(), &cfg, &d, "Cleanup", &|_| {}));
        let c = copies.then(|| clean::trash_duplicates(&w.copies, w.seen, &cfg, "Duplicates"));
        let t = tasks.then(|| care::work(&w.tasks, dry));
        let info = tasks.then(os::care_info);
        post(move |ui, st| {
            let a = ui.global::<AppState>();
            a.set_smart_busy(false);
            if rules { a.set_scan_state(2); }
            if copies { a.set_moving(false); }
            if tasks { a.set_care_busy(false); }
            if let Some(i) = info { care::show(ui, i); }
            let name = |i: usize| a.get_smart_names().row_data(i).unwrap_or_default().to_string();
            let mut rows = vec![];
            let (mut freed, mut held) = (0, 0);
            for (i, rep) in [(CLEANUP, &r), (FILES, &c)] {
                let Some(rep) = rep else { continue };
                freed += rep.freed; held += rep.quarantined;
                rows.push((name(i), report_msg(rep, dry), rep.errors.is_empty()));
                rows.extend(stayed(rep));
            }
            match t {
                Some(Ok(v)) => rows.extend(v.into_iter().map(|(i, r)| (a.get_care_names().row_data(i).unwrap_or_default().to_string(), r.clone().unwrap_or_else(|e| e), r.is_ok()))),
                Some(Err(e)) => rows.push((name(PERFORMANCE), e, false)),
                None => {}
            }
            let good = rows.iter().all(|r| r.2);
            if !dry && freed > 0 { st.cfg.total_freed += freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, freed); }
            // what is in Quarantine still takes up room
            if !dry && freed > held { st.flash = Some(fmt::bytes(freed - held)); }
            if copies && !dry { copies::forget_gone(ui, st); }
            st.snd.play(if good { sound::Sfx::Success } else { sound::Sfx::Warn });
            show_results(ui, if dry { "Dry run: nothing was changed" } else if good { "Smart Care is done" } else { "Smart Care is done, but not everything worked" }, rows);
            if !dry && (rules || copies) { start_scan(ui, st); } else { refresh(ui, st); }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_cleanup_is_ticked_at_first() {
        let c = Config::default();
        assert_eq!((0..5).filter(|i| ticked(&c, *i)).collect::<Vec<_>>(), [CLEANUP]);
        assert!((0..5).all(|i| shown(&c, i)));
    }
    #[test]
    fn a_part_that_is_off_or_only_looks_never_runs() {
        let mut c = Config { smart_tick: [true; 5], ..Config::default() };
        assert_eq!((0..5).filter(|i| ticked(&c, *i)).collect::<Vec<_>>(), [CLEANUP, PERFORMANCE, FILES]);
        c.smart_show = [false; 5];
        assert_eq!((0..5).filter(|i| ticked(&c, *i)).collect::<Vec<_>>(), [CLEANUP]);
    }
}
