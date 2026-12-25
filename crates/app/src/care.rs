//! The Maintenance page: small repairs that macOS does itself, after one question for the password.
use crate::*;

/// What the page shows about each task, in the order of the page.
#[derive(Default)]
pub struct Info { /// When it was last done
    pub last: Vec<Option<i64>>, pub snapshots: Option<usize> }

/// The snapshots are counted anew each time the page opens, away from the window.
pub fn open() { std::thread::spawn(|| { let i = os::care_info(); post(move |ui, _| show(ui, i)); }); }
pub fn show(ui: &MainWindow, i: Info) {
    let a = ui.global::<AppState>();
    let now = fmt::now();
    a.set_care_last(model(i.last.iter().map(|t| ss(t.map_or(String::new(), |t| fmt::age((now - t).max(0) as f32 / 86400.0)))).collect()));
    a.set_care_snaps(i.snapshots.map_or(-1, |n| n as i32));
}

pub fn ticked(ui: &MainWindow) -> Vec<usize> { ui.global::<AppState>().get_care_on().iter().enumerate().filter(|x| x.1).map(|x| x.0).collect() }
pub const SNAPSHOTS: usize = 2;

pub fn toggle(ui: &MainWindow, i: i32) {
    let on = ui.global::<AppState>().get_care_on();
    if let Some(v) = on.row_data(i as usize) { on.set_row_data(i as usize, !v); }
    // a list says nothing to the numbers that are made of it
    ui.global::<AppState>().set_care_count(ticked(ui).len() as i32);
}

/// Do the tasks, or in a dry run only say so.
pub fn work(v: &[usize], dry: bool) -> Result<Vec<(usize, Result<String, String>)>, String> {
    if dry { Ok(v.iter().map(|i| (*i, Ok("Dry run: nothing was changed".into()))).collect()) } else { os::care_run(v) }
}

/// Snapshots are gone for good, so those need a yes first.
pub fn start(ui: &MainWindow, st: &mut State) {
    let v = ticked(ui);
    if v.is_empty() || ui.global::<AppState>().get_care_busy() { return; }
    if v.contains(&SNAPSHOTS) && !st.cfg.dry_run { ask(ui, st, 8, "", Ask::Files(1, Box::new(move |ui, st| run(ui, st, v)))) } else { run(ui, st, v) }
}
fn run(ui: &MainWindow, st: &mut State, v: Vec<usize>) {
    let dry = st.cfg.dry_run;
    ui.global::<AppState>().set_care_busy(true);
    std::thread::spawn(move || {
        let r = work(&v, dry);
        let i = os::care_info();
        post(move |ui, st| {
            let a = ui.global::<AppState>();
            a.set_care_busy(false);
            show(ui, i);
            match r {
                Err(e) => { st.snd.play(sound::Sfx::Error); toast(ui, st, &e); }
                Ok(v) => {
                    let names = a.get_care_names();
                    let good = v.iter().filter(|x| x.1.is_ok()).count();
                    st.snd.play(if good == v.len() { sound::Sfx::Success } else { sound::Sfx::Warn });
                    let rows = v.iter().map(|(i, r)| (names.row_data(*i).unwrap_or_default().to_string(), r.clone().unwrap_or_else(|e| e), r.is_ok())).collect();
                    show_results(ui, &if dry { "Dry run: nothing was changed".to_string() } else if good == v.len() { "Maintenance is done".to_string() } else { format!("{good} of {} done", v.len()) }, rows);
                }
            }
        });
    });
}
