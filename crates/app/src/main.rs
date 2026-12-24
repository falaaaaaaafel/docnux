mod anim;
mod cli;
mod icon_ids;
mod sound;
use icon_ids as ic;

use anim::{Sp, Tween};
use docnux_core::catalog::{self, Cat, Scope};
use docnux_core::config::Config;
use docnux_core::distro::{self, Distro};
use docnux_core::monitor::{self, Sampler};
use docnux_core::risk::{self, Tier};
use docnux_core::scan::{self, Finding};
use docnux_core::{malware, updates, apps, clean, doctor, dupes, fmt, history, lens, media, paths, proto, quarantine, schedule, startup};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

slint::include_modules!();

/// A destructive action waiting for the user's yes.
#[derive(Clone)]
enum Ask { EmptyQuarantine, DeleteBatch(i64), Uninstall(usize), EndProcess(u32) }

struct State {
    motion_timer: Timer,
    pending: Option<Ask>,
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
    // springs: 0 scan progress, 1 cpu, 2 memory, 3 bytes found, 4..8 bytes per group, 8 health score
    sp: [Sp; 9],
    party: Tween,
    zoom: Tween,
    burst: Tween,
    ambient: Timer,
    active: bool,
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
    lens_next: Option<Vec<lens::Node>>,      // measured, waiting for the zoom to finish
    lens_sel: Option<usize>,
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
/// Paths under the home folder read better with a tilde.
fn tilde(p: &std::path::Path) -> String {
    match p.strip_prefix(paths::home()) { Ok(r) if r.as_os_str().is_empty() => "~".into(), Ok(r) => format!("~/{}", r.display()), Err(_) => p.display().to_string() }
}
fn ss(s: impl Into<String>) -> SharedString { SharedString::from(s.into()) }

fn cat_icon(c: Cat) -> i32 {
    match c { Cat::Cache => ic::INVENTORY_2, Cat::Logs => ic::DESCRIPTION, Cat::Temp => ic::SCHEDULE, Cat::Packages => ic::PACKAGE_2, Cat::Trash => ic::DELETE,
        Cat::Crash => ic::BUG_REPORT, Cat::Containers => ic::DEPLOYED_CODE, Cat::Dev => ic::CODE, Cat::Browsers => ic::GLOBE_PUBLIC, Cat::Privacy => ic::VISIBILITY_OFF }
}
/// Hue (index into Theme.hues) of a category chip.
fn cat_hue(c: Cat) -> i32 {
    match c { Cat::Cache => 1, Cat::Logs => 4, Cat::Temp => 6, Cat::Packages => 5, Cat::Trash | Cat::Crash => 7, Cat::Containers => 3, Cat::Dev => 9, Cat::Browsers => 3, Cat::Privacy => 2 }
}
/// Icon by file extension (Duplicates / Large files / Media).
fn file_icon(name: &str) -> i32 {
    let ext = name.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "bmp" | "tiff" | "raw" => ic::IMAGE,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "flv" | "wmv" => ic::MOVIE,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" | "aac" => ic::MUSIC_NOTE,
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" | "bz2" | "tgz" => ic::FOLDER_ZIP,
        "iso" | "img" | "appimage" | "deb" | "rpm" | "run" | "flatpak" | "snap" | "pkg" => ic::INSTALL_DESKTOP,
        "pdf" => ic::PICTURE_AS_PDF,
        "rs" | "py" | "js" | "ts" | "c" | "cpp" | "h" | "go" | "java" | "sh" | "json" | "toml" | "yaml" | "yml" | "html" | "css" => ic::CODE,
        "db" | "sqlite" | "sql" | "gguf" | "bin" | "safetensors" => ic::DATABASE,
        "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "log" => ic::DESCRIPTION,
        _ => ic::DRAFT,
    }
}
fn in_scope(f: &Finding, scope: i32) -> bool { let g = f.cat.group(); match scope { 0 => g < 3, 1 => g == 3, _ => true } }

fn toast(ui: &MainWindow, st: &mut State, msg: &str) {
    let a = ui.global::<AppState>();
    a.set_toast(ss(msg));
    a.set_toast_on(true);
    st.toast_timer.start(TimerMode::SingleShot, Duration::from_millis(4200), || { ctx(|ui, _| ui.global::<AppState>().set_toast_on(false)); });
}

// ---------- animation ticker ----------
const AMBIENT_MS: u64 = 33;

/// Run the ticker until every spring and timeline rests. With animations off, values land immediately.
fn kick(ui: &MainWindow, st: &mut State) {
    if st.cfg.reduce_motion { step_motion(ui, st, f32::INFINITY); return; }
    if st.ticker.running() { return; }
    let mut last = Instant::now();
    st.ticker.start(TimerMode::Repeated, Duration::from_millis(16), move || {
        // real elapsed time, so motion keeps its speed when frames are late
        let dt = last.elapsed().as_secs_f32().min(0.05); last = Instant::now();
        ctx(|ui, st| step_motion(ui, st, dt));
    });
}

fn step_motion(ui: &MainWindow, st: &mut State, dt: f32) {
    let instant = dt.is_infinite();
    if !instant { for s in st.sp.iter_mut() { s.step(dt); } }
    st.party.step(dt); st.burst.step(dt);
    let zoomed = st.zoom.step(dt);
    if instant || st.sp.iter().all(|s| s.settled()) {
        for s in st.sp.iter_mut() { s.snap(); }
        if !st.party.running() && !st.burst.running() && !st.zoom.running() { st.ticker.stop(); }
    }
    apply_motion(ui, st);
    if zoomed && st.lens_next.is_some() { lens_reveal(ui, st); }
}

fn apply_motion(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    a.set_progress(st.sp[0].x.clamp(0.0, 1.0));
    a.set_cpu_frac(st.sp[1].x); a.set_mem_frac(st.sp[2].x);
    a.set_found_text(ss(fmt::bytes(st.sp[3].x.max(0.0) as u64)));
    a.set_score_frac(st.sp[8].x.clamp(0.0, 1.0));
    a.set_party(st.party.p); a.set_lens_zoom(st.zoom.p); a.set_lens_burst(st.burst.p);
    set_groups(&a, st);
}

/// The ambient clock behind drifting shapes and illustrations. It stands still while the window is
/// in the background or animations are off, so an idle Docnux costs nothing.
fn ambient(st: &mut State) {
    if st.active && !st.cfg.reduce_motion {
        if st.ambient.running() { return; }
        let mut last = Instant::now();
        st.ambient.start(TimerMode::Repeated, Duration::from_millis(AMBIENT_MS), move || {
            let dt = last.elapsed().as_secs_f32().min(0.1); last = Instant::now();
            let Some(ui) = UIW.with(|u| u.borrow().as_ref().and_then(|w| w.upgrade())) else { return };
            let t = ui.global::<Theme>(); let s = t.get_s() + dt;
            t.set_s(s); if s - t.get_slow() > 0.19 { t.set_slow(s); }
        });
    } else { st.ambient.stop(); }
}

// ---------- scan views ----------

fn totals(st: &State, scope: i32) -> (u64, usize) {
    let mut b = 0; let mut n = 0;
    for f in st.findings.iter().filter(|f| in_scope(f, scope) && st.selected.contains(&f.id)) { b += f.bytes; n += 1; }
    (b, n)
}

fn refresh(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    let rows = |scope: i32| -> Vec<RuleRow> {
        let top = st.findings.iter().filter(|f| in_scope(f, scope)).map(|f| f.bytes).max().unwrap_or(0).max(1) as f32;
        st.findings.iter().filter(|f| in_scope(f, scope)).map(|f| RuleRow {
            id: ss(f.id.clone()), name: ss(f.name.clone()), desc: ss(f.desc.clone()), size: ss(fmt::bytes(f.bytes)),
            count: f.items.len() as i32, tier: risk::tier(f.risk) as i32, risk: f.risk, icon: cat_icon(f.cat),
            selected: st.selected.contains(&f.id), system: f.scope == Scope::System, in_use: f.in_use, frac: f.bytes as f32 / top, hue: cat_hue(f.cat),
        }).collect()
    };
    if let Some(m) = sync(a.get_junk_rules(), rows(0)) { a.set_junk_rules(m); }
    if let Some(m) = sync(a.get_privacy_rules(), rows(1)) { a.set_privacy_rules(m); }
    let (jb, jn) = totals(st, 0); let (pb, pn) = totals(st, 1); let (ab, an) = totals(st, 2);
    a.set_junk_sel_text(ss(fmt::bytes(jb))); a.set_junk_sel_count(jn as i32);
    a.set_priv_sel_text(ss(fmt::bytes(pb))); a.set_priv_sel_count(pn as i32);
    a.set_selected_text(ss(fmt::bytes(ab))); a.set_selected_count(an as i32);

    set_groups(&a, st);
    update_target_text(ui, st);
    let (t, u) = st.disk;
    if t > 0 {
        a.set_disk_frac(u as f32 / t as f32);
    }
}

/// The four category cards. Sizes come from the springs, so they roll up after a scan.
fn set_groups(a: &AppState, st: &State) {
    let total: f32 = st.sp[4..8].iter().map(|s| s.t).sum::<f32>().max(1.0);
    let groups = (0..4).map(|g| {
        let b = st.sp[4 + g].x.max(0.0);
        GroupRow { kind: g as i32, size: ss(fmt::bytes(b as u64)), count: st.findings.iter().filter(|f| f.cat.group() as usize == g).count() as i32,
            frac: b / total, pct: ss(format!("{:.0}%", b * 100.0 / total)), page: if g == 3 { 2 } else { 1 } }
    }).collect();
    if let Some(m) = sync(a.get_groups(), groups) { a.set_groups(m); }
}

fn reclaimable(st: &State) -> u64 { st.findings.iter().filter(|f| !f.in_use && risk::tier(f.risk) != Tier::Risky).map(|f| f.bytes).sum() }

fn update_target_text(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let pool = reclaimable(st);
    a.set_target_size(ss(fmt::bytes((a.get_target() as f64 * pool as f64) as u64))); a.set_target_pool(ss(fmt::bytes(pool)));
}

fn finish_scan(ui: &MainWindow, st: &mut State, mut findings: Vec<Finding>) {
    findings.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    st.selected = findings.iter().filter(|f| !f.in_use && f.risk <= st.cfg.risk_auto).map(|f| f.id.clone()).collect();
    st.findings = findings;
    st.disk = lens::disk(std::path::Path::new("/"));
    let safe: u64 = st.findings.iter().filter(|f| risk::tier(f.risk) == Tier::Safe && !f.in_use).map(|f| f.bytes).sum();
    let score = risk::health(safe, st.disk.0, st.disk.1);
    let a = ui.global::<AppState>();
    a.set_scan_state(2);
    st.snd.play(sound::Sfx::ScanDone);
    a.set_score(score as i32);
    let rec = reclaimable(st);
    st.sp[0].t = 0.0; st.sp[0].snap(); // the bar is hidden now; start the next scan from zero
    st.sp[3].t = rec as f32; st.sp[8].t = score as f32 / 100.0;
    for g in 0..4 { st.sp[4 + g].t = st.findings.iter().filter(|f| f.cat.group() as usize == g).map(|f| f.bytes).sum::<u64>() as f32; }
    a.set_tidy(rec < 50 * 1024 * 1024);
    // little is safe to remove without looking, but there is more that the user should look at
    a.set_to_review(st.findings.iter().map(|f| f.bytes).sum::<u64>() >= 50 * 1024 * 1024);
    a.set_flash(ss(st.flash.take().unwrap_or_default()));
    a.set_target(0.0);
    refresh(ui, st);
    set_disk(ui, st);
    kick(ui, st);
}

fn set_disk(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let (t, u) = st.disk;
    a.set_disk_text(ss(format!("{} / {}", fmt::bytes(u), fmt::bytes(t))));
    a.set_disk_frac(if t > 0 { u as f32 / t as f32 } else { 0.0 });
    a.set_disk_pct(ss(format!("{:.0}%", if t > 0 { u as f64 * 100.0 / t as f64 } else { 0.0 })));
    a.set_total_freed(ss(fmt::bytes(st.cfg.total_freed))); a.set_cleans(st.cfg.cleans as i32);
}

fn start_updates(ui: &MainWindow, st: &mut State, audible: bool) {
        let a = ui.global::<AppState>();
        if a.get_upd_busy() { return; }
        a.set_upd_busy(true);
        if audible { st.snd.play(sound::Sfx::ScanStart); }
        std::thread::spawn(move || {
            let v = updates::list();
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                a.set_upd_busy(false); a.set_upd_done(true);
                a.set_upd_rows(model(v.iter().map(|u| InfoRow { title: ss(&u.name), sub: ss(if u.from.is_empty() { u.to.clone() } else { format!("{} → {}", u.from, u.to) }), tag: ss(u.source) }).collect()));
                if audible { st.snd.play(sound::Sfx::ScanDone); }
            });
        });
}

fn start_scan(ui: &MainWindow, st: &mut State) {
    let a = ui.global::<AppState>();
    if a.get_scan_state() == 1 || a.get_scan_state() == 3 { return; }
    start_updates(ui, st, false); // Smart Care also checks pending updates
    a.set_scan_state(1);
    st.snd.play(sound::Sfx::ScanStart);
    a.set_flash(ss(""));
    st.sp[0].x = 0.0; st.sp[0].v = 0.0; st.sp[0].t = 0.02;
    for i in 3..9 { st.sp[i] = Sp::default(); }
    let pr = Arc::new(scan::Progress::default());
    st.scan_prog = pr.clone();
    let prog = pr.clone();
    st.prog_timer.start(TimerMode::Repeated, Duration::from_millis(60), move || {
        ctx(|ui, st| {
            if ui.global::<AppState>().get_scan_state() != 1 { st.prog_timer.stop(); return; }
            let t = prog.total.load(Ordering::Relaxed).max(1) as f32;
            st.sp[0].t = (prog.done.load(Ordering::Relaxed) as f32 / t).max(0.02) * 0.97;
            st.sp[3].t = prog.bytes.load(Ordering::Relaxed) as f32;
            kick(ui, st);
        });
    });
    let d = st.distro.clone();
    let art = st.cfg.artifact_days as f32;
    kick(ui, st);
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
    a.set_scan_state(3);
    std::thread::spawn(move || {
        let refs: Vec<&Finding> = sel.iter().collect();
        let rep = clean::clean(&refs, &cfg, &d, "Cleanup", &|_| {});
        post(move |ui, st| {
            let msg = if dry { report_msg(&rep, true) }
                else if rep.errors.is_empty() { report_msg(&rep, false) }
                else { format!("{} ({})", report_msg(&rep, false), rep.errors[0].chars().take(60).collect::<String>()) };
            if !dry && rep.freed > 0 { st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed); st.flash = Some(fmt::bytes(rep.freed)); st.party.start(2.2); }
            let a = ui.global::<AppState>();
            a.set_scan_state(2);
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
    a.set_cpu_text(ss(format!("{:.0}%", s.cpu))); a.set_mem_text(ss(format!("{:.0}%", mem * 100.0)));
    a.set_mem_sub(ss(format!("{} / {}", fmt::bytes(s.mem_used), fmt::bytes(s.mem_total))));
    a.set_load(ss(format!("{:.2}", s.load))); a.set_cores(s.cores as i32);
    a.set_net_down(ss(fmt::rate(s.rx))); a.set_net_up(ss(fmt::rate(s.tx)));
    a.set_temp_text(ss(s.temp.map_or(String::new(), |t| format!("{:.0} °C", t))));
    a.set_batt_text(ss(s.battery.map_or(String::new(), |(c, _)| format!("{c}%")))); a.set_batt_charging(s.battery.map_or(false, |b| b.1));
    a.set_up_text(ss(fmt::dur(s.uptime)));
    for (h, v) in [(&mut st.cpu_hist, s.cpu / 100.0), (&mut st.net_hist, ((s.rx + s.tx) / 1_000_000.0).min(1e9) as f32)] { h.push_back(v); if h.len() > 60 { h.pop_front(); } }
    let (l, ar) = anim::spark(&st.cpu_hist); a.set_cpu_end(anim::end_y(&l)); a.set_cpu_line(ss(l)); a.set_cpu_area(ss(ar));
    let mx = st.net_hist.iter().cloned().fold(0.1f32, f32::max);
    let norm: VecDeque<f32> = st.net_hist.iter().map(|v| v / mx).collect();
    let (l, ar) = anim::spark(&norm); a.set_net_end(anim::end_y(&l)); a.set_net_line(ss(l)); a.set_net_area(ss(ar));
    let procs: Vec<ProcRow> = s.procs.iter().map(|p| ProcRow { pid: p.pid as i32, name: ss(p.name.clone()), cpu: ss(format!("{:.0}%", p.cpu)), mem: ss(fmt::bytes(p.rss)), frac: p.cpu / 100.0 }).collect();
    if let Some(m) = sync(a.get_procs(), procs) { a.set_procs(m); } // in place: hover and focus survive the refresh
    kick(ui, st);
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
    a.set_hist_end(anim::end_y(&line)); a.set_hist_line(ss(line)); a.set_hist_area(ss(area));
    a.set_hist_min(ss(if mn > 0 { fmt::bytes(mn) } else { "–".into() })); a.set_hist_max(ss(if mx > 0 { fmt::bytes(mx) } else { "–".into() }));
    let (trend, rate, full) = match history::growth_per_day(&pts) {
        None => (0, 0.0, 0.0),
        Some(g) if g > 1.0e6 => match history::days_until_full(g, u, t) { Some(d) if d < 3650.0 => (1, g, d), _ => (2, g, 0.0) },
        Some(g) if g < -1.0e6 => (3, -g, 0.0),
        Some(_) => (4, 0.0, 0.0) };
    a.set_hist_trend(trend); a.set_hist_rate(ss(fmt::bytes(rate as u64))); a.set_hist_full_days(full.round() as i32);
    a.set_total_freed(ss(fmt::bytes(st.cfg.total_freed))); a.set_cleans(st.cfg.cleans as i32);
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

fn load_q(ui: &MainWindow, _st: &State) {
    let a = ui.global::<AppState>();
    let b = quarantine::list();
    let now = fmt::now();
    a.set_qrows(model(b.iter().map(|x| QRow { id: ss(x.id.to_string()), when: ss(fmt::age(((now - x.id).max(0) as f32) / 86400.0)), label: ss(x.label.clone()),
        count: x.entries.len() as i32, size: ss(fmt::bytes(x.entries.iter().map(|e| e.bytes).sum())) }).collect()));
    a.set_q_total(ss(fmt::bytes(quarantine::size())));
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
    let top = st.apps_all.iter().map(|x| x.bytes).max().unwrap_or(0).max(1) as f32;
    a.set_apps(model(st.apps_view.iter().map(|&i| {
        let x = &st.apps_all[i];
        AppRow { name: ss(x.name.clone()), desc: ss(x.desc.clone()), size: ss(fmt::bytes(x.bytes)), kind: ss(if x.kind == apps::Kind::Flatpak { "Flatpak" } else { "Package" }),
            initial: ss(x.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()),
            hue: [3, 9, 2, 1, 5, 6, 7, 4][x.name.bytes().map(|b| b as usize).sum::<usize>() % 8], frac: x.bytes as f32 / top }
    }).collect()));
}

/// Measure `path`. `open` is the bubble being entered; -1 leaves for somewhere else.
fn load_lens(ui: &MainWindow, st: &mut State, path: PathBuf, open: i32) {
    let a = ui.global::<AppState>();
    a.set_lens_busy(true); a.set_lens_has_sel(false); a.set_lens_hover(-1); st.lens_sel = None; st.lens_next = None;
    a.set_lens_path(ss(tilde(&path)));
    st.lens_path = path.clone();
    if !st.lens_nodes.is_empty() && !st.zoom.running() && st.zoom.p < 1.0 { a.set_lens_open(open); st.zoom.start(0.42); }
    kick(ui, st);
    std::thread::spawn(move || {
        let nodes = lens::children(&path);
        post(move |ui, st| {
            if st.lens_path != path { return; }
            st.lens_next = Some(nodes);
            if !st.zoom.running() { lens_reveal(ui, st); }
        });
    });
}

/// Swap in the measured folder: its bubbles burst out from the middle.
fn lens_reveal(ui: &MainWindow, st: &mut State) {
    let Some(nodes) = st.lens_next.take() else { return };
    let a = ui.global::<AppState>();
    let total: u64 = nodes.iter().map(|n| n.bytes).sum();
    let thr = ((total as f64 * 0.004) as u64).max(1);
    let mut entries: Vec<(Option<lens::Node>, u64)> = nodes.into_iter().filter(|n| n.bytes >= thr).take(22).map(|n| { let b = n.bytes; (Some(n), b) }).collect();
    let rest = total - entries.iter().map(|e| e.1).sum::<u64>();
    if rest > 0 { entries.push((None, rest)); }
    entries.sort_by_key(|e| std::cmp::Reverse(e.1));
    let (circles, w, h) = lens::pack(&entries.iter().map(|e| e.1 as f32).collect::<Vec<_>>(), 1.2);
    a.set_bubbles(model(entries.iter().zip(circles).enumerate().map(|(i, ((n, bytes), c))| {
        let share = *bytes as f64 / total.max(1) as f64;
        Bubble { x: c.x, y: c.y, r: c.r, name: ss(n.as_ref().map(|n| n.name.clone()).unwrap_or_default()), size: ss(fmt::bytes(*bytes)), frac: share as f32,
            is_dir: n.as_ref().is_some_and(|n| n.is_dir), rest: n.is_none(), selected: false, pct: ss(if share > 0.0 && share < 0.01 { "<1%".into() } else { format!("{:.0}%", share * 100.0) }), tint: i as i32 % 8 }
    }).collect()));
    st.lens_nodes = entries.into_iter().map(|e| e.0).collect();
    a.set_lens_w(w); a.set_lens_h(h); a.set_lens_open(-1);
    a.set_lens_total(ss(fmt::bytes(total)));
    a.set_lens_busy(false);
    st.zoom = Tween::default(); st.burst.start(1.1);
    apply_motion(ui, st);
    kick(ui, st);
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
    v.push(if age >= 30.0 { r(ic::SCHEDULE, 0, &format!("Last modified {} ago on average, untouched for a long time.", fmt::age(age).replace(" ago", ""))) }
        else if age < 3.0 { r(ic::SCHEDULE, 1, "Used recently, probably still needed.") }
        else { r(ic::SCHEDULE, 0, &format!("Last modified about {} ago.", fmt::age(age).replace(" ago", ""))) });
    if f.scope == Scope::System { v.push(r(ic::LOCK, 1, "Cleaning system areas asks for admin permission via polkit.")); }
    v
}

/// Swap theme colours in one step: transitions are paused for a moment so the whole window changes at once.
fn retheme(ui: &MainWindow, st: &mut State, f: impl Fn(&Theme)) {
    let t = ui.global::<Theme>();
    t.set_motion(false);
    f(&t);
    st.motion_timer.start(TimerMode::SingleShot, Duration::from_millis(60), || { ctx(|ui, st| ui.global::<Theme>().set_motion(!st.cfg.reduce_motion)); });
}

fn nav(ui: &MainWindow, st: &mut State, p: i32) {
    let a = ui.global::<AppState>();
    a.set_page(p);
    if p != 8 { st.mon_timer.stop(); }
    match p {
        4 => if st.lens_nodes.is_empty() { let h = paths::home(); load_lens(ui, st, h, -1); },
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
    if dry { format!("Dry run: {} would be freed", fmt::bytes(rep.freed)) }
    else {
        // Quarantined files still take up space until they expire, so do not call them freed.
        let mut m = if rep.quarantined == 0 { format!("Freed {}", fmt::bytes(rep.freed)) }
            else if rep.quarantined >= rep.freed { format!("Moved {} to Quarantine", fmt::bytes(rep.freed)) }
            else { format!("Cleaned {}, {} of it is in Quarantine", fmt::bytes(rep.freed), fmt::bytes(rep.quarantined)) };
        if !rep.errors.is_empty() { m += &format!(". {} could not be removed", rep.errors.len()); }
        m
    }
}

fn uninstall(ui: &MainWindow, st: &mut State, ai: usize) {
        let Some(app) = st.apps_all.get(ai).cloned() else { return };
        let left = ui.global::<AppState>().get_app_left();
        let d = st.distro.clone(); let cfg = st.cfg.clone();
        ui.global::<AppState>().set_apps_busy(true);
        std::thread::spawn(move || {
            let res: Result<(), String> = if cfg.dry_run { Ok(()) } else { match app.kind {
                apps::Kind::Flatpak => apps::uninstall_flatpak(&app.id),
                apps::Kind::Pkg => proto::call(&proto::Request::PkgRemove { manager: d.pkg.label().into(), names: vec![app.id.clone()] }).and_then(|r| if r.ok { Ok(()) } else { Err(r.message) }),
            } };
            let mut extra = 0u64;
            if res.is_ok() && left { extra = clean::trash_files(&apps::leftovers(&app), &cfg, "App leftovers").quarantined; }
            let d2 = d.clone();
            post(move |ui, st| {
                let _ = d2;
                match res { Ok(()) => toast(ui, st, &if cfg.dry_run { format!("Dry run: {} would be uninstalled", app.name) } else if extra > 0 { format!("{} uninstalled, {} of leftovers moved to Quarantine", app.name, fmt::bytes(extra)) } else { format!("{} uninstalled", app.name) }),
                            Err(e) => toast(ui, st, &format!("Failed: {e}")) }
                ui.global::<AppState>().set_apps_busy(false);
                if !cfg.dry_run {
                    let dd = st.distro.clone();
                    std::thread::spawn(move || { let v = apps::list(&dd); post(move |ui, st| { st.apps_all = v; apply_apps_filter(ui, st); }); });
                }
            });
        });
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
        a.set_sheet_size(ss(fmt::bytes(f.bytes))); a.set_sheet_cat(ss(f.cat.label()));
        a.set_sheet_risk(f.risk); a.set_sheet_tier(tier as i32);
        a.set_sheet_action(ss(if f.in_use { "The related app is running. Close it first so it can be cleaned safely.".to_string() } else { match tier {
            Tier::Safe => "Deleted directly because it regenerates automatically.".to_string(),
            // only files in the home folder can be quarantined
            _ if f.scope == Scope::System => "A system item: it is deleted directly and does not go to Quarantine.".to_string(),
            Tier::Review => format!("Moved to Quarantine for {} days so it can be restored.", st.cfg.quarantine_days),
            Tier::Risky => "Not selected automatically. If you select it anyway, it is quarantined first.".to_string() } }));
        a.set_sheet_reasons(model(reasons(f)));
        a.set_sheet_items(model(f.items.iter().take(80).map(|i| ItemRow { name: ss(i.name.clone()), size: ss(fmt::bytes(i.bytes)),
            age: ss(format!("{}, {} {}", fmt::age(i.age_days), i.files, if i.files == 1 { "file" } else { "files" })), tier: risk::tier(i.risk) as i32 }).collect()));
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
            a.set_dupe_phase(p2.phase.load(Ordering::Relaxed) as i32); a.set_dupe_scanned(p2.scanned.load(Ordering::Relaxed) as i32);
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
                    rows.push(DupRow { kind: 0, icon: file_icon(&kn), title: ss(kn), sub: ss(""), copies: g.files.len() as i32, size: ss(fmt::bytes(g.wasted())), checked: false, keep: false, last: false });
                    st.dup_rows.push((gi, None)); st.dup_checked.push(false);
                    for (fi, f) in g.files.iter().enumerate() {
                        let chk = fi != g.keep;
                        rows.push(DupRow { kind: 1, title: ss(""), sub: ss(tilde(&f.path)), copies: 0, size: ss(fmt::bytes(g.size)), checked: chk, keep: fi == g.keep, icon: 0, last: fi + 1 == g.files.len() });
                        st.dup_rows.push((gi, Some((f.path.clone(), g.size)))); st.dup_checked.push(chk);
                    }
                }
                a.set_dupes(model(rows));
                a.set_dupe_busy(false); a.set_dupe_done(true);
                a.set_dupe_groups(groups.len() as i32); a.set_dupe_wasted(ss(fmt::bytes(wasted)));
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
        // files may have changed since the scan: a group is only touched while an unticked copy is still there
        let safe: std::collections::HashSet<usize> = st.dup_rows.iter().enumerate().filter(|(i, _)| !st.dup_checked[*i])
            .filter_map(|(_, r)| r.1.as_ref().filter(|(p, size)| dupes::intact(p, *size)).map(|_| r.0)).collect();
        let list: Vec<(PathBuf, u64)> = st.dup_rows.iter().enumerate().filter(|(i, r)| st.dup_checked[*i] && safe.contains(&r.0)).filter_map(|(_, r)| r.1.clone()).filter(|(p, size)| dupes::intact(p, *size)).collect();
        if list.is_empty() { toast(ui, st, "These files changed since the scan. Scan again first."); return; }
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
                st.dup_rows = nr; st.dup_checked = nc; prune_groups(&mut keep_rows, st);
                a.set_dupe_groups(keep_rows.iter().filter(|r| r.kind == 0).count() as i32);
                let left: u64 = { let mut n: std::collections::HashMap<usize, (u64, u64)> = Default::default(); for r in &st.dup_rows { if let Some((_, b)) = &r.1 { let e = n.entry(r.0).or_default(); e.0 += 1; e.1 = *b; } } n.values().map(|(c, b)| (c - 1) * b).sum() };
                a.set_dupe_wasted(ss(fmt::bytes(left)));
                a.set_dupes(model(keep_rows)); dup_totals(ui, st);
            }
        });
    }); });

    // lens
    a.on_lens_click(|i| { ctx(|ui, st| {
        let i = i as usize;
        if ui.global::<AppState>().get_lens_busy() { return; }
        let Some(Some(n)) = st.lens_nodes.get(i).cloned() else { return };
        if n.is_dir { load_lens(ui, st, n.path, i as i32); }
        else {
            st.lens_sel = Some(i);
            let a = ui.global::<AppState>();
            let t = a.get_bubbles();
            for k in 0..t.row_count() { if let Some(mut r) = t.row_data(k) { r.selected = k == i; t.set_row_data(k, r); } }
            a.set_lens_has_sel(true); a.set_lens_sel_name(ss(n.name)); a.set_lens_sel_size(ss(fmt::bytes(n.bytes)));
        }
    }); });
    a.on_lens_up(|| { ctx(|ui, st| { if let Some(p) = st.lens_path.parent() { let p = p.to_path_buf(); load_lens(ui, st, p, -1); } }); });
    a.on_lens_goto(|k| { ctx(|ui, st| { let p = if k == 0 { paths::home() } else { PathBuf::from("/") }; load_lens(ui, st, p, -1); }); });
    a.on_lens_trash(|| { ctx(|_ui, st| {
        let Some(Some(n)) = st.lens_sel.and_then(|i| st.lens_nodes.get(i).cloned()) else { return };
        let dry = st.cfg.dry_run;
        run_trash(vec![(n.path.clone(), n.bytes)], "Space Lens", st, move |ui, st, rep| {
            toast(ui, st, &report_msg(&rep, dry));
            if !dry { let p = st.lens_path.clone(); load_lens(ui, st, p, -1); }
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
                let top = v.first().map_or(1, |b| b.bytes.max(1)) as f32;
                a.set_large(model(v.iter().map(|b| FileRow { name: ss(b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                    sub: ss(b.path.parent().map(tilde).unwrap_or_default()), size: ss(fmt::bytes(b.bytes)),
                    age: ss(fmt::age(b.mtime_days)), checked: false, icon: file_icon(&b.path.to_string_lossy()), frac: b.bytes as f32 / top }).collect()));
                a.set_large_total(ss(fmt::bytes(tot))); a.set_large_done(true);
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
                a.set_large(model(rows)); a.set_large_total(ss(fmt::bytes(st.large.iter().map(|b| b.bytes).sum()))); large_totals(ui, st);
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
                let top = v.iter().map(|b| b.bytes).max().unwrap_or(0).max(1) as f32;
                a.set_media(model(v.iter().map(|b| { let n = b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(); let i = file_icon(&n);
                    let is_dir = b.path.is_dir();
                    FileRow { name: ss(n), sub: ss(format!("{}, {}", b.kind.label(), b.path.parent().map(tilde).unwrap_or_default())), size: ss(fmt::bytes(b.bytes)),
                        age: ss(fmt::age(b.age_days)), checked: false, icon: if is_dir { ic::FOLDER } else { i }, frac: b.bytes as f32 / top } }).collect()));
                a.set_media_total(ss(fmt::bytes(tot))); a.set_media_done(true);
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
                a.set_media(model(rows)); a.set_media_total(ss(fmt::bytes(st.media.iter().map(|b| b.bytes).sum()))); media_totals(ui, st);
            }
        });
    }); });

    // malware (ClamAV)
    a.set_mal_available(malware::clamav_available());
    a.on_mal_run(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_mal_busy() { return; }
        a.set_mal_busy(true); a.set_mal_error(ss(""));
        st.snd.play(sound::Sfx::ScanStart);
        std::thread::spawn(|| {
            let r = malware::scan(&[paths::home()], |_| {});
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                a.set_mal_busy(false); a.set_mal_done(true);
                match r {
                    Ok(rep) => {
                        a.set_mal_rows(model(rep.threats.iter().map(|t| InfoRow { title: ss(t.path.rsplit('/').next().unwrap_or("")), sub: ss(tilde(std::path::Path::new(&t.path))), tag: ss(&t.signature) }).collect()));
                        st.snd.play(if rep.threats.is_empty() { sound::Sfx::ScanDone } else { sound::Sfx::Warn });
                    }
                    Err(e) => { a.set_mal_error(ss(format!("ClamAV reported: {e}. Update its signatures with freshclam and try again."))); a.set_mal_rows(model(vec![])); st.snd.play(sound::Sfx::Warn); }
                }
            });
        });
    }); });
    // updater
    a.on_upd_refresh(|| { ctx(|ui, st| start_updates(ui, st, true)); });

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
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("docnux"));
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
        a.set_app_name(ss(app.name)); a.set_app_left_count(l.len() as i32); a.set_app_left_size(ss(fmt::bytes(sz)));
    }); });
    // anything that cannot be undone asks first
    a.on_ask(|kind, id, name| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        st.pending = Some(match kind {
            0 => Ask::EmptyQuarantine,
            1 => match id.parse() { Ok(i) => Ask::DeleteBatch(i), Err(_) => return },
            2 => match st.apps_view.get(a.get_app_sel() as usize) { Some(&i) => Ask::Uninstall(i), None => return },
            _ => match id.parse() { Ok(p) => Ask::EndProcess(p), Err(_) => return },
        });
        a.set_ask_kind(kind); a.set_ask_name(name); a.set_ask_open(true);
    }); });
    a.on_ask_no(|| { ctx(|ui, st| { st.pending = None; ui.global::<AppState>().set_ask_open(false); }); });
    a.on_ask_yes(|| { ctx(|ui, st| {
        ui.global::<AppState>().set_ask_open(false);
        match st.pending.take() {
            Some(Ask::EmptyQuarantine) => { for b in quarantine::list() { quarantine::purge(b.id); } toast(ui, st, "Quarantine emptied"); load_q(ui, st); }
            Some(Ask::DeleteBatch(id)) => { quarantine::purge(id); toast(ui, st, "Deleted"); load_q(ui, st); }
            Some(Ask::Uninstall(ai)) => uninstall(ui, st, ai),
            Some(Ask::EndProcess(pid)) => { let ok = monitor::terminate(pid); toast(ui, st, if ok { "Asked the process to quit" } else { "You are not allowed to end that process" }); }
            None => {}
        }
    }); });
    a.on_startup_toggle(|i| { ctx(|ui, st| {
        let Some(e) = st.startup.get(i as usize).cloned() else { return };
        match startup::set(&e, !e.enabled) { Ok(()) => {}, Err(m) => toast(ui, st, &format!("Failed: {m}")) }
        load_startup(ui, st);
    }); });
    a.on_boost_memory(|| { ctx(|ui, st| {
        toast(ui, st, "Requesting permission to drop the page cache…");
        std::thread::spawn(|| {
            let r = proto::call(&proto::Request::DropCaches);
            post(move |ui, st| match r { Ok(r) if r.ok => toast(ui, st, "Page cache dropped"), Ok(r) => toast(ui, st, &format!("Failed: {}", r.message)), Err(e) => toast(ui, st, &format!("Failed: {e}")) });
        });
    }); });

    a.on_q_restore(|id| { ctx(|ui, st| { let msg = match quarantine::restore(id.parse().unwrap_or(0)) {
            Ok(r) => {
                let n = if r.done == 1 { "1 item restored".to_string() } else { format!("{} items restored", r.done) };
                if r.kept == 0 { n } else { format!("{n}. {} stayed in Quarantine because the original place is taken or not writable", r.kept) }
            }
            Err(e) => format!("Failed: {e}"),
        };
        toast(ui, st, &msg); load_q(ui, st); }); });
    a.on_set_dark(|v| { ctx(|ui, st| { st.cfg.dark = v; st.cfg.save(); retheme(ui, st, |t| t.set_dark(v)); }); });
    a.on_set_accent(|i| { ctx(|ui, st| { let i = i.clamp(0, 5); st.cfg.accent = i as u8; st.cfg.save(); retheme(ui, st, |t| t.set_accent_id(i)); }); });
    a.on_set_motion(|v| { ctx(|ui, st| { st.cfg.reduce_motion = !v; st.cfg.save(); st.motion_timer.stop(); ui.global::<Theme>().set_motion(v); ambient(st); kick(ui, st); }); });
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
    a.set_sound_on(c.sound); a.set_dry_run(c.dry_run); a.set_q_days(c.quarantine_days as i32); a.set_risk_pct((c.risk_auto * 100.0).round() as i32);
    a.set_schedule(c.schedule as i32); a.set_notify_gb(c.notify_gb as i32); a.set_artifact_days(c.artifact_days as i32); a.set_dup_kb(c.dup_min_kb as i32); a.set_large_mb(c.large_min_mb as i32);
}

/// After a cleanup, drop groups that are down to a single copy: they are no longer duplicates.
fn prune_groups(rows: &mut Vec<DupRow>, st: &mut State) {
    let mut n: std::collections::HashMap<usize, usize> = Default::default();
    for r in &st.dup_rows { if r.1.is_some() { *n.entry(r.0).or_default() += 1; } }
    let keep: Vec<bool> = st.dup_rows.iter().map(|r| n.get(&r.0).copied().unwrap_or(0) > 1).collect();
    let mut k = keep.iter(); rows.retain(|_| *k.next().unwrap());
    let mut k = keep.iter(); st.dup_rows.retain(|_| *k.next().unwrap());
    let mut k = keep.iter(); st.dup_checked.retain(|_| *k.next().unwrap());
    for i in 0..rows.len() { rows[i].last = rows[i].kind == 1 && rows.get(i + 1).map_or(true, |n| n.kind == 0); }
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

/// Whether the desktop can find the tray icon by name. It cannot inside a Flatpak or an AppImage.
fn symbolic_installed() -> bool {
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let mut all = dirs.split(':').chain(["/usr/share", "/usr/local/share"]).filter(|d| !d.is_empty());
    all.any(|d| std::path::Path::new(d).join("icons/hicolor/symbolic/apps/docnux-symbolic.svg").is_file())
}

struct TrayIcon;
impl ksni::Tray for TrayIcon {
    fn id(&self) -> String { "docnux".into() }
    fn title(&self) -> String { "Docnux".into() }
    // A panel wants one flat colour, not the app's own icon. Prefer the installed symbolic icon,
    // which the desktop can recolour; an empty name makes it draw the pixels below instead.
    fn icon_name(&self) -> String {
        if symbolic_installed() { "docnux-symbolic".into() } else { String::new() }
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let icon = |size, data: &[u8]| ksni::Icon { width: size, height: size, data: data.to_vec() };
        vec![icon(24, include_bytes!("../assets/tray-24.argb")), icon(48, include_bytes!("../assets/tray-48.argb"))]
    }
    fn activate(&mut self, _x: i32, _y: i32) { post(|ui, _| { let _ = ui.show(); }); }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        vec![
            StandardItem { label: "Open Docnux".into(), activate: Box::new(|_| post(|ui, _| { let _ = ui.show(); })), ..Default::default() }.into(),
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
    paths::migrate_legacy();
    if let Ok(exe) = std::env::current_exe() { std::thread::spawn(move || schedule::migrate_legacy(&exe)); }
    let cfg = Config::load();
    let distro = distro::detect();
    let ui = match MainWindow::new() { Ok(u) => u, Err(e) => { eprintln!("Failed to open window: {e}\nTry: SLINT_BACKEND=winit-software docnux, or CLI mode: docnux --scan"); std::process::exit(1); } };
    // Lets the desktop match the window with docnux.desktop, and with it the icon (Wayland app_id, X11 WM_CLASS).
    let _ = slint::set_xdg_app_id(std::env::var("FLATPAK_ID").unwrap_or_else(|_| "docnux".into()));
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
        let t = ui.global::<Theme>();
        t.set_dark(cfg.dark); t.set_accent_id((cfg.accent as i32).min(5)); t.set_motion(!cfg.reduce_motion);
        a.set_version(ss(env!("CARGO_PKG_VERSION")));
        a.set_distro(ss(&distro.name));
        a.set_helper_path(ss(proto::helper_path().map(|p| p.display().to_string()).unwrap_or_default()));
    }
    let disk = lens::disk(std::path::Path::new("/"));
    let qd = cfg.quarantine_days;
    let cfg_sound = cfg.sound;
    ST.with(|s| *s.borrow_mut() = Some(State {
        motion_timer: Timer::default(), pending: None, checks: vec![], media: vec![], media_checked: vec![], hist: history::Hist::load(), pending_fix: None,
        cfg, distro, findings: vec![], selected: HashSet::new(), scan_prog: Arc::new(scan::Progress::default()), flash: None,
        sp: [Sp::default(); 9], party: Tween::default(), zoom: Tween::default(), burst: Tween::default(), ambient: Timer::default(), active: true, ticker: Timer::default(), prog_timer: Timer::default(), dup_timer: Timer::default(), mon_timer: Timer::default(), toast_timer: Timer::default(),
        dup_prog: Arc::new(dupes::Progress::default()), snd: sound::Sound::new(cfg_sound), dup_rows: vec![], dup_checked: vec![], lens_path: paths::home(), lens_nodes: vec![], lens_next: None, lens_sel: None,
        large: vec![], large_checked: vec![], apps_all: vec![], apps_view: vec![], startup: vec![], sampler: Sampler::new(),
        cpu_hist: VecDeque::new(), net_hist: VecDeque::new(), disk,
    }));
    UIW.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    wire(&ui);
    ctx(|ui, st| { set_disk(ui, st); set_groups(&ui.global::<AppState>(), st); ambient(st); });
    {
        use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
        ui.window().on_winit_window_event(|_, e| {
            match e {
                WindowEvent::Focused(on) => { let on = *on; ctx(|_, st| { st.active = on; ambient(st); }); }
                WindowEvent::Occluded(true) => { ctx(|_, st| { st.active = false; ambient(st); }); }
                _ => {}
            }
            EventResult::Propagate
        });
    }
    std::thread::spawn(move || { quarantine::purge_old(qd); });
    if let Some(p) = std::env::var("DOCNUX_PAGE").ok().and_then(|v| v.parse::<i32>().ok()) { ctx(|ui, st| nav(ui, st, p)); }
    if std::env::var_os("DOCNUX_DOCTOR").is_some() { ui.global::<AppState>().invoke_doctor_run(); }
    if std::env::var_os("DOCNUX_MEDIA").is_some() { ui.global::<AppState>().invoke_media_scan(); }
    if std::env::var_os("DOCNUX_AUTOSCAN").is_some() { ctx(|ui, st| start_scan(ui, st)); }
    if let Err(e) = ui.run() { eprintln!("{e}"); }
}
