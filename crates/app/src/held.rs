//! The Quarantine page. On a Mac there is a second, locked Quarantine for what only an administrator may move.
use crate::*;
use docnux_core::quarantine::{Batch, Restored, Store};

pub type Key = (Store, i64);
fn key(b: &Batch) -> Key { (b.store, b.id) }
fn text(k: Key) -> String { format!("{}{}", if k.0 == Store::Locked { "L" } else { "" }, k.1) }
pub fn parse(s: &str) -> Option<Key> { match s.strip_prefix('L') { Some(r) => Some((Store::Locked, r.parse().ok()?)), None => Some((Store::Own, s.parse().ok()?)) } }
pub fn size(b: &Batch) -> u64 { b.entries.iter().map(|e| e.bytes).sum() }

pub fn load(ui: &MainWindow, st: &mut State) {
    let mut v = quarantine::list();
    v.extend(quarantine::list_in(Store::Locked));
    v.sort_by(|a, b| b.id.cmp(&a.id));
    st.held_picked.retain(|k| v.iter().any(|b| key(b) == *k));
    st.held = v;
    st.last_click = None;
    show(ui, st);
}

fn show(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let now = fmt::now();
    let rows = st.held.iter().map(|x| QRow { id: ss(text(key(x))), when: ss(fmt::age(((now - x.id).max(0) as f32) / 86400.0)), label: ss(&x.label), count: x.entries.len() as i32, size: ss(fmt::bytes(size(x))),
        checked: st.held_picked.contains(&key(x)), locked: x.store == Store::Locked, due: x.store == Store::Locked && now - x.id > st.cfg.quarantine_days as i64 * 86400 }).collect();
    if let Some(m) = sync(a.get_qrows(), rows) { a.set_qrows(m); }
    let locked: u64 = st.held.iter().filter(|b| b.store == Store::Locked).map(size).sum();
    a.set_q_total(ss(fmt::bytes(quarantine::size() + locked)));
    a.set_q_count(st.held_picked.len() as i32);
    a.set_q_sel_text(ss(fmt::bytes(picked(st).map(size).sum())));
    receipt(ui, st);
}

fn picked(st: &State) -> impl Iterator<Item = &Batch> { st.held.iter().filter(|b| st.held_picked.contains(&key(b))) }
pub fn picks(st: &State) -> Vec<Key> { picked(st).map(key).collect() }
pub fn name(st: &State, k: Key) -> Option<(String, u64)> { st.held.iter().find(|b| key(b) == k).map(|b| (b.label.clone(), size(b))) }

pub fn toggle(ui: &MainWindow, st: &mut State, i: i32) {
    let len = st.held.len();
    let Some((i, span)) = pick::click(ui, st, i, len) else { return };
    let to = !st.held_picked.contains(&key(&st.held[i]));
    for j in span { let k = key(&st.held[j]); if to { st.held_picked.insert(k); } else { st.held_picked.remove(&k); } }
    show(ui, st);
}
pub fn all(ui: &MainWindow, st: &mut State, to: bool) {
    st.held_picked = if to { st.held.iter().map(key).collect() } else { HashSet::new() };
    show(ui, st);
}

/// Restore the batches, or delete them for good. The locked ones go last, together, so there is one question at most.
pub fn act(ui: &MainWindow, st: &mut State, keys: Vec<Key>, restore: bool) {
    let a = ui.global::<AppState>();
    if a.get_q_busy() || keys.is_empty() { return; }
    if !restore && st.cfg.dry_run { let sum = keys.iter().filter_map(|k| name(st, *k)).map(|n| n.1).sum(); toast(ui, st, &format!("Dry run: {} would be deleted", fmt::bytes(sum))); return; }
    a.set_q_busy(true);
    let names: Vec<String> = keys.iter().map(|k| name(st, *k).map_or(String::new(), |n| n.0)).collect();
    std::thread::spawn(move || {
        let mut out: Vec<(Key, Result<Restored, String>)> = keys.iter().filter(|k| k.0 == Store::Own).map(|k| (*k,
            if restore { quarantine::restore(k.1) } else { quarantine::purge(k.1).map(|_| Restored::default()) })).collect();
        let locked: Vec<i64> = keys.iter().filter(|k| k.0 == Store::Locked).map(|k| k.1).collect();
        if !locked.is_empty() {
            match os::locked(&locked, restore) {
                Ok(v) => out.extend(v.into_iter().map(|(id, r)| ((Store::Locked, id), r))),
                Err(e) => out.extend(locked.iter().map(|id| ((Store::Locked, *id), Err(e.clone())))),
            }
        }
        post(move |ui, st| {
            ui.global::<AppState>().set_q_busy(false);
            let label = |k: &Key| keys.iter().position(|x| x == k).map_or(String::new(), |i| names[i].clone());
            let stayed = |r: &Restored| format!("{} stayed in Quarantine because the original place is taken or not writable", r.kept);
            let bad = out.iter().any(|(_, r)| r.as_ref().map_or(true, |r| r.kept > 0));
            st.snd.play(if bad { sound::Sfx::Warn } else { sound::Sfx::Success });
            if let ([(_, Err(e))], _) = (&out[..], ()) { toast(ui, st, &format!("Failed: {e}")); }
            else if bad && out.len() > 1 {
                let rows = out.iter().map(|(k, r)| match r {
                    Ok(r) if r.kept > 0 => (label(k), stayed(r), false),
                    Ok(_) => (label(k), if restore { "Restored".into() } else { "Deleted".into() }, true),
                    Err(e) => (label(k), e.clone(), false),
                }).collect();
                show_results(ui, if restore { "Not everything could be restored" } else { "Not everything could be deleted" }, rows);
            } else {
                let (done, kept) = out.iter().filter_map(|(_, r)| r.as_ref().ok()).fold((0, 0), |s, r| (s.0 + r.done, s.1 + r.kept));
                let n = if done == 1 { "1 item restored".to_string() } else { format!("{done} items restored") };
                toast(ui, st, &if !restore { "Deleted".to_string() } else if kept == 0 { n } else { format!("{n}. {}", stayed(&Restored { done, kept })) });
            }
            if restore { st.apps = Default::default(); } // the list of apps is out of date
            load(ui, st);
        });
    });
}
