mod anim;
mod cli;
mod icon_ids;
mod sound;
use icon_ids as ic;

use anim::{arc, Sp};
use cleanmylinux_core::catalog::{self, Cat, Scope};
use cleanmylinux_core::config::Config;
use cleanmylinux_core::distro::{self, Distro};
use cleanmylinux_core::monitor::{self, Sampler};
use cleanmylinux_core::risk::{self, Tier};
use cleanmylinux_core::scan::{self, Finding};
use cleanmylinux_core::{malware, updates, apps, clean, doctor, dupes, fmt, history, lens, media, paths, proto, quarantine, schedule, startup};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

slint::include_modules!();

struct State {
    pal: [[f32; 3]; 4],
    pal_timer: Timer,
    checks: Vec<doctor::Check>,
    media: Vec<media::Item>,
    media_checked: Vec<bool>,
    hist: history::Hist,
    pending_fix: Option<usize>,
    cfg: Config,
    distro: Distro,
    findings: Vec<Finding>,
    selected: HashSet<String>,
    scan_prog: Arc<scan::Progress>,
    flash: Option<String>,
    // springs: 0 main ring, 1 cpu, 2 mem, 3 disk, 4 reclaim bytes
    sp: [Sp; 5],
    ticker: Timer,
    prog_timer: Timer,
    dup_timer: Timer,
    mon_timer: Timer,
    toast_timer: Timer,
    dup_prog: Arc<dupes::Progress>,
    snd: sound::Sound,
    dup_rows: Vec<(usize, Option<(PathBuf, u64)>)>,
    dup_checked: Vec<bool>,
    lens_path: PathBuf,
    lens_nodes: Vec<Option<lens::Node>>,
    lens_sel: Option<usize>,
    lens_total: u64,
    large: Vec<lens::Big>,
    large_checked: Vec<bool>,
    apps_all: Vec<apps::App>,
    apps_view: Vec<usize>,
    startup: Vec<startup::Entry>,
    sampler: Sampler,
    cpu_hist: VecDeque<f32>,
    net_hist: VecDeque<f32>,
    disk: (u64, u64),
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
    static UIW: RefCell<Option<Weak<MainWindow>>> = const { RefCell::new(None) };
}

fn ctx<R>(f: impl FnOnce(&MainWindow, &mut State) -> R) -> Option<R> {
    let ui = UIW.with(|u| u.borrow().as_ref().and_then(|w| w.upgrade()))?;
    ST.with(|s| s.borrow_mut().as_mut().map(|st| f(&ui, st)))
}
fn post(f: impl FnOnce(&MainWindow, &mut State) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || { ctx(f); });
}

/// Update a bound model in place (no rebuild => scroll position, hover and animations survive).
fn sync<T: Clone + PartialEq + 'static>(m: ModelRc<T>, new: Vec<T>) -> Option<ModelRc<T>> {
    if m.row_count() != new.len() { return Some(model(new)); }
    for (i, r) in new.into_iter().enumerate() { if m.row_data(i).as_ref() != Some(&r) { m.set_row_data(i, r); } }
    None
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> { ModelRc::new(VecModel::from(v)) }
fn ss(s: impl Into<String>) -> SharedString { SharedString::from(s.into()) }

fn hsv(h: f32, s: f32, v: f32) -> Color { Color::from_hsva(h.rem_euclid(360.0), s, v, 1.0) }
fn cat_tint(c: Cat) -> Color { hsv([210.0, 265.0, 35.0, 150.0, 340.0, 15.0, 190.0, 290.0, 20.0, 320.0][c.color() as usize % 10], 0.55, 0.95) }
fn cat_icon(c: Cat) -> i32 {
    match c { Cat::Cache => ic::INVENTORY_2, Cat::Logs => ic::DESCRIPTION, Cat::Temp => ic::SCHEDULE, Cat::Packages => ic::PACKAGE_2, Cat::Trash => ic::DELETE,
        Cat::Crash => ic::BUG_REPORT, Cat::Containers => ic::DEPLOYED_CODE, Cat::Dev => ic::CODE, Cat::Browsers => ic::LANGUAGE, Cat::Privacy => ic::VISIBILITY_OFF }
}
fn group_meta(g: u8) -> (&'static str, i32, Color, i32) {
    match g { 0 => ("System", ic::DELETE, hsv(215.0, 0.55, 0.98), 1), 1 => ("Apps", ic::APPS, hsv(150.0, 0.55, 0.9), 1),
        2 => ("Developer", ic::CODE, hsv(275.0, 0.5, 0.98), 1), _ => ("Privacy", ic::SHIELD, hsv(335.0, 0.5, 0.98), 2) }
}
/// Icon + tint by file extension (Duplikat / File Besar).
fn file_icon(name: &str) -> (i32, Color) {
    let ext = name.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "bmp" | "tiff" | "raw" => (ic::IMAGE, hsv(330.0, 0.5, 0.98)),
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "flv" | "wmv" => (ic::MOVIE, hsv(10.0, 0.55, 0.98)),
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" | "aac" => (ic::MUSIC_NOTE, hsv(280.0, 0.5, 0.98)),
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" | "bz2" | "tgz" => (ic::FOLDER_ZIP, hsv(40.0, 0.6, 0.98)),
        "iso" | "img" | "appimage" | "deb" | "rpm" | "run" | "flatpak" | "snap" | "pkg" => (ic::INSTALL_DESKTOP, hsv(190.0, 0.55, 0.95)),
        "pdf" => (ic::PICTURE_AS_PDF, hsv(2.0, 0.6, 0.98)),
        "rs" | "py" | "js" | "ts" | "c" | "cpp" | "h" | "go" | "java" | "sh" | "json" | "toml" | "yaml" | "yml" | "html" | "css" => (ic::CODE, hsv(150.0, 0.5, 0.9)),
        "db" | "sqlite" | "sql" | "gguf" | "bin" | "safetensors" => (ic::DATABASE, hsv(215.0, 0.5, 0.98)),
        "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "log" => (ic::DESCRIPTION, hsv(220.0, 0.35, 0.95)),
        _ => (ic::DRAFT, hsv(230.0, 0.2, 0.9)),
    }
}
fn score_color(score: f32) -> Color {
    // hue 350 (bad) -> 40 (warn) -> 155 (good)
    let t = (score / 100.0).clamp(0.0, 1.0);
    let h = if t < 0.5 { 350.0 + (40.0 + 10.0) * (t / 0.5) } else { 40.0 + 115.0 * ((t - 0.5) / 0.5) };
    hsv(h, 0.62, 0.98)
}
fn in_scope(f: &Finding, scope: i32) -> bool { let g = f.cat.group(); match scope { 0 => g < 3, 1 => g == 3, _ => true } }

fn toast(ui: &MainWindow, st: &mut State, msg: &str) {
    let a = ui.global::<AppState>();
    a.set_toast(ss(msg));
    a.set_toast_on(true);
    st.toast_timer.start(TimerMode::SingleShot, Duration::from_millis(4200), || { ctx(|ui, _| ui.global::<AppState>().set_toast_on(false)); });
}

// ---------- animation ticker ----------
fn kick(st: &mut State) {
    if st.ticker.running() { return; }
    st.ticker.start(TimerMode::Repeated, Duration::from_millis(16), || {
        ctx(|ui, st| {
            for s in st.sp.iter_mut() { s.step(0.016); }
            apply_springs(ui, st);
            if st.sp.iter().all(|s| s.settled()) { for s in st.sp.iter_mut() { s.snap(); } apply_springs(ui, st); st.ticker.stop(); }
        });
    });
}

fn apply_springs(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let state = a.get_scan_state();
    a.set_ring_arc(ss(arc(st.sp[0].x)));
    if state == 1 { a.set_ring_big(ss(format!("{:.0}%", st.sp[0].x * 100.0))); }
    else if state >= 2 { a.set_ring_big(ss(format!("{:.0}", st.sp[0].x * 100.0))); }
    a.set_cpu_arc(ss(arc(st.sp[1].x))); a.set_mem_arc(ss(arc(st.sp[2].x))); a.set_dsk_arc(ss(arc(st.sp[3].x)));
    a.set_reclaim_text(ss(fmt::bytes(st.sp[4].x.max(0.0) as u64)));
}

// ---------- scan views ----------
fn set_state(a: &AppState, s: i32) { a.set_scan_state(s); a.set_step(match s { 0 | 1 => 0, 2 => 1, 3 => 2, _ => 3 }); }

fn totals(st: &State, scope: i32) -> (u64, usize) {
    let mut b = 0; let mut n = 0;
    for f in st.findings.iter().filter(|f| in_scope(f, scope) && st.selected.contains(&f.id)) { b += f.bytes; n += 1; }
    (b, n)
}

fn refresh(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let rows = |scope: i32| -> Vec<RuleRow> {
        st.findings.iter().filter(|f| in_scope(f, scope)).map(|f| RuleRow {
            id: ss(f.id.clone()), name: ss(f.name.clone()), desc: ss(f.desc.clone()), size: ss(fmt::bytes(f.bytes)),
            count: ss(format!("{} items", f.items.len())), tier: risk::tier(f.risk) as i32, risk: f.risk, icon: cat_icon(f.cat), tint: cat_tint(f.cat),
            selected: st.selected.contains(&f.id), scope: ss(if f.scope == Scope::System { "needs admin" } else { "user" }), in_use: f.in_use,
        }).collect()
    };
    if let Some(m) = sync(a.get_junk_rules(), rows(0)) { a.set_junk_rules(m); }
    if let Some(m) = sync(a.get_privacy_rules(), rows(1)) { a.set_privacy_rules(m); }
    let (jb, jn) = totals(st, 0); let (pb, pn) = totals(st, 1); let (ab, an) = totals(st, 2);
    a.set_junk_sel_text(ss(fmt::bytes(jb))); a.set_junk_sel_count(jn as i32);
    a.set_priv_sel_text(ss(fmt::bytes(pb))); a.set_priv_sel_count(pn as i32);
    a.set_selected_text(ss(fmt::bytes(ab))); a.set_selected_count(an as i32);

    let total: u64 = st.findings.iter().map(|f| f.bytes).sum();
    let mut gb = [0u64; 4]; let mut gc = [0usize; 4];
    for f in &st.findings { let g = f.cat.group() as usize; gb[g] += f.bytes; gc[g] += 1; }
    let mut segs = vec![]; let mut x = 0.0f32;
    let mut groups = vec![];
    for g in 0..4 {
        let (name, icon, tint, page) = group_meta(g as u8);
        if gb[g] > 0 && total > 0 { let fr = gb[g] as f32 / total as f32; segs.push(Seg { x, frac: fr, tint, arc: ss(anim::arc_seg(x, x + fr)), label: ss(name), size: ss(fmt::bytes(gb[g])), pct: ss(format!("{:.0}%", fr * 100.0)) }); x += fr; }
        groups.push(GroupRow { name: ss(name), size: ss(fmt::bytes(gb[g])), count: ss(format!("{} categories", gc[g])), tint, icon, page });
    }
    if let Some(m) = sync(a.get_segs(), segs) { a.set_segs(m); }
    if let Some(m) = sync(a.get_groups(), groups) { a.set_groups(m); }
    update_target_text(ui, st);
    let (t, u) = st.disk;
    if t > 0 {
        let after = u.saturating_sub(ab);
        a.set_disk_frac(u as f32 / t as f32); a.set_disk_after(after as f32 / t as f32);
        a.set_disk_after_text(ss(format!("{} → {} · freeing {} ({:.1}% of disk)", fmt::bytes(u), fmt::bytes(after), fmt::bytes(ab.min(u)), ab.min(u) as f64 * 100.0 / t as f64)));
    }
}

fn reclaimable(st: &State) -> u64 { st.findings.iter().filter(|f| !f.in_use && risk::tier(f.risk) != Tier::Risky).map(|f| f.bytes).sum() }

fn update_target_text(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let pool = reclaimable(st);
    a.set_target_text(ss(format!("Free ≥ {} of {}", fmt::bytes((a.get_target() as f64 * pool as f64) as u64), fmt::bytes(pool))));
}

fn finish_scan(ui: &MainWindow, st: &mut State, mut findings: Vec<Finding>) {
    findings.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    st.selected = findings.iter().filter(|f| !f.in_use && f.risk <= st.cfg.risk_auto).map(|f| f.id.clone()).collect();
    st.findings = findings;
    st.disk = lens::disk(std::path::Path::new("/"));
    let safe: u64 = st.findings.iter().filter(|f| risk::tier(f.risk) == Tier::Safe && !f.in_use).map(|f| f.bytes).sum();
    let score = risk::health(safe, st.disk.0, st.disk.1);
    let a = ui.global::<AppState>();
    set_state(&a, 2);
    st.snd.play(sound::Sfx::ScanDone);
    a.set_ring_color(score_color(score as f32));
    a.set_ring_small(ss("health score"));
    st.sp[0].t = score as f32 / 100.0;
    st.sp[4].t = reclaimable(st) as f32;
    let rec = reclaimable(st);
    a.set_hero_title(ss(match st.flash.take() { Some(f) => format!("Freed {f}"), None =>
        if rec < 50 * 1024 * 1024 { "Your system is clean".to_string() } else { format!("{} can be freed", fmt::bytes(rec)) } }));
    a.set_hero_sub(ss(format!("{} categories found. {} auto-selected by the risk model — risky removals can be undone from Quarantine.", st.findings.len(), fmt::bytes(totals(st, 2).0))));
    a.set_target(0.0);
    refresh(ui, st);
    set_disk(ui, st);
    kick(st);
}

fn set_disk(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let (t, u) = st.disk;
    a.set_disk_text(ss(format!("{} / {}", fmt::bytes(u), fmt::bytes(t))));
    a.set_disk_frac(if t > 0 { u as f32 / t as f32 } else { 0.0 });
}

fn start_updates(ui: &MainWindow, st: &mut State) {
        let a = ui.global::<AppState>();
        if a.get_upd_busy() { return; }
        a.set_upd_busy(true); a.set_upd_text(ss("Checking for updates…"));
        st.snd.play(sound::Sfx::ScanStart);
        std::thread::spawn(|| {
            let v = updates::list();
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                a.set_upd_busy(false); a.set_upd_done(true);
                a.set_upd_text(ss(if v.is_empty() { "Everything is up to date".to_string() } else { format!("{} updates available", v.len()) }));
                a.set_upd_rows(model(v.iter().map(|u| InfoRow { title: ss(&u.name), sub: ss(if u.from.is_empty() { u.to.clone() } else { format!("{} → {}", u.from, u.to) }), tag: ss(u.source) }).collect()));
                st.snd.play(sound::Sfx::ScanDone);
            });
        });
}

fn start_scan(ui: &MainWindow, st: &mut State) {
    start_updates(ui, st); // Smart Care also checks pending updates
    let a = ui.global::<AppState>();
    if a.get_scan_state() == 1 || a.get_scan_state() == 3 { return; }
    set_state(&a, 1);
    st.snd.play(sound::Sfx::ScanStart);
    a.set_ring_color(hsv(235.0, 0.55, 1.0));
    a.set_ring_small(ss("scanning"));
    a.set_hero_title(ss("Scanning your system…"));
    a.set_hero_sub(ss("Reading caches, logs, packages and build artifacts in parallel. Nothing is deleted."));
    st.sp[0].t = 0.02;
    let pr = Arc::new(scan::Progress::default());
    st.scan_prog = pr.clone();
    let prog = pr.clone();
    st.prog_timer.start(TimerMode::Repeated, Duration::from_millis(60), move || {
        ctx(|ui, st| {
            if ui.global::<AppState>().get_scan_state() != 1 { st.prog_timer.stop(); return; }
            let t = prog.total.load(Ordering::Relaxed).max(1) as f32;
            st.sp[0].t = (prog.done.load(Ordering::Relaxed) as f32 / t).max(0.02) * 0.97;
            st.sp[4].t = prog.bytes.load(Ordering::Relaxed) as f32;
            kick(st);
        });
    });
    let d = st.distro.clone();
    let art = st.cfg.artifact_days as f32;
    kick(st);
    std::thread::spawn(move || {
        let rules = catalog::build(&d);
        let f = scan::scan(&rules, &d, &scan::ScanOpts { artifact_days: art }, &pr);
        post(move |ui, st| { st.prog_timer.stop(); finish_scan(ui, st, f); });
    });
}

fn start_clean(ui: &MainWindow, st: &mut State, scope: i32) {
    let a = ui.global::<AppState>();
    if a.get_scan_state() == 3 { return; }
    let sel: Vec<Finding> = st.findings.iter().filter(|f| in_scope(f, scope) && st.selected.contains(&f.id)).cloned().collect();
    if sel.is_empty() { return; }
    let cfg = st.cfg.clone(); let d = st.distro.clone();
    let dry = cfg.dry_run;
    let prev_state = a.get_scan_state();
    set_state(&a, 3);
    a.set_hero_title(ss(if dry { "Simulating…" } else { "Cleaning…" }));
    a.set_hero_sub(ss("Moving items to Quarantine or deleting safe caches. Please wait."));
    let _ = prev_state;
    std::thread::spawn(move || {
        let refs: Vec<&Finding> = sel.iter().collect();
        let rep = clean::clean(&refs, &cfg, &d, "Cleanup", &|_| {});
        post(move |ui, st| {
            let msg = if dry { format!("Dry run: {} would be freed from {} items", fmt::bytes(rep.freed), rep.removed) }
                else if rep.errors.is_empty() { format!("{} freed from {} items", fmt::bytes(rep.freed), rep.removed) }
                else { format!("{} freed · {} failed ({})", fmt::bytes(rep.freed), rep.errors.len(), rep.errors[0].chars().take(60).collect::<String>()) };
            if !dry && rep.freed > 0 { st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed); st.flash = Some(fmt::bytes(rep.freed)); }
            let a = ui.global::<AppState>();
            set_state(&a, 2);
            st.snd.play(if rep.errors.is_empty() && (rep.freed > 0 || dry) { sound::Sfx::Success } else if rep.freed > 0 { sound::Sfx::Warn } else { sound::Sfx::Error });
            toast(ui, st, &msg);
            if dry { refresh(ui, st); } else { start_scan(ui, st); }
        });
    });
}

fn set_selection(st: &mut State, f: impl Fn(&Finding) -> bool) {
    st.selected = st.findings.iter().filter(|x| f(x)).map(|x| x.id.clone()).collect();
}

// ---------- monitor ----------
fn mon_tick(ui: &MainWindow, st: &mut State) {
    let s = st.sampler.sample(true);
    let a = ui.global::<AppState>();
    let mem = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
    st.sp[1].t = s.cpu / 100.0; st.sp[2].t = mem;
    st.sp[3].t = if st.disk.0 > 0 { st.disk.1 as f32 / st.disk.0 as f32 } else { 0.0 };
    a.set_cpu_text(ss(format!("{:.0}%", s.cpu))); a.set_mem_text(ss(format!("{:.0}%", mem * 100.0))); a.set_dsk_text(ss(format!("{:.0}%", st.sp[3].t * 100.0)));
    a.set_mem_sub(ss(format!("{} / {}", fmt::bytes(s.mem_used), fmt::bytes(s.mem_total))));
    a.set_load_text(ss(format!("load {:.2} · {} cores", s.load, s.cores)));
    a.set_net_text(ss(format!("↓ {}  ↑ {}", fmt::rate(s.rx), fmt::rate(s.tx))));
    a.set_temp_text(ss(s.temp.map_or("–".into(), |t| format!("{:.0} °C", t))));
    a.set_batt_text(ss(s.battery.map_or("None".into(), |(c, ch)| format!("{}%{}", c, if ch { " ⚡" } else { "" }))));
    a.set_up_text(ss(fmt::dur(s.uptime)));
    for (h, v) in [(&mut st.cpu_hist, s.cpu / 100.0), (&mut st.net_hist, ((s.rx + s.tx) / 1_000_000.0).min(1e9) as f32)] { h.push_back(v); if h.len() > 60 { h.pop_front(); } }
    let (l, ar) = anim::spark(&st.cpu_hist); a.set_cpu_line(ss(l)); a.set_cpu_area(ss(ar));
    let mx = st.net_hist.iter().cloned().fold(0.1f32, f32::max);
    let norm: VecDeque<f32> = st.net_hist.iter().map(|v| v / mx).collect();
    let (l, ar) = anim::spark(&norm); a.set_net_line(ss(l)); a.set_net_area(ss(ar));
    a.set_procs(model(s.procs.iter().map(|p| ProcRow { pid: p.pid as i32, name: ss(p.name.clone()), cpu: ss(format!("{:.0}%", p.cpu)), mem: ss(fmt::bytes(p.rss)) }).collect()));
    kick(st);
}

// ---------- pages data ----------
fn record_clean(st: &mut State, freed: u64) {
    st.hist.record_event(freed, "Cleanup");
    let (t, u) = lens::disk(std::path::Path::new("/"));
    st.hist.record_disk(u, t);
    st.hist.save();
}

fn load_hist(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let (t, u) = lens::disk(std::path::Path::new("/"));
    st.hist.record_disk(u, t);
    let days = a.get_hist_days() as i64;
    let pts = st.hist.window(days);
    let (line, area, mn, mx) = history::chart(&pts);
    a.set_hist_line(ss(line)); a.set_hist_area(ss(area));
    a.set_hist_min(ss(if mn > 0 { fmt::bytes(mn) } else { "–".into() })); a.set_hist_max(ss(if mx > 0 { fmt::bytes(mx) } else { "–".into() }));
    a.set_hist_forecast(ss(match history::growth_per_day(&pts) {
        None => "Not enough data yet. The chart fills in as you use the app.".to_string(),
        Some(g) if g > 1.0e6 => match history::days_until_full(g, u, t) {
            Some(d) if d < 3650.0 => format!("Growing ≈ {}/day · full in about {:.0} days if the trend continues", fmt::bytes(g as u64), d),
            _ => format!("Growing ≈ {}/day", fmt::bytes(g as u64)) },
        Some(g) if g < -1.0e6 => format!("Shrinking ≈ {}/day", fmt::bytes((-g) as u64)),
        Some(_) => "Usage is stable".to_string() }));
    a.set_hist_total(ss(format!("{} in {} cleanups", fmt::bytes(st.cfg.total_freed), st.cfg.cleans)));
    let now = fmt::now();
    a.set_hist_rows(model(st.hist.events.iter().rev().take(30).map(|e| HistRow { when: ss(fmt::age(((now - e.t).max(0) as f32) / 86400.0)), label: ss(e.label.clone()), freed: ss(fmt::bytes(e.freed)) }).collect()));
    st.hist.save();
}

fn doctor_rows(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let (b, w) = (st.checks.iter().filter(|c| c.status == doctor::Status::Bad).count(), st.checks.iter().filter(|c| c.status == doctor::Status::Warn).count());
    let ok = st.checks.len() - b - w;
    let sc = doctor::score(&st.checks);
    a.set_doctor_bad(b as i32); a.set_doctor_warn(w as i32); a.set_doctor_ok(ok as i32); a.set_doctor_score(sc as i32);
    a.set_doctor_arc(ss(arc(sc as f32 / 100.0)));
    a.set_doctor_color(score_color(sc as f32));
    a.set_doctor_title(ss(match (b, w) { (0, 0) => "Your system is healthy".to_string(), (0, w) => format!("Healthy, with {w} suggestions"), (b, _) => format!("{b} issues need attention") }));
    a.set_doctor_sub(ss(if b + w == 0 { "All checks passed. No action needed.".to_string() } else { "Most severe issues are listed first. A fix button appears only when a safe fix exists.".to_string() }));
    a.set_checks(model(st.checks.iter().map(|c| CheckRow { title: ss(c.title.clone()), detail: ss(c.detail.clone()), status: c.status as i32,
        metric: c.metric.unwrap_or(0.0), has_metric: c.metric.is_some(), fix_label: ss(c.fix.as_ref().map(|f| f.0.clone()).unwrap_or_default()) }).collect()));
    a.set_doctor_done(true);
}

fn start_doctor(ui: &MainWindow, st: &mut State) {
        let a = ui.global::<AppState>();
        if a.get_doctor_busy() { return; }
        a.set_doctor_busy(true);
        st.snd.play(sound::Sfx::ScanStart);
        let d = st.distro.clone();
        std::thread::spawn(move || {
            let v = doctor::run(&d);
            post(move |ui, st| {
                let bad = v.iter().any(|c| c.status == doctor::Status::Bad);
                st.checks = v; doctor_rows(ui, st);
                ui.global::<AppState>().set_doctor_busy(false);
                st.snd.play(if bad { sound::Sfx::Warn } else { sound::Sfx::ScanDone });
            });
        });
}

fn media_totals(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let (mut b, mut n) = (0u64, 0);
    for (i, f) in st.media.iter().enumerate() { if st.media_checked[i] { b += f.bytes; n += 1; } }
    a.set_media_sel_text(ss(fmt::bytes(b))); a.set_media_sel_count(n);
}

fn load_q(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let b = quarantine::list();
    let now = fmt::now();
    a.set_qrows(model(b.iter().map(|x| QRow { id: ss(x.id.to_string()), when: ss(fmt::age(((now - x.id).max(0) as f32) / 86400.0)), label: ss(x.label.clone()),
        count: ss(x.entries.len().to_string()), size: ss(fmt::bytes(x.entries.iter().map(|e| e.bytes).sum())) }).collect()));
    a.set_q_total(ss(fmt::bytes(quarantine::size())));
    a.set_history(ss(format!("Total freed: {} in {} cleanups · quarantined items are permanently deleted after {} days.", fmt::bytes(st.cfg.total_freed), st.cfg.cleans, st.cfg.quarantine_days)));
}

fn load_startup(ui: &MainWindow, st: &mut State) {
    st.startup = startup::list();
    ui.global::<AppState>().set_startup(model(st.startup.iter().map(|e| StartRow { name: ss(e.name.clone()), desc: ss(e.desc.clone()), enabled: e.enabled,
        kind: ss(match e.kind { startup::Kind::Desktop => if e.system { "System autostart" } else { "Autostart" }, startup::Kind::Systemd => "systemd" }) }).collect()));
}

fn apply_apps_filter(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let q = a.get_app_query().to_lowercase();
    st.apps_view = st.apps_all.iter().enumerate().filter(|(_, x)| q.is_empty() || x.name.to_lowercase().contains(&q) || x.desc.to_lowercase().contains(&q)).map(|(i, _)| i).take(600).collect();
    a.set_app_sel(-1);
    a.set_apps(model(st.apps_view.iter().map(|&i| {
        let x = &st.apps_all[i];
        let h = x.name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
        AppRow { name: ss(x.name.clone()), desc: ss(x.desc.clone()), size: ss(fmt::bytes(x.bytes)), kind: ss(if x.kind == apps::Kind::Flatpak { "Flatpak" } else { "Package" }),
            initial: ss(x.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()), tint: hsv((h % 360) as f32, 0.55, 0.98) }
    }).collect()));
}

fn load_lens(ui: &MainWindow, st: &mut State, path: PathBuf) {
    let a = ui.global::<AppState>();
    a.set_lens_busy(true); a.set_lens_has_sel(false); st.lens_sel = None;
    a.set_lens_path(ss(path.display().to_string()));
    st.lens_path = path.clone();
    std::thread::spawn(move || {
        let nodes = lens::children(&path);
        post(move |ui, st| { if st.lens_path != path { return; } build_tiles(ui, st, nodes); });
    });
}

fn build_tiles(ui: &MainWindow, st: &mut State, nodes: Vec<lens::Node>) {
    let a = ui.global::<AppState>();
    let total: u64 = nodes.iter().map(|n| n.bytes).sum();
    st.lens_total = total;
    let thr = (total as f64 * 0.006) as u64;
    let mut shown: Vec<lens::Node> = nodes.iter().filter(|n| n.bytes >= thr.max(1)).take(36).cloned().collect();
    let shown_sum: u64 = shown.iter().map(|n| n.bytes).sum();
    let rest = total.saturating_sub(shown_sum);
    shown.sort_by(|x, y| y.bytes.cmp(&x.bytes));
    let mut vals: Vec<f32> = shown.iter().map(|n| n.bytes as f32).collect();
    if rest > 0 { vals.push(rest as f32); }
    let rects = lens::squarify(&vals, lens::Rect { x: 0.0, y: 0.0, w: 16.0, h: 9.0 });
    st.lens_nodes.clear();
    let mut tiles = vec![];
    for (i, r) in rects.iter().enumerate() {
        let node = shown.get(i).cloned();
        let (name, bytes, dir, tint) = match &node {
            Some(n) => { let h = n.name.bytes().fold(3u32, |h, b| h.wrapping_mul(33).wrapping_add(b as u32));
                (n.name.clone(), n.bytes, n.is_dir, if n.is_dir { hsv((i as f32 * 37.0 + (h % 25) as f32) % 360.0, 0.55, 0.8) } else { hsv(220.0 + (h % 30) as f32, 0.18, 0.6) }) }
            None => ("other".to_string(), rest, false, hsv(230.0, 0.08, 0.45)),
        };
        tiles.push(Tile { x: r.x / 16.0, y: r.y / 9.0, w: r.w / 16.0, h: r.h / 9.0, name: ss(name), size: ss(fmt::bytes(bytes)), tint, is_dir: dir, selected: false,
            pct: ss(format!("{:.0}%", bytes as f64 * 100.0 / total.max(1) as f64)) });
        st.lens_nodes.push(node);
    }
    a.set_tiles(model(tiles));
    a.set_lens_total(ss(fmt::bytes(total)));
    a.set_lens_busy(false);
}

fn reasons(f: &Finding) -> Vec<ReasonRow> {
    let r = |icon: i32, tone: i32, t: &str| ReasonRow { icon, tone, text: ss(t) };
    let mut v = vec![];
    v.push(if f.regen >= 0.8 { r(ic::CHECK_CIRCLE, 0, "Regenerated automatically by the app or system when needed.") }
        else if f.regen >= 0.5 { r(ic::INFO, 1, "Partly regenerable, but needs a re-download or rebuild.") }
        else { r(ic::WARNING, 2, "Cannot be regenerated. If deleted, the contents are gone.") });
    v.push(if f.in_use { r(ic::ERROR, 2, "The related app is running right now.") } else { r(ic::CHECK_CIRCLE, 0, "Not in use by any running app.") });
    if f.sens >= 0.5 { v.push(r(ic::VISIBILITY_OFF, 2, "Contains personal data or activity history.")); }
    else if f.sens >= 0.2 { v.push(r(ic::INFO, 1, "May contain some personal data.")); }
    let tot: f64 = f.items.iter().map(|i| i.bytes as f64).sum::<f64>().max(1.0);
    let age = (f.items.iter().map(|i| i.age_days as f64 * i.bytes as f64).sum::<f64>() / tot) as f32;
    v.push(if age >= 30.0 { r(ic::SCHEDULE, 0, &format!("Last modified {} ago on average — untouched for a long time.", fmt::age(age).replace(" ago", ""))) }
        else if age < 3.0 { r(ic::SCHEDULE, 1, "Used recently, probably still needed.") }
        else { r(ic::SCHEDULE, 0, &format!("Last modified about {} ago.", fmt::age(age).replace(" ago", ""))) });
    if f.scope == Scope::System { v.push(r(ic::LOCK, 1, "Cleaning system areas asks for admin permission via polkit.")); }
    v
}

/// Per-module palette (hue in degrees), indexed by page id.
fn module_hue(p: i32) -> f32 {
    [290.0, 150.0, 215.0, 25.0, 175.0, 38.0, 335.0, 255.0, 200.0, 265.0, 235.0, 12.0, 165.0, 245.0].get(p as usize).copied().unwrap_or(250.0)
}
fn palette(p: i32, dark: bool) -> [[f32; 3]; 4] {
    let h = module_hue(p);
    let c = |h: f32, sat: f32, v: f32| { let c = hsv(h, sat, v); [c.red() as f32, c.green() as f32, c.blue() as f32] };
    if dark { [c(h, 0.58, 0.27), c(h + 28.0, 0.68, 0.09), c(h, 0.66, 0.93), c(h + 38.0, 0.64, 0.96)] }
    else { [c(h, 0.13, 0.99), c(h + 28.0, 0.24, 0.92), c(h, 0.72, 0.86), c(h + 38.0, 0.68, 0.90)] }
}
fn set_pal(t: &Theme, p: &[[f32; 3]; 4]) {
    let col = |v: [f32; 3]| Color::from_rgb_u8(v[0].round() as u8, v[1].round() as u8, v[2].round() as u8);
    t.set_tint_a(col(p[0])); t.set_tint_b(col(p[1])); t.set_accent(col(p[2])); t.set_accent_2(col(p[3]));
}
/// Tween the module palette over 450ms (ease-out cubic). A new request restarts from the current mix.
fn apply_module(_ui: &MainWindow, st: &mut State, p: i32, dark: bool) {
    let to = palette(p, dark);
    let from = st.pal;
    let started = Instant::now();
    st.pal_timer.stop();
    st.pal_timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
        ctx(|ui, st| {
            let u = (started.elapsed().as_secs_f32() / 0.45).min(1.0);
            let e = 1.0 - (1.0 - u).powi(3);
            let mut cur = to;
            for i in 0..4 { for k in 0..3 { cur[i][k] = from[i][k] + (to[i][k] - from[i][k]) * e; } }
            st.pal = cur;
            set_pal(&ui.global::<Theme>(), &cur);
            if u >= 1.0 { st.pal_timer.stop(); }
        });
    });
}

fn nav(ui: &MainWindow, st: &mut State, p: i32) {
    let a = ui.global::<AppState>();
    a.set_page(p);
    apply_module(ui, st, p, st.cfg.dark);
    if p != 8 { st.mon_timer.stop(); }
    match p {
        4 => if st.lens_nodes.is_empty() { let h = paths::home(); load_lens(ui, st, h); },
        6 => if st.apps_all.is_empty() && !a.get_apps_busy() {
            a.set_apps_busy(true);
            let d = st.distro.clone();
            std::thread::spawn(move || { let v = apps::list(&d); post(move |ui, st| { st.apps_all = v; ui.global::<AppState>().set_apps_busy(false); apply_apps_filter(ui, st); }); });
        },
        7 => load_startup(ui, st),
        8 => { mon_tick(ui, st); st.mon_timer.start(TimerMode::Repeated, Duration::from_millis(1000), || { ctx(|ui, st| mon_tick(ui, st)); }); }
        9 => load_q(ui, st),
        13 => load_hist(ui, st),
        _ => {}
    }
}

fn run_trash(list: Vec<(PathBuf, u64)>, label: &'static str, st: &State, done: impl FnOnce(&MainWindow, &mut State, clean::Report) + Send + 'static) {
    let cfg = st.cfg.clone();
    std::thread::spawn(move || { let rep = clean::trash_files(&list, &cfg, label); post(move |ui, st| done(ui, st, rep)); });
}

fn report_msg(rep: &clean::Report, dry: bool) -> String {
    if dry { format!("Dry run: {} would be freed ({} items)", fmt::bytes(rep.freed), rep.removed) }
    else if rep.errors.is_empty() { format!("{} freed ({} items)", fmt::bytes(rep.freed), rep.removed) }
    else { format!("{} freed · {} failed", fmt::bytes(rep.freed), rep.errors.len()) }
}

fn wire(ui: &MainWindow) {
    let a = ui.global::<AppState>();
    a.on_nav(|p| { ctx(|ui, st| { if ui.global::<AppState>().get_page() != p { st.snd.play(sound::Sfx::Nav); } nav(ui, st, p) }); });
    a.on_scan(|| { ctx(|ui, st| start_scan(ui, st)); });
    a.on_clean(|s| { ctx(|ui, st| start_clean(ui, st, s)); });
    a.on_toggle_rule(|id| { ctx(|ui, st| { let id = id.to_string(); if !st.selected.remove(&id) { st.selected.insert(id); } refresh(ui, st); }); });
    a.on_preset(|p| { ctx(|ui, st| {
        let thr = st.cfg.risk_auto;
        match p { 0 => set_selection(st, |f| !f.in_use && f.risk <= thr), 1 => st.selected.clear(), _ => set_selection(st, |f| !f.in_use) }
        ui.global::<AppState>().set_target(0.0);
        refresh(ui, st);
    }); });
    a.on_set_target(|v| { ctx(|ui, st| {
        let pool = reclaimable(st);
        let cands: Vec<(usize, u64, f32)> = st.findings.iter().enumerate().filter(|(_, f)| f.cat.group() < 3 && !f.in_use && risk::tier(f.risk) != Tier::Risky).map(|(i, f)| (i, f.bytes, f.risk)).collect();
        let pick = risk::plan_target(&cands, (v as f64 * pool as f64) as u64, 0.6);
        let keep_priv: Vec<String> = st.selected.iter().filter(|id| st.findings.iter().any(|f| &f.id == *id && f.cat.group() == 3)).cloned().collect();
        st.selected = pick.into_iter().map(|i| st.findings[i].id.clone()).chain(keep_priv).collect();
        refresh(ui, st);
    }); });
    a.on_open_detail(|id| { ctx(|ui, st| {
        let Some(f) = st.findings.iter().find(|f| f.id == id.as_str()) else { return };
        let a = ui.global::<AppState>();
        let tier = risk::tier(f.risk);
        a.set_sheet_title(ss(f.name.clone()));
        a.set_sheet_sub(ss(format!("{} · {} · {} item", fmt::bytes(f.bytes), f.cat.label(), f.items.len())));
        a.set_sheet_risk(f.risk); a.set_sheet_tier(tier as i32);
        a.set_sheet_action(ss(if f.in_use { "The related app is running. Close it first so it can be cleaned safely.".to_string() } else { match tier {
            Tier::Safe => "Deleted directly because it regenerates automatically.".to_string(),
            Tier::Review => format!("Moved to Quarantine for {} days so it can be restored.", st.cfg.quarantine_days),
            Tier::Risky => "Not selected automatically. If you select it anyway, it is quarantined first.".to_string() } }));
        a.set_sheet_reasons(model(reasons(f)));
        a.set_sheet_items(model(f.items.iter().take(80).map(|i| ItemRow { name: ss(i.name.clone()), size: ss(fmt::bytes(i.bytes)),
            age: ss(format!("{} · {} files · risk {:.0}%", fmt::age(i.age_days), i.files, i.risk * 100.0)), tier: risk::tier(i.risk) as i32 }).collect()));
        a.set_sheet_open(true);
    }); });
    a.on_close_sheet(|| { ctx(|ui, _| ui.global::<AppState>().set_sheet_open(false)); });

    // duplicates
    a.on_dupes_scan(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_dupe_busy() { return; }
        a.set_dupe_busy(true); a.set_dupes(model(vec![])); a.set_dupe_sel_count(0);
        let pr = Arc::new(dupes::Progress::default()); st.dup_prog = pr.clone();
        let p2 = pr.clone();
        st.dup_timer.start(TimerMode::Repeated, Duration::from_millis(150), move || { ctx(|ui, _| {
            let a = ui.global::<AppState>();
            a.set_dupe_status(ss(format!("{} {} file…", if p2.phase.load(Ordering::Relaxed) == 0 { "Reading" } else { "Hashing" }, p2.scanned.load(Ordering::Relaxed))));
        }); });
        let min = st.cfg.dup_min_kb * 1024;
        let home = paths::home();
        let roots: Vec<PathBuf> = ["Documents", "Downloads", "Pictures", "Music", "Videos", "Desktop", "Dokumen", "Unduhan", "Gambar", "Musik"].iter().map(|d| home.join(d)).filter(|p| p.is_dir()).collect();
        let roots = if roots.is_empty() { vec![home] } else { roots };
        std::thread::spawn(move || {
            let groups = dupes::find(&roots, min, &pr);
            post(move |ui, st| {
                st.dup_timer.stop();
                let a = ui.global::<AppState>();
                let mut rows = vec![]; st.dup_rows.clear(); st.dup_checked.clear();
                let wasted: u64 = groups.iter().map(|g| g.wasted()).sum();
                for (gi, g) in groups.iter().take(400).enumerate() {
                    let kn = g.files[g.keep].path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    rows.push(DupRow { kind: 0, title: ss(kn), sub: ss(format!("{} copies", g.files.len())), size: ss(fmt::bytes(g.wasted())), checked: false, keep: false, icon: ic::CONTENT_COPY, tint: hsv(215.0, 0.55, 0.98) });
                    st.dup_rows.push((gi, None)); st.dup_checked.push(false);
                    for (fi, f) in g.files.iter().enumerate() {
                        let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let dir = f.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
                        let chk = fi != g.keep;
                        let (fi_icon, fi_tint) = file_icon(&name);
                        rows.push(DupRow { kind: 1, title: ss(name), sub: ss(dir), size: ss(fmt::bytes(g.size)), checked: chk, keep: fi == g.keep, icon: fi_icon, tint: fi_tint });
                        st.dup_rows.push((gi, Some((f.path.clone(), g.size)))); st.dup_checked.push(chk);
                    }
                }
                a.set_dupes(model(rows));
                a.set_dupe_busy(false);
                a.set_dupe_status(ss(if groups.is_empty() { "No duplicates. Tidy!".to_string() } else { format!("{} duplicate groups · {} wasted", groups.len(), fmt::bytes(wasted)) }));
                dup_totals(ui, st);
            });
        });
    }); });
    a.on_dupe_toggle(|i| { ctx(|ui, st| {
        let i = i as usize;
        if i >= st.dup_rows.len() || st.dup_rows[i].1.is_none() { return; }
        let g = st.dup_rows[i].0;
        if !st.dup_checked[i] {
            let others = st.dup_rows.iter().enumerate().filter(|(j, r)| r.0 == g && r.1.is_some() && *j != i && !st.dup_checked[*j]).count();
            if others == 0 { toast(ui, st, "Keep at least one copy"); return; }
        }
        st.dup_checked[i] = !st.dup_checked[i];
        let a = ui.global::<AppState>();
        if let Some(mut r) = a.get_dupes().row_data(i as usize) { r.checked = st.dup_checked[i]; a.get_dupes().set_row_data(i, r); }
        dup_totals(ui, st);
    }); });
    a.on_dupes_clean(|| { ctx(|ui, st| {
        let list: Vec<(PathBuf, u64)> = st.dup_rows.iter().enumerate().filter(|(i, r)| st.dup_checked[*i] && r.1.is_some()).map(|(_, r)| r.1.clone().unwrap()).collect();
        let dry = st.cfg.dry_run;
        let _ = ui;
        run_trash(list, "Duplicates", st, move |ui, st, rep| {
            toast(ui, st, &report_msg(&rep, dry));
            if !dry { st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed);
                let a = ui.global::<AppState>();
                let mut keep_rows = vec![]; let mut nr = vec![]; let mut nc = vec![];
                let model_rows = a.get_dupes();
                for i in 0..st.dup_rows.len() {
                    if st.dup_checked[i] && st.dup_rows[i].1.is_some() { continue; }
                    if let Some(r) = model_rows.row_data(i) { keep_rows.push(r); nr.push(st.dup_rows[i].clone()); nc.push(st.dup_checked[i]); }
                }
                st.dup_rows = nr; st.dup_checked = nc; a.set_dupes(model(keep_rows)); dup_totals(ui, st);
            }
        });
    }); });

    // lens
    a.on_lens_click(|i| { ctx(|ui, st| {
        let i = i as usize;
        let Some(Some(n)) = st.lens_nodes.get(i).cloned() else { return };
        if n.is_dir { load_lens(ui, st, n.path); }
        else {
            st.lens_sel = Some(i);
            let a = ui.global::<AppState>();
            let t = a.get_tiles();
            for k in 0..t.row_count() { if let Some(mut r) = t.row_data(k) { r.selected = k == i; t.set_row_data(k, r); } }
            a.set_lens_has_sel(true); a.set_lens_sel_name(ss(n.name)); a.set_lens_sel_size(ss(fmt::bytes(n.bytes)));
        }
    }); });
    a.on_lens_up(|| { ctx(|ui, st| { if let Some(p) = st.lens_path.parent() { let p = p.to_path_buf(); load_lens(ui, st, p); } }); });
    a.on_lens_goto(|k| { ctx(|ui, st| { let p = if k == 0 { paths::home() } else { PathBuf::from("/") }; load_lens(ui, st, p); }); });
    a.on_lens_trash(|| { ctx(|_ui, st| {
        let Some(Some(n)) = st.lens_sel.and_then(|i| st.lens_nodes.get(i).cloned()) else { return };
        let dry = st.cfg.dry_run;
        run_trash(vec![(n.path.clone(), n.bytes)], "Space Lens", st, move |ui, st, rep| {
            toast(ui, st, &report_msg(&rep, dry));
            if !dry { let p = st.lens_path.clone(); load_lens(ui, st, p); }
        });
    }); });

    // large files
    a.on_large_scan(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_large_busy() { return; }
        a.set_large_busy(true); a.set_large(model(vec![])); a.set_large_sel_count(0);
        let min = st.cfg.large_min_mb * 1024 * 1024;
        let home = paths::home();
        std::thread::spawn(move || {
            let v = lens::largest(&[home], min, 150, fmt::now());
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                let tot: u64 = v.iter().map(|b| b.bytes).sum();
                a.set_large(model(v.iter().map(|b| FileRow { name: ss(b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                    sub: ss(b.path.parent().map(|p| p.display().to_string()).unwrap_or_default()), size: ss(fmt::bytes(b.bytes)),
                    age: ss(format!("modified {}", fmt::age(b.mtime_days))), checked: false,
                    icon: file_icon(&b.path.to_string_lossy()).0, tint: file_icon(&b.path.to_string_lossy()).1 }).collect()));
                a.set_large_status(ss(if v.is_empty() { format!("No files over {} MB.", st.cfg.large_min_mb) } else { format!("{} largest files · total {}", v.len(), fmt::bytes(tot)) }));
                st.large_checked = vec![false; v.len()]; st.large = v;
                a.set_large_busy(false); large_totals(ui, st);
            });
        });
    }); });
    a.on_large_toggle(|i| { ctx(|ui, st| {
        let i = i as usize; if i >= st.large_checked.len() { return; }
        st.large_checked[i] = !st.large_checked[i];
        let a = ui.global::<AppState>();
        if let Some(mut r) = a.get_large().row_data(i) { r.checked = st.large_checked[i]; a.get_large().set_row_data(i, r); }
        large_totals(ui, st);
    }); });
    a.on_large_clean(|| { ctx(|_ui, st| {
        let list: Vec<(PathBuf, u64)> = st.large.iter().enumerate().filter(|(i, _)| st.large_checked[*i]).map(|(_, b)| (b.path.clone(), b.bytes)).collect();
        let dry = st.cfg.dry_run;
        run_trash(list, "Large files", st, move |ui, st, rep| {
            toast(ui, st, &report_msg(&rep, dry));
            if !dry {
                st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed);
                let keep: Vec<usize> = (0..st.large.len()).filter(|i| !st.large_checked[*i]).collect();
                let a = ui.global::<AppState>(); let m = a.get_large();
                let rows: Vec<FileRow> = keep.iter().filter_map(|&i| m.row_data(i)).collect();
                st.large = keep.iter().map(|&i| st.large[i].clone()).collect(); st.large_checked = vec![false; st.large.len()];
                a.set_large(model(rows)); large_totals(ui, st);
            }
        });
    }); });

    // media
    a.on_media_scan(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_media_busy() { return; }
        a.set_media_busy(true); a.set_media(model(vec![])); a.set_media_sel_count(0);
        let (ad, ld) = (st.cfg.artifact_days as f32 / 3.0, st.cfg.artifact_days as f32);
        std::thread::spawn(move || {
            let v = media::scan(30.0f32.min(ad.max(14.0)), 14.0, ld.max(30.0));
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                let tot: u64 = v.iter().map(|b| b.bytes).sum();
                a.set_media(model(v.iter().map(|b| { let n = b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(); let (i, t) = file_icon(&n);
                    let is_dir = b.path.is_dir();
                    FileRow { name: ss(n), sub: ss(format!("{} · {}", b.kind.label(), b.path.parent().map(|p| p.display().to_string()).unwrap_or_default())), size: ss(fmt::bytes(b.bytes)),
                        age: ss(format!("modified {}", fmt::age(b.age_days))), checked: false, icon: if is_dir { ic::FOLDER_ZIP } else { i }, tint: t } }).collect()));
                a.set_media_status(ss(if v.is_empty() { "No old media or installers found. Tidy!".to_string() } else { format!("{} items · {} can be freed", v.len(), fmt::bytes(tot)) }));
                st.media_checked = vec![false; v.len()]; st.media = v;
                a.set_media_busy(false); media_totals(ui, st);
            });
        });
    }); });
    a.on_media_toggle(|i| { ctx(|ui, st| {
        let i = i as usize; if i >= st.media_checked.len() { return; }
        st.media_checked[i] = !st.media_checked[i];
        let a = ui.global::<AppState>();
        if let Some(mut r) = a.get_media().row_data(i) { r.checked = st.media_checked[i]; a.get_media().set_row_data(i, r); }
        media_totals(ui, st);
    }); });
    a.on_media_clean(|| { ctx(|_ui, st| {
        let list: Vec<(PathBuf, u64)> = st.media.iter().enumerate().filter(|(i, _)| st.media_checked[*i]).map(|(_, b)| (b.path.clone(), b.bytes)).collect();
        let dry = st.cfg.dry_run;
        run_trash(list, "Media & downloads", st, move |ui, st, rep| {
            toast(ui, st, &report_msg(&rep, dry));
            if !dry {
                st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed);
                let keep: Vec<usize> = (0..st.media.len()).filter(|i| !st.media_checked[*i]).collect();
                let a = ui.global::<AppState>(); let m = a.get_media();
                let rows: Vec<FileRow> = keep.iter().filter_map(|&i| m.row_data(i)).collect();
                st.media = keep.iter().map(|&i| st.media[i].clone()).collect(); st.media_checked = vec![false; st.media.len()];
                a.set_media(model(rows)); media_totals(ui, st);
            }
        });
    }); });

    // malware (ClamAV)
    a.set_mal_available(malware::clamav_available());
    a.set_mal_text(ss(if malware::clamav_available() { "Ready to scan" } else { "ClamAV not found" }));
    a.on_mal_run(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_mal_busy() { return; }
        a.set_mal_busy(true); a.set_mal_text(ss("Scanning your home folder…"));
        st.snd.play(sound::Sfx::ScanStart);
        std::thread::spawn(|| {
            let r = malware::scan(&[paths::home()], |_| {});
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                a.set_mal_busy(false); a.set_mal_done(true);
                match r {
                    Ok(rep) => {
                        a.set_mal_text(ss(if rep.threats.is_empty() { "No threats found".to_string() } else { format!("{} threats found", rep.threats.len()) }));
                        a.set_mal_rows(model(rep.threats.iter().map(|t| InfoRow { title: ss(t.path.rsplit('/').next().unwrap_or("")), sub: ss(&t.path), tag: ss(&t.signature) }).collect()));
                        st.snd.play(if rep.threats.is_empty() { sound::Sfx::ScanDone } else { sound::Sfx::Warn });
                    }
                    Err(e) => { a.set_mal_text(ss(format!("Scan failed: {e}"))); a.set_mal_rows(model(vec![])); st.snd.play(sound::Sfx::Warn); }
                }
            });
        });
    }); });
    // updater
    a.on_upd_refresh(|| { ctx(start_updates); });

    // linux doctor
    a.on_doctor_run(|| { ctx(start_doctor); });
    a.on_doctor_fix(|i| { ctx(|ui, st| {
        let Some((_, req)) = st.checks.get(i as usize).and_then(|c| c.fix.clone()) else { return };
        let (title, cmd) = proto::describe(&req);
        let a = ui.global::<AppState>();
        a.set_fix_title(ss(title)); a.set_fix_cmd(ss(cmd)); st.pending_fix = Some(i as usize); a.set_fix_open(true);
    }); });
    a.on_fix_cancel(|| { ctx(|ui, st| { st.pending_fix = None; ui.global::<AppState>().set_fix_open(false); }); });
    a.on_fix_confirm(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_fix_busy() { return; }
        let Some(req) = st.pending_fix.and_then(|i| st.checks.get(i)).and_then(|c| c.fix.clone()).map(|f| f.1) else { return };
        a.set_fix_busy(true);
        std::thread::spawn(move || {
            let r = proto::call(&req);
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                a.set_fix_busy(false); a.set_fix_open(false); st.pending_fix = None;
                match r {
                    Ok(r) if r.ok => { st.snd.play(sound::Sfx::Success); toast(ui, st, &if r.message.is_empty() { "Fix applied".to_string() } else { r.message }); }
                    Ok(r) => { st.snd.play(sound::Sfx::Error); toast(ui, st, &format!("Failed: {}", r.message)); }
                    Err(e) => { st.snd.play(sound::Sfx::Error); toast(ui, st, &format!("Failed: {e}")); }
                }
                start_doctor(ui, st);
            });
        });
    }); });
    a.on_hist_range(|d| { ctx(|ui, st| { ui.global::<AppState>().set_hist_days(d); load_hist(ui, st); }); });
    a.on_set_schedule(|v| { ctx(|ui, st| {
        let f = match v { 1 => schedule::Freq::Daily, 2 => schedule::Freq::Weekly, _ => schedule::Freq::Off };
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cleanmylinux"));
        match schedule::apply(f, &exe) {
            Ok(()) => { st.cfg.schedule = v as u8; st.cfg.save(); ui.global::<AppState>().set_schedule(v);
                toast(ui, st, match v { 1 => "Daily scan enabled (systemd user timer)", 2 => "Weekly scan enabled (systemd user timer)", _ => "Scheduled scan disabled" }); }
            Err(e) => toast(ui, st, &format!("Failed to set schedule: {e}")),
        }
    }); });

    // apps
    a.on_app_query_edited(|_| { ctx(|ui, st| apply_apps_filter(ui, st)); });
    a.on_app_select(|i| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        let Some(&ai) = st.apps_view.get(i as usize) else { return };
        a.set_app_sel(i);
        let app = st.apps_all[ai].clone();
        let l = apps::leftovers(&app);
        let sz: u64 = l.iter().map(|x| x.1).sum();
        a.set_app_detail(ss(format!("{} · {} · leftovers: {} locations ({})", app.name, fmt::bytes(app.bytes), l.len(), fmt::bytes(sz))));
    }); });
    a.on_app_uninstall(|i| { ctx(|ui, st| {
        let Some(&ai) = st.apps_view.get(i as usize) else { return };
        let app = st.apps_all[ai].clone();
        let left = ui.global::<AppState>().get_app_left();
        let d = st.distro.clone(); let cfg = st.cfg.clone();
        ui.global::<AppState>().set_apps_busy(true);
        std::thread::spawn(move || {
            let res: Result<(), String> = if cfg.dry_run { Ok(()) } else { match app.kind {
                apps::Kind::Flatpak => apps::uninstall_flatpak(&app.id),
                apps::Kind::Pkg => proto::call(&proto::Request::PkgRemove { manager: d.pkg.label().into(), names: vec![app.id.clone()] }).and_then(|r| if r.ok { Ok(()) } else { Err(r.message) }),
            } };
            let mut extra = 0u64;
            if res.is_ok() && left { let l = apps::leftovers(&app); extra = l.iter().map(|x| x.1).sum(); let _ = clean::trash_files(&l, &cfg, "App leftovers"); }
            let d2 = d.clone();
            post(move |ui, st| {
                let _ = d2;
                match res { Ok(()) => toast(ui, st, &format!("{} {}{}", app.name, if cfg.dry_run { "would be uninstalled (dry run)" } else { "uninstalled" }, if extra > 0 { format!(" · {} of leftovers quarantined", fmt::bytes(extra)) } else { String::new() })),
                            Err(e) => toast(ui, st, &format!("Failed: {e}")) }
                ui.global::<AppState>().set_apps_busy(false);
                if !cfg.dry_run {
                    let dd = st.distro.clone();
                    std::thread::spawn(move || { let v = apps::list(&dd); post(move |ui, st| { st.apps_all = v; apply_apps_filter(ui, st); }); });
                }
            });
        });
    }); });

    a.on_startup_toggle(|i| { ctx(|ui, st| {
        let Some(e) = st.startup.get(i as usize).cloned() else { return };
        match startup::set(&e, !e.enabled) { Ok(()) => {}, Err(m) => toast(ui, st, &format!("Failed: {m}")) }
        load_startup(ui, st);
    }); });
    a.on_proc_kill(|pid| { ctx(|ui, st| { let ok = monitor::terminate(pid as u32); toast(ui, st, if ok { "TERM signal sent" } else { "Not allowed to terminate that process" }); }); });
    a.on_boost_memory(|| { ctx(|ui, st| {
        toast(ui, st, "Requesting permission to drop the page cache…");
        std::thread::spawn(|| {
            let r = proto::call(&proto::Request::DropCaches);
            post(move |ui, st| match r { Ok(r) if r.ok => toast(ui, st, "Page cache dropped"), Ok(r) => toast(ui, st, &format!("Failed: {}", r.message)), Err(e) => toast(ui, st, &format!("Failed: {e}")) });
        });
    }); });

    a.on_q_restore(|id| { ctx(|ui, st| { let n = quarantine::restore(id.parse().unwrap_or(0)).unwrap_or(0); toast(ui, st, &format!("{n} items restored")); load_q(ui, st); }); });
    a.on_q_purge(|id| { ctx(|ui, st| { quarantine::purge(id.parse().unwrap_or(0)); load_q(ui, st); }); });
    a.on_q_purge_all(|| { ctx(|ui, st| { for b in quarantine::list() { quarantine::purge(b.id); } toast(ui, st, "Quarantine emptied"); load_q(ui, st); }); });

    a.on_set_dark(|v| { ctx(|ui, st| { st.cfg.dark = v; st.cfg.save(); ui.global::<AppState>().set_dark(v); ui.global::<Theme>().set_dark(v); let p = ui.global::<AppState>().get_page(); apply_module(ui, st, p, v); }); });
    a.on_tap(|| { ctx(|_, st| st.snd.play(sound::Sfx::Tap)); });
    a.on_set_sound(|v| { ctx(|ui, st| { st.cfg.sound = v; st.cfg.save(); st.snd.on = v; ui.global::<AppState>().set_sound_on(v); if v { st.snd.play(sound::Sfx::Success); } }); });
    a.on_set_dry(|v| { ctx(|ui, st| { st.cfg.dry_run = v; st.cfg.save(); ui.global::<AppState>().set_dry_run(v); }); });
    a.on_bump(|w, d| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        match w {
            0 => st.cfg.quarantine_days = (st.cfg.quarantine_days as i32 + d).clamp(0, 90) as u32,
            1 => st.cfg.risk_auto = ((st.cfg.risk_auto * 100.0).round() + 5.0 * d as f32).clamp(5.0, 60.0) / 100.0,
            2 => st.cfg.artifact_days = (st.cfg.artifact_days as i32 + 7 * d).clamp(7, 365) as u32,
            5 => st.cfg.notify_gb = (st.cfg.notify_gb as i32 + d).clamp(1, 100) as u32,
            3 => st.cfg.dup_min_kb = if d > 0 { (st.cfg.dup_min_kb * 2).min(65536) } else { (st.cfg.dup_min_kb / 2).max(16) },
            _ => st.cfg.large_min_mb = (st.cfg.large_min_mb as i32 + 50 * d).clamp(10, 5000) as u64,
        }
        st.cfg.save();
        sync_settings(&a, &st.cfg);
    }); });
}

fn sync_settings(a: &AppState, c: &Config) {
    a.set_dark(c.dark); a.set_sound_on(c.sound); a.set_dry_run(c.dry_run); a.set_q_days(c.quarantine_days as i32); a.set_risk_pct((c.risk_auto * 100.0).round() as i32);
    a.set_schedule(c.schedule as i32); a.set_notify_gb(c.notify_gb as i32); a.set_artifact_days(c.artifact_days as i32); a.set_dup_kb(c.dup_min_kb as i32); a.set_large_mb(c.large_min_mb as i32);
}

fn dup_totals(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let (mut b, mut n) = (0u64, 0);
    for (i, r) in st.dup_rows.iter().enumerate() { if st.dup_checked[i] { if let Some((_, s)) = &r.1 { b += s; n += 1; } } }
    a.set_dupe_sel_text(ss(fmt::bytes(b))); a.set_dupe_sel_count(n);
}
fn large_totals(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let (mut b, mut n) = (0u64, 0);
    for (i, f) in st.large.iter().enumerate() { if st.large_checked[i] { b += f.bytes; n += 1; } }
    a.set_large_sel_text(ss(fmt::bytes(b))); a.set_large_sel_count(n);
}

struct TrayIcon;
impl ksni::Tray for TrayIcon {
    fn id(&self) -> String { "cleanmylinux".into() }
    fn title(&self) -> String { "CleanMyLinux".into() }
    fn icon_name(&self) -> String { "cleanmylinux".into() }
    fn activate(&mut self, _x: i32, _y: i32) { post(|ui, _| { let _ = ui.show(); }); }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        vec![
            StandardItem { label: "Open CleanMyLinux".into(), activate: Box::new(|_| post(|ui, _| { let _ = ui.show(); })), ..Default::default() }.into(),
            StandardItem { label: "Run Smart Scan".into(), activate: Box::new(|_| post(|ui, st| { let _ = ui.show(); start_scan(ui, st); })), ..Default::default() }.into(),
            StandardItem { label: "Quit".into(), icon_name: "application-exit".into(), activate: Box::new(|_| std::process::exit(0)), ..Default::default() }.into(),
        ]
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::run(&args) { return; }
    let has_display = std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some();
    if !has_display {
        eprintln!("No graphical display detected. Falling back to CLI mode.\n");
        cli::run(&["--scan".to_string()]);
        return;
    }
    let cfg = Config::load();
    let distro = distro::detect();
    let ui = match MainWindow::new() { Ok(u) => u, Err(e) => { eprintln!("Failed to open window: {e}\nTry: SLINT_BACKEND=winit-software cleanmylinux, or CLI mode: cleanmylinux --scan"); std::process::exit(1); } };
    // Tray is optional: desktops without StatusNotifier support just get no icon.
    let _tray = { use ksni::blocking::TrayMethods; TrayIcon.spawn().ok() };
    // UI language from the environment (e.g. id_ID.UTF-8 -> "id"); unknown languages fall back to English.
    for v in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(l) = std::env::var(v).ok().filter(|l| !l.is_empty() && l != "C" && l != "POSIX") {
            if let Err(e) = slint::select_bundled_translation(l.split(['_', '.', '@']).next().unwrap_or("")) { eprintln!("translation: {e}"); }
            break;
        }
    }
    {
        let a = ui.global::<AppState>();
        sync_settings(&a, &cfg);
        ui.global::<Theme>().set_dark(cfg.dark);
        set_pal(&ui.global::<Theme>(), &palette(0, cfg.dark));
        a.set_distro(ss(format!("{} · {}", distro.name, distro.pkg.label())));
        a.set_helper_text(ss(match proto::helper_path() { Some(p) => format!("Found at {} · authorization via polkit (pkexec) only when cleaning system areas.", p.display()), None => "cleanmylinux-helper not found — system-area cleaning is disabled; user areas still work.".into() }));
        let disk = lens::disk(std::path::Path::new("/"));
        a.set_disk_text(ss(format!("{} / {}", fmt::bytes(disk.1), fmt::bytes(disk.0))));
        a.set_disk_frac(if disk.0 > 0 { disk.1 as f32 / disk.0 as f32 } else { 0.0 });
        a.set_target_text(ss(""));
    }
    let disk = lens::disk(std::path::Path::new("/"));
    let qd = cfg.quarantine_days;
    let cfg_sound = cfg.sound;
    let cfg_dark = cfg.dark;
    ST.with(|s| *s.borrow_mut() = Some(State {
        pal: palette(0, cfg_dark), pal_timer: Timer::default(), checks: vec![], media: vec![], media_checked: vec![], hist: history::Hist::load(), pending_fix: None,
        cfg, distro, findings: vec![], selected: HashSet::new(), scan_prog: Arc::new(scan::Progress::default()), flash: None,
        sp: [Sp::default(); 5], ticker: Timer::default(), prog_timer: Timer::default(), dup_timer: Timer::default(), mon_timer: Timer::default(), toast_timer: Timer::default(),
        dup_prog: Arc::new(dupes::Progress::default()), snd: sound::Sound::new(cfg_sound), dup_rows: vec![], dup_checked: vec![], lens_path: paths::home(), lens_nodes: vec![], lens_sel: None, lens_total: 0,
        large: vec![], large_checked: vec![], apps_all: vec![], apps_view: vec![], startup: vec![], sampler: Sampler::new(),
        cpu_hist: VecDeque::new(), net_hist: VecDeque::new(), disk,
    }));
    UIW.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    wire(&ui);
    std::thread::spawn(move || { quarantine::purge_old(qd); });
    if let Some(p) = std::env::var("CML_PAGE").ok().and_then(|v| v.parse::<i32>().ok()) { ctx(|ui, st| nav(ui, st, p)); }
    if std::env::var_os("CML_DOCTOR").is_some() { ui.global::<AppState>().invoke_doctor_run(); }
    if std::env::var_os("CML_MEDIA").is_some() { ui.global::<AppState>().invoke_media_scan(); }
    if std::env::var_os("CML_AUTOSCAN").is_some() { ctx(|ui, st| start_scan(ui, st)); }
    if let Err(e) = ui.run() { eprintln!("{e}"); }
}
