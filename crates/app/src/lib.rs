//! The app, for Docnux and for DocMac. What the two systems do differently is in `os`.
mod anim;
mod cli;
mod held;
mod icon_ids;
#[cfg_attr(target_os = "macos", path = "mac.rs")]
#[cfg_attr(not(target_os = "macos"), path = "linux.rs")]
mod os;
mod pick;
mod sound;
mod uninst;
use icon_ids as ic;

use anim::{Sp, Tween};
use docnux_core::catalog::{self, Cat, Scope};
use docnux_core::config::Config;
use docnux_core::distro::{self, Distro};
use docnux_core::monitor::{self, Sampler};
use docnux_core::risk::{self, Tier};
use docnux_core::scan::{self, Finding, Hold};
use docnux_core::uninstall::Job;
use docnux_core::{malware, updates, apps, clean, doctor, dupes, fmt, history, lens, media, paths, proto, quarantine, schedule, startup, NAME};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

slint::include_modules!();

type Go = Box<dyn FnOnce(&MainWindow, &mut State)>;
/// A destructive action waiting for the user's yes.
enum Ask { Delete(Vec<held::Key>), Uninstall(Vec<Job>), Reset(Job), Gone(Vec<Job>), EndProcess(u32), Files(usize, Go) }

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
    unticked: HashSet<String>,                // what the user took out, so that the next scan does not put it back
    scan_prog: Arc<scan::Progress>,
    flash: Option<String>,
    // springs: 0 scan progress, 1 cpu, 2 memory, 3 bytes found
    sp: [Sp; 4],
    feed: Tween,
    ticker: Timer,
    prog_timer: Timer,
    dup_timer: Timer,
    mon_timer: Timer,
    toast_timer: Timer,
    ask_timer: Timer,                         // looks what still runs of the apps in the question
    ask_ticks: u32,
    grant_timer: Timer,                       // watches for Full Disk Access while the user is in System Settings
    dup_prog: Arc<dupes::Progress>,
    snd: sound::Sound,
    dup_rows: Vec<(usize, Option<(PathBuf, u64)>)>,
    dup_checked: Vec<bool>,
    dup_at: i64,                              // when each list was made
    lens_at: i64,
    large_at: i64,
    media_at: i64,
    lens_path: PathBuf,
    lens_nodes: Vec<Option<lens::Node>>,
    lens_checked: Vec<bool>,
    large: Vec<lens::Big>,
    large_checked: Vec<bool>,
    apps: uninst::Page,
    held: Vec<quarantine::Batch>,
    held_picked: HashSet<held::Key>,
    last_click: Option<(i32, usize)>,         // page and row, for Shift-click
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
        Cat::Crash => ic::BUG_REPORT, Cat::Containers => ic::DEPLOYED_CODE, Cat::Dev => ic::CODE, Cat::Browsers => ic::GLOBE_PUBLIC, Cat::Privacy => ic::VISIBILITY_OFF, Cat::Personal => ic::LOCK }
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
        "dmg" | "mpkg" | "xip" | "ipsw" if cfg!(target_os = "macos") => ic::INSTALL_DESKTOP,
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
    st.feed.step(dt);
    if instant || st.sp.iter().all(|s| s.settled()) {
        for s in st.sp.iter_mut() { s.snap(); }
        if !st.feed.running() { st.ticker.stop(); }
    }
    apply_motion(ui, st);
}

fn apply_motion(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    a.set_progress(st.sp[0].x.clamp(0.0, 1.0));
    a.set_cpu_frac(st.sp[1].x); a.set_mem_frac(st.sp[2].x);
    a.set_found_text(ss(fmt::bytes(st.sp[3].x.max(0.0) as u64)));
    a.set_feed(st.feed.p);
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
        st.findings.iter().filter(|f| in_scope(f, scope)).map(|f| RuleRow {
            id: ss(f.id.clone()), name: ss(f.name.clone()), desc: ss(f.desc.clone()), size: ss(fmt::bytes(f.bytes)),
            count: f.items.len() as i32, tier: risk::tier(f.risk) as i32, risk: f.risk, icon: cat_icon(f.cat),
            selected: st.selected.contains(&f.id), system: f.scope == Scope::System, in_use: f.in_use, hold: f.hold as i32,
        }).collect()
    };
    let held = |scope: i32| st.findings.iter().filter(|f| in_scope(f, scope) && f.hold != Hold::None).count() as i32;
    a.set_junk_held(held(0)); a.set_privacy_held(held(1)); a.set_all_held(held(2));
    if let Some(m) = sync(a.get_junk_rules(), rows(0)) { a.set_junk_rules(m); }
    if let Some(m) = sync(a.get_privacy_rules(), rows(1)) { a.set_privacy_rules(m); }
    if let Some(m) = sync(a.get_all_rules(), rows(2)) { a.set_all_rules(m); }
    let (jb, jn) = totals(st, 0); let (pb, pn) = totals(st, 1); let (ab, an) = totals(st, 2);
    a.set_junk_sel_text(ss(fmt::bytes(jb))); a.set_junk_sel_count(jn as i32);
    a.set_priv_sel_text(ss(fmt::bytes(pb))); a.set_priv_sel_count(pn as i32);
    a.set_selected_text(ss(fmt::bytes(ab))); a.set_selected_count(an as i32);

    receipt(ui, st);
    update_target_text(ui, st);
    let (t, u) = st.disk;
    if t > 0 {
        a.set_disk_frac(u as f32 / t as f32);
    }
}

/// Lines the receipt can show. More than any window has room for, few enough to stay cheap.
const RECEIPT_LINES: usize = 60;

/// Itemise the current page on the receipt. Pages that print fixed readings (Monitor, Doctor) fill it themselves.
fn receipt(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let l = |n: &str, v: String| RLine { name: ss(n), value: ss(v), on: false };
    let file = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let rules = |scope: i32| st.findings.iter().filter(|f| in_scope(f, scope) && st.selected.contains(&f.id)).map(|f| l(&f.name, fmt::bytes(f.bytes))).collect::<Vec<_>>();
    let mut total = None;
    let v: Vec<RLine> = match a.get_page() {
        0 => rules(2), 1 => rules(0), 2 => rules(1),
        3 => {
            let picked = || st.dup_rows.iter().zip(&st.dup_checked).filter(|(_, c)| **c).filter_map(|(r, _)| r.1.as_ref());
            total = Some(picked().count());
            picked().take(RECEIPT_LINES).map(|(p, b)| l(&file(p), fmt::bytes(*b))).collect()
        }
        4 => a.get_bubbles().iter().map(|b| RLine { name: b.name, value: b.size, on: b.selected }).collect(),
        5 => st.large.iter().zip(&st.large_checked).filter(|(_, c)| **c).map(|(b, _)| l(&file(&b.path), fmt::bytes(b.bytes))).collect(),
        6 => { let v = uninst::lines(ui, st); total = Some(v.len()); v.into_iter().take(RECEIPT_LINES).map(|(n, b)| l(&n, fmt::bytes(b))).collect() }
        7 => st.startup.iter().filter(|e| e.enabled).map(|e| l(&e.name, String::new())).collect(),
        9 => a.get_qrows().iter().map(|q| RLine { name: q.label, value: q.size, on: q.checked }).collect(),
        11 => st.media.iter().zip(&st.media_checked).filter(|(_, c)| **c).map(|(b, _)| l(&file(&b.path), fmt::bytes(b.bytes))).collect(),
        13 => a.get_hist_rows().iter().map(|h| l(&format!("{}, {}", h.label, h.when), h.freed.to_string())).collect(),
        14 => a.get_mal_rows().iter().map(|r| RLine { name: r.title, value: r.tag, on: false }).collect(),
        15 => {
            let mut n: std::collections::BTreeMap<SharedString, usize> = Default::default();
            for r in a.get_upd_rows().iter() { *n.entry(r.tag).or_default() += 1; }
            n.into_iter().map(|(k, c)| l(&k, c.to_string())).collect()
        }
        _ => vec![],
    };
    a.set_line_count(total.unwrap_or(v.len()) as i32);
    a.set_lines(model(v.into_iter().take(RECEIPT_LINES).collect()));
    a.set_stamped(ss(fmt::stamp(fmt::now())));
}

/// May the app tick this for the user?
fn pickable(f: &Finding) -> bool { !f.in_use && f.hold == Hold::None && !f.manual }

fn reclaimable(st: &State) -> u64 { st.findings.iter().filter(|f| pickable(f) && risk::tier(f.risk) != Tier::Risky).map(|f| f.bytes).sum() }

fn update_target_text(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let pool = reclaimable(st);
    a.set_target_size(ss(fmt::bytes((a.get_target() as f64 * pool as f64) as u64))); a.set_target_pool(ss(fmt::bytes(pool)));
}

fn finish_scan(ui: &MainWindow, st: &mut State, mut findings: Vec<Finding>) {
    findings.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    st.selected = findings.iter().filter(|f| pickable(f) && f.risk <= st.cfg.risk_auto && !st.unticked.contains(&f.id)).map(|f| f.id.clone()).collect();
    st.findings = findings;
    st.last_click = None;
    st.disk = lens::disk(std::path::Path::new("/"));
    let safe: u64 = st.findings.iter().filter(|f| risk::tier(f.risk) == Tier::Safe && pickable(f)).map(|f| f.bytes).sum();
    let score = risk::health(safe, st.disk.0, st.disk.1);
    let a = ui.global::<AppState>();
    a.set_scan_state(2);
    st.snd.play(sound::Sfx::ScanDone);
    a.set_score(score as i32);
    st.feed.start(0.42); // the paper comes out once, with the result on it
    let rec = reclaimable(st);
    st.sp[0].t = 0.0; st.sp[0].snap(); // the bar is hidden now; start the next scan from zero
    st.sp[3].t = rec as f32;
    a.set_tidy(rec < 50 * 1024 * 1024);
    // little is safe to remove without looking, but there is more that the user should look at
    a.set_to_review(st.findings.iter().filter(|f| f.hold == Hold::None).map(|f| f.bytes).sum::<u64>() >= 50 * 1024 * 1024);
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
                receipt(ui, st);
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
    st.sp[3] = Sp::default();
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
        os::before_scan();
        let rules = catalog::build(&d);
        let f = scan::scan(&rules, &d, &scan::ScanOpts { artifact_days: art }, &pr);
        post(move |ui, st| { st.prog_timer.stop(); finish_scan(ui, st, f); });
    });
}

fn start_clean(ui: &MainWindow, st: &mut State, scope: i32) {
    let a = ui.global::<AppState>();
    if a.get_scan_state() == 3 { return; }
    let sel: Vec<Finding> = st.findings.iter().filter(|f| in_scope(f, scope) && st.selected.contains(&f.id) && f.hold == Hold::None).cloned().collect();
    if sel.is_empty() || moving(ui) { return; }
    // the others are deleted right away also when Quarantine is on
    let n = sel.iter().filter(|f| f.scope == Scope::User && !(f.direct && risk::tier(f.risk) == Tier::Safe)).count();
    unless_for_good(ui, st, n, move |ui, st| clean_now(ui, st, sel));
}
fn clean_now(ui: &MainWindow, st: &mut State, sel: Vec<Finding>) {
    let a = ui.global::<AppState>();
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
            if !dry && rep.freed > 0 { st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed); st.flash = Some(fmt::bytes(rep.freed)); }
            let a = ui.global::<AppState>();
            a.set_scan_state(2);
            st.snd.play(if rep.errors.is_empty() && (rep.freed > 0 || dry) { sound::Sfx::Success } else if rep.freed > 0 { sound::Sfx::Warn } else { sound::Sfx::Error });
            toast(ui, st, &msg);
            if dry { refresh(ui, st); } else { start_scan(ui, st); }
        });
    });
}

/// Tick what `f` says on one page. The ticks on the others stay.
fn set_selection(st: &mut State, scope: i32, f: impl Fn(&Finding) -> bool) {
    st.selected = st.findings.iter().filter(|x| if in_scope(x, scope) { f(x) } else { st.selected.contains(&x.id) }).map(|x| x.id.clone()).collect();
}
/// What the current page shows of a scan, as `in_scope` takes it.
fn scope_of(ui: &MainWindow) -> i32 { match ui.global::<AppState>().get_page() { 1 => 0, 2 => 1, _ => 2 } }

// ---------- monitor ----------
fn mon_tick(ui: &MainWindow, st: &mut State) {
    if os::hidden() { return; }
    let s = st.sampler.sample(true);
    let a = ui.global::<AppState>();
    let mem = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
    st.sp[1].t = s.cpu / 100.0; st.sp[2].t = mem;
    a.set_cpu_text(ss(format!("{:.0}%", s.cpu))); a.set_mem_text(ss(format!("{:.0}%", mem * 100.0)));
    a.set_mem_sub(ss(format!("{} / {}", fmt::bytes(s.mem_used), fmt::bytes(s.mem_total))));
    a.set_load(ss(format!("{:.2}", s.load))); a.set_cores(s.cores as i32);
    a.set_net_down(ss(fmt::rate(s.rx))); a.set_net_up(ss(fmt::rate(s.tx)));
    a.set_temp_text(ss(os::heat(&s)));
    a.set_batt_text(ss(s.battery.map_or(String::new(), |(c, _)| format!("{c}%")))); a.set_batt_charging(s.battery.map_or(false, |b| b.1));
    a.set_up_text(ss(fmt::dur(s.uptime)));
    for (h, v) in [(&mut st.cpu_hist, s.cpu / 100.0), (&mut st.net_hist, ((s.rx + s.tx) / 1_000_000.0).min(1e9) as f32)] { h.push_back(v); if h.len() > 60 { h.pop_front(); } }
    let (l, ar) = anim::spark(&st.cpu_hist); a.set_cpu_line(ss(l)); a.set_cpu_area(ss(ar));
    let mx = st.net_hist.iter().cloned().fold(0.1f32, f32::max);
    let norm: VecDeque<f32> = st.net_hist.iter().map(|v| v / mx).collect();
    let (l, ar) = anim::spark(&norm); a.set_net_line(ss(l)); a.set_net_area(ss(ar));
    let procs: Vec<ProcRow> = s.procs.iter().map(|p| ProcRow { pid: p.pid as i32, name: ss(p.name.clone()), cpu: ss(format!("{:.0}%", p.cpu)), mem: ss(fmt::bytes(p.rss)) }).collect();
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
    a.set_hist_line(ss(line)); a.set_hist_area(ss(area));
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
    receipt(ui, st);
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
    pick::show_files(a.get_media(), &st.media_checked);
    let (mut b, mut n) = (0u64, 0);
    for (i, f) in st.media.iter().enumerate() { if st.media_checked[i] { b += f.bytes; n += 1; } }
    a.set_media_sel_text(ss(fmt::bytes(b))); a.set_media_sel_count(n);
    receipt(ui, st);
}

fn load_startup(ui: &MainWindow, st: &mut State) {
    st.startup = startup::list();
    ui.global::<AppState>().set_startup(model(st.startup.iter().map(|e| StartRow { name: ss(e.name.clone()), desc: ss(e.desc.clone()), enabled: e.enabled,
        kind: ss(os::startup_kind(e)) }).collect()));
    receipt(ui, st);
}

/// Measure `path` and draw its contents as circles.
fn load_lens(ui: &MainWindow, st: &mut State, path: PathBuf) {
    let a = ui.global::<AppState>();
    a.set_lens_busy(true); a.set_lens_hover(-1); st.lens_nodes.clear(); st.lens_checked.clear(); st.last_click = None; lens_totals(ui, st);
    // a lone "~" says little, so the home folder is spelled out
    a.set_lens_path(ss(if path == paths::home() { path.display().to_string() } else { tilde(&path) }));
    st.lens_path = path.clone(); st.lens_at = fmt::now();
    std::thread::spawn(move || {
        let nodes = lens::children(&path);
        post(move |ui, st| if st.lens_path == path { lens_show(ui, st, nodes) });
    });
}

fn lens_show(ui: &MainWindow, st: &mut State, nodes: Vec<lens::Node>) {
    let a = ui.global::<AppState>();
    let total: u64 = nodes.iter().map(|n| n.bytes).sum();
    let thr = ((total as f64 * 0.004) as u64).max(1);
    let mut entries: Vec<(Option<lens::Node>, u64)> = nodes.into_iter().filter(|n| n.bytes >= thr).take(22).map(|n| { let b = n.bytes; (Some(n), b) }).collect();
    let rest = total - entries.iter().map(|e| e.1).sum::<u64>();
    if rest > 0 { entries.push((None, rest)); }
    entries.sort_by_key(|e| std::cmp::Reverse(e.1));
    let (circles, w, h) = lens::pack(&entries.iter().map(|e| e.1 as f32).collect::<Vec<_>>(), 1.2);
    a.set_bubbles(model(entries.iter().zip(circles).map(|((n, bytes), c)| {
        let share = *bytes as f64 / total.max(1) as f64;
        Bubble { x: c.x, y: c.y, r: c.r, name: ss(n.as_ref().map(|n| n.name.clone()).unwrap_or_default()), size: ss(fmt::bytes(*bytes)),
            is_dir: n.as_ref().is_some_and(|n| n.is_dir), rest: n.is_none(), selected: false, pct: ss(if share > 0.0 && share < 0.01 { "<1%".into() } else { format!("{:.0}%", share * 100.0) }) }
    }).collect()));
    st.lens_nodes = entries.into_iter().map(|e| e.0).collect();
    st.lens_checked = vec![false; st.lens_nodes.len()];
    a.set_lens_w(w); a.set_lens_h(h);
    a.set_lens_total(ss(fmt::bytes(total)));
    a.set_lens_busy(false);
    receipt(ui, st);
}

/// Show the ticks in Space Lens, and what they add up to.
fn lens_totals(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let t = a.get_bubbles();
    for (i, on) in st.lens_checked.iter().enumerate() { if let Some(mut r) = t.row_data(i) { if r.selected != *on { r.selected = *on; t.set_row_data(i, r); } } }
    let picked = || st.lens_nodes.iter().zip(&st.lens_checked).filter(|x| *x.1).filter_map(|x| x.0.as_ref());
    a.set_lens_sel_count(picked().count() as i32); a.set_lens_sel_size(ss(fmt::bytes(picked().map(|n| n.bytes).sum())));
    receipt(ui, st);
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
    if f.manual { v.push(r(ic::INFO, 1, "Never picked for you. Tick it yourself if you want it gone.")); }
    if f.scope == Scope::System { v.push(r(ic::LOCK, 1, "Cleaning system areas asks for admin permission via polkit.")); }
    v
}

/// Swap theme colours in one step: transitions are paused for a moment so the whole window changes at once.
fn retheme(ui: &MainWindow, st: &mut State, f: impl Fn(&Theme)) {
    let t = ui.global::<Theme>();
    t.set_motion(false);
    f(&t);
    os::frame(ui);
    st.motion_timer.start(TimerMode::SingleShot, Duration::from_millis(60), || { ctx(|ui, st| ui.global::<Theme>().set_motion(!st.cfg.reduce_motion)); });
}

fn nav(ui: &MainWindow, st: &mut State, p: i32) {
    let a = ui.global::<AppState>();
    a.set_page(p);
    st.last_click = None;
    receipt(ui, st);
    if p != 8 { st.mon_timer.stop(); }
    match p {
        4 => if st.lens_nodes.is_empty() { let h = paths::home(); load_lens(ui, st, h); },
        6 => uninst::open(ui, st),
        7 => load_startup(ui, st),
        8 => { mon_tick(ui, st); st.mon_timer.start(TimerMode::Repeated, Duration::from_millis(1000), || { ctx(|ui, st| mon_tick(ui, st)); }); }
        9 => held::load(ui, st),
        13 => load_hist(ui, st),
        _ => {}
    }
}

/// Move files with `work`. Until it is done the lists stay as they are: a second move, or a tick in between, could take
/// the copy that the first one counts on.
fn run_trash(ui: &MainWindow, st: &State, work: impl FnOnce(&Config) -> clean::Report + Send + 'static, done: impl FnOnce(&MainWindow, &mut State, clean::Report) + Send + 'static) {
    if moving(ui) { return; }
    ui.global::<AppState>().set_moving(true);
    let cfg = st.cfg.clone();
    std::thread::spawn(move || { let rep = work(&cfg); post(move |ui, st| { ui.global::<AppState>().set_moving(false); done(ui, st, rep) }); });
}
fn moving(ui: &MainWindow) -> bool { ui.global::<AppState>().get_moving() }
/// `n` things go for good when Quarantine is off, so that needs a yes first.
fn unless_for_good(ui: &MainWindow, st: &mut State, n: usize, go: impl FnOnce(&MainWindow, &mut State) + 'static) {
    if n == 0 || st.cfg.dry_run || st.cfg.quarantine_days > 0 { go(ui, st) } else { ask(ui, st, 6, "", Ask::Files(n, Box::new(go))) }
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

/// What was done and what was not, line by line. A toast has no room for the reasons.
fn show_results(ui: &MainWindow, title: &str, rows: Vec<(String, String, bool)>) {
    let a = ui.global::<AppState>();
    a.set_result_title(ss(title));
    a.set_results(model(rows.into_iter().map(|(name, note, ok)| ResultRow { name: ss(name), note: ss(note), ok }).collect()));
    a.set_result_open(true);
}
/// The same for files that were moved: what stayed, and why.
fn report(ui: &MainWindow, st: &mut State, rep: &clean::Report, dry: bool) {
    if rep.errors.is_empty() { toast(ui, st, &report_msg(rep, dry)); return; }
    let row = |e: &String| { let (p, why) = e.split_once(": ").unwrap_or(("", e)); (tilde(std::path::Path::new(p)), why.to_string(), false) };
    show_results(ui, &report_msg(rep, dry), rep.errors.iter().take(200).map(row).collect());
}

fn wire(ui: &MainWindow) {
    let a = ui.global::<AppState>();
    a.on_nav(|p| { ctx(|ui, st| { if ui.global::<AppState>().get_page() != p { st.snd.play(sound::Sfx::Nav); } nav(ui, st, p) }); });
    a.on_scan(|| { ctx(|ui, st| start_scan(ui, st)); });
    a.on_clean(|s| { ctx(|ui, st| start_clean(ui, st, s)); });
    a.on_toggle_rule(|id| { ctx(|ui, st| { let id = id.to_string(); if st.findings.iter().any(|f| f.id == id && f.hold != Hold::None) { return; } 
        // the rows of this page, in the order they are shown
        let scope = scope_of(ui);
        let rows: Vec<(String, bool)> = st.findings.iter().filter(|f| in_scope(f, scope)).map(|f| (f.id.clone(), f.hold == Hold::None)).collect();
        let Some(i) = rows.iter().position(|r| r.0 == id) else { return };
        let Some((_, span)) = pick::click(ui, st, i as i32, rows.len()) else { return };
        let on = !st.selected.contains(&id);
        for (id, free) in &rows[span] { if on && *free { st.selected.insert(id.clone()); st.unticked.remove(id); } else { st.selected.remove(id); if !on { st.unticked.insert(id.clone()); } } }
        refresh(ui, st);
    }); });
    a.on_preset(|p| { ctx(|ui, st| {
        let thr = st.cfg.risk_auto;
        let scope = scope_of(ui);
        match p { 0 => set_selection(st, scope, |f| pickable(f) && f.risk <= thr), 1 => set_selection(st, scope, |_| false), _ => set_selection(st, scope, pickable) }
        let here = || st.findings.iter().filter(|f| in_scope(f, scope)).map(|f| f.id.clone());
        if p == 1 { st.unticked.extend(here()); } else { for id in here() { st.unticked.remove(&id); } }
        ui.global::<AppState>().set_target(0.0);
        refresh(ui, st);
    }); });
    a.on_set_target(|v| { ctx(|ui, st| {
        let pool = reclaimable(st);
        let cands: Vec<(usize, u64, f32)> = st.findings.iter().enumerate().filter(|(_, f)| f.cat.group() < 3 && pickable(f) && risk::tier(f.risk) != Tier::Risky).map(|(i, f)| (i, f.bytes, f.risk)).collect();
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
        a.set_sheet_action(ss(if f.hold == Hold::ViewOnly { f.desc.clone() } else if f.in_use { "The related app is running. Close it first so it can be cleaned safely.".to_string() } else { match tier {
            _ if st.cfg.quarantine_days == 0 && f.scope != Scope::System => "Deleted for good, because Quarantine is off in Settings.".to_string(),
            // only a fixed list of caches is deleted without a stop in Quarantine
            Tier::Safe if !f.direct => format!("Moved to Quarantine for {} days so it can be restored.", st.cfg.quarantine_days),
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
        if a.get_dupe_busy() || a.get_moving() { return; }
        a.set_dupe_busy(true); a.set_dupes(model(vec![])); a.set_dupe_sel_count(0); st.dup_at = fmt::now();
        let pr = Arc::new(dupes::Progress::default()); st.dup_prog = pr.clone();
        let p2 = pr.clone();
        st.dup_timer.start(TimerMode::Repeated, Duration::from_millis(150), move || { ctx(|ui, _| {
            let a = ui.global::<AppState>();
            a.set_dupe_phase(p2.phase.load(Ordering::Relaxed) as i32); a.set_dupe_scanned(p2.scanned.load(Ordering::Relaxed) as i32);
        }); });
        let min = st.cfg.dup_min_kb * 1024;
        let home = paths::home();
        let roots: Vec<PathBuf> = ["Documents", "Downloads", "Pictures", "Music", "Videos", "Movies", "Desktop", "Dokumen", "Unduhan", "Gambar", "Musik"].iter().map(|d| home.join(d)).filter(|p| p.is_dir()).collect();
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
                st.last_click = None;
                dup_totals(ui, st);
            });
        });
    }); });
    a.on_dupe_toggle(|i| { ctx(|ui, st| {
        if moving(ui) { return; }
        let len = st.dup_rows.len();
        let Some((i, span)) = pick::click(ui, st, i, len) else { return };
        if st.dup_rows[i].1.is_none() { return; }
        let to = !st.dup_checked[i];
        if !pick::tick_copies(&copies(st), &mut st.dup_checked, span, to) { toast(ui, st, "One copy of each always stays"); }
        dup_totals(ui, st);
    }); });
    a.on_dupes_all(|on| { ctx(|ui, st| {
        if moving(ui) { return; }
        // all of them, except the copy that the scan chose to keep
        let rows = ui.global::<AppState>().get_dupes();
        for i in 0..st.dup_rows.len() { st.dup_checked[i] = on && st.dup_rows[i].1.is_some() && rows.row_data(i).is_some_and(|r| !r.keep); }
        dup_totals(ui, st);
    }); });
    a.on_dupes_clean(|| { ctx(|ui, st| {
        let seen = st.dup_at;
        let list = pick::duplicates(&st.dup_rows, &st.dup_checked);
        if list.is_empty() || moving(ui) { return; }
        let dry = st.cfg.dry_run;
        unless_for_good(ui, st, list.len(), move |ui, st| run_trash(ui, st, move |cfg| clean::trash_duplicates(&list, seen, cfg, "Duplicates"), move |ui, st, rep| {
            report(ui, st, &rep, dry);
            if !dry { st.last_click = None; st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed);
                let a = ui.global::<AppState>();
                let mut keep_rows = vec![]; let mut nr = vec![]; let mut nc = vec![];
                let model_rows = a.get_dupes();
                for i in 0..st.dup_rows.len() {
                    if st.dup_checked[i] && st.dup_rows[i].1.as_ref().is_some_and(|(p, _)| gone(p)) { continue; }
                    if let Some(r) = model_rows.row_data(i) { keep_rows.push(r); nr.push(st.dup_rows[i].clone()); nc.push(st.dup_checked[i]); }
                }
                st.dup_rows = nr; st.dup_checked = nc; prune_groups(&mut keep_rows, st);
                a.set_dupe_groups(keep_rows.iter().filter(|r| r.kind == 0).count() as i32);
                let left: u64 = { let mut n: std::collections::HashMap<usize, (u64, u64)> = Default::default(); for r in &st.dup_rows { if let Some((_, b)) = &r.1 { let e = n.entry(r.0).or_default(); e.0 += 1; e.1 = *b; } } n.values().map(|(c, b)| (c - 1) * b).sum() };
                a.set_dupe_wasted(ss(fmt::bytes(left)));
                a.set_dupes(model(keep_rows)); dup_totals(ui, st);
            }
        }));
    }); });

    // lens
    a.on_lens_click(|i| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_lens_busy() { return; }
        let Some(Some(n)) = usize::try_from(i).ok().and_then(|i| st.lens_nodes.get(i)).cloned() else { return };
        if n.is_dir && !a.get_lens_picking() { load_lens(ui, st, n.path); return; }
        let len = st.lens_nodes.len();
        let Some((i, span)) = pick::click(ui, st, i, len) else { return };
        let to = !st.lens_checked[i];
        if to { if let Err(e) = lens::may_move(&n) { toast(ui, st, &e); return; } }
        for j in span { st.lens_checked[j] = to && st.lens_nodes[j].as_ref().is_some_and(|n| lens::may_move(n).is_ok()); }
        lens_totals(ui, st);
    }); });
    a.on_lens_pick(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        a.set_lens_picking(!a.get_lens_picking());
        if !a.get_lens_picking() { st.lens_checked.fill(false); }
        lens_totals(ui, st);
    }); });
    a.on_lens_all(|on| { ctx(|ui, st| {
        for i in 0..st.lens_nodes.len() { st.lens_checked[i] = on && st.lens_nodes[i].as_ref().is_some_and(|n| lens::may_move(n).is_ok()); }
        if on && !st.lens_checked.contains(&true) { toast(ui, st, "Nothing here can be moved"); }
        lens_totals(ui, st);
    }); });
    a.on_lens_up(|| { ctx(|ui, st| { if let Some(p) = st.lens_path.parent() { let p = p.to_path_buf(); load_lens(ui, st, p); } }); });
    a.on_lens_goto(|k| { ctx(|ui, st| { let p = if k == 0 { paths::home() } else { PathBuf::from("/") }; load_lens(ui, st, p); }); });
    a.on_lens_trash(|| { ctx(|ui, st| {
        let nodes: Vec<lens::Node> = st.lens_nodes.iter().zip(&st.lens_checked).filter(|x| *x.1).filter_map(|x| x.0.clone()).collect();
        if nodes.is_empty() || ui.global::<AppState>().get_lens_busy() || moving(ui) { return; }
        let (dry, seen) = (st.cfg.dry_run, st.lens_at);
        ui.global::<AppState>().set_lens_busy(true);
        run_trash(ui, st, move |cfg| clean::trash_picked(&nodes, seen, cfg, "Space Lens"), move |ui, st, rep| {
            report(ui, st, &rep, dry);
            ui.global::<AppState>().set_lens_picking(false);
            let p = st.lens_path.clone(); load_lens(ui, st, p);
        });
    }); });

    // large files
    a.on_large_scan(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_large_busy() || a.get_moving() { return; }
        a.set_large_busy(true); a.set_large(model(vec![])); a.set_large_sel_count(0); st.large_at = fmt::now();
        let min = st.cfg.large_min_mb * 1024 * 1024;
        let home = paths::home();
        std::thread::spawn(move || {
            let v = lens::largest(&[home], min, 150, fmt::now());
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                let tot: u64 = v.iter().map(|b| b.bytes).sum();
                a.set_large(model(v.iter().map(|b| FileRow { name: ss(b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                    sub: ss(b.path.parent().map(tilde).unwrap_or_default()), size: ss(fmt::bytes(b.bytes)),
                    age: ss(fmt::age(b.mtime_days)), checked: false, icon: file_icon(&b.path.to_string_lossy()) }).collect()));
                a.set_large_total(ss(fmt::bytes(tot))); a.set_large_done(true);
                st.large_checked = vec![false; v.len()]; st.large = v;
                st.last_click = None;
                a.set_large_busy(false); large_totals(ui, st);
            });
        });
    }); });
    a.on_large_toggle(|i| { ctx(|ui, st| {
        if moving(ui) { return; }
        let len = st.large_checked.len();
        let Some((i, span)) = pick::click(ui, st, i, len) else { return };
        let to = !st.large_checked[i];
        st.large_checked[span].fill(to);
        large_totals(ui, st);
    }); });
    a.on_large_all(|on| { ctx(|ui, st| { if moving(ui) { return; } st.large_checked.fill(on); large_totals(ui, st); }); });
    a.on_large_clean(|| { ctx(|ui, st| {
        let list: Vec<(PathBuf, u64)> = st.large.iter().enumerate().filter(|(i, _)| st.large_checked[*i]).map(|(_, b)| (b.path.clone(), b.bytes)).collect();
        let dry = st.cfg.dry_run;
        if list.is_empty() || moving(ui) { return; }
        let seen = st.large_at;
        unless_for_good(ui, st, list.len(), move |ui, st| run_trash(ui, st, move |cfg| clean::trash_seen(&list, seen, cfg, "Large files"), move |ui, st, rep| {
            report(ui, st, &rep, dry);
            if !dry {
                st.last_click = None;
                st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed);
                let keep: Vec<usize> = (0..st.large.len()).filter(|i| !st.large_checked[*i] || !gone(&st.large[*i].path)).collect();
                let a = ui.global::<AppState>(); let m = a.get_large();
                let rows: Vec<FileRow> = keep.iter().filter_map(|&i| m.row_data(i)).collect();
                st.large = keep.iter().map(|&i| st.large[i].clone()).collect(); st.large_checked = vec![false; st.large.len()];
                a.set_large(model(rows)); a.set_large_total(ss(fmt::bytes(st.large.iter().map(|b| b.bytes).sum()))); large_totals(ui, st);
            }
        }));
    }); });

    // media
    a.on_media_scan(|| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        if a.get_media_busy() || a.get_moving() { return; }
        a.set_media_busy(true); a.set_media(model(vec![])); a.set_media_sel_count(0); st.media_at = fmt::now();
        let (ad, ld) = (st.cfg.artifact_days as f32 / 3.0, st.cfg.artifact_days as f32);
        std::thread::spawn(move || {
            let v = media::scan(30.0f32.min(ad.max(14.0)), 14.0, ld.max(30.0));
            post(move |ui, st| {
                let a = ui.global::<AppState>();
                let tot: u64 = v.iter().map(|b| b.bytes).sum();
                a.set_media(model(v.iter().map(|b| { let n = b.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(); let i = file_icon(&n);
                    let is_dir = b.path.is_dir();
                    FileRow { name: ss(n), sub: ss(format!("{}, {}", b.kind.label(), b.path.parent().map(tilde).unwrap_or_default())), size: ss(fmt::bytes(b.bytes)),
                        age: ss(fmt::age(b.age_days)), checked: false, icon: if is_dir { ic::FOLDER } else { i } } }).collect()));
                a.set_media_total(ss(fmt::bytes(tot))); a.set_media_done(true);
                st.media_checked = vec![false; v.len()]; st.media = v;
                st.last_click = None;
                a.set_media_busy(false); media_totals(ui, st);
            });
        });
    }); });
    a.on_media_toggle(|i| { ctx(|ui, st| {
        if moving(ui) { return; }
        let len = st.media_checked.len();
        let Some((i, span)) = pick::click(ui, st, i, len) else { return };
        let to = !st.media_checked[i];
        st.media_checked[span].fill(to);
        media_totals(ui, st);
    }); });
    a.on_media_all(|on| { ctx(|ui, st| { if moving(ui) { return; } st.media_checked.fill(on); media_totals(ui, st); }); });
    a.on_media_clean(|| { ctx(|ui, st| {
        let list: Vec<(PathBuf, u64)> = st.media.iter().enumerate().filter(|(i, _)| st.media_checked[*i]).map(|(_, b)| (b.path.clone(), b.bytes)).collect();
        let dry = st.cfg.dry_run;
        if list.is_empty() || moving(ui) { return; }
        let seen = st.media_at;
        unless_for_good(ui, st, list.len(), move |ui, st| run_trash(ui, st, move |cfg| clean::trash_seen(&list, seen, cfg, "Media & downloads"), move |ui, st, rep| {
            report(ui, st, &rep, dry);
            if !dry {
                st.last_click = None;
                st.cfg.total_freed += rep.freed; st.cfg.cleans += 1; st.cfg.save(); record_clean(st, rep.freed);
                let keep: Vec<usize> = (0..st.media.len()).filter(|i| !st.media_checked[*i] || !gone(&st.media[*i].path)).collect();
                let a = ui.global::<AppState>(); let m = a.get_media();
                let rows: Vec<FileRow> = keep.iter().filter_map(|&i| m.row_data(i)).collect();
                st.media = keep.iter().map(|&i| st.media[i].clone()).collect(); st.media_checked = vec![false; st.media.len()];
                a.set_media(model(rows)); a.set_media_total(ss(fmt::bytes(st.media.iter().map(|b| b.bytes).sum()))); media_totals(ui, st);
            }
        }));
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
                receipt(ui, st);
            });
        });
    }); });
    // updater
    a.on_upd_refresh(|| { ctx(|ui, st| start_updates(ui, st, true)); });

    // Linux Doctor, or Mac Doctor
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
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from(docnux_core::BIN));
        match schedule::apply(f, &exe) {
            Ok(()) => { st.cfg.schedule = v as u8; st.cfg.save(); ui.global::<AppState>().set_schedule(v);
                toast(ui, st, os::scheduled(v)); }
            Err(e) => toast(ui, st, &format!("Failed to set schedule: {e}")),
        }
    }); });

    // apps
    a.on_app_query_edited(|_| { ctx(uninst::filter); });
    a.on_app_toggle(|i| { ctx(|ui, st| uninst::toggle(ui, st, i)); });
    a.on_app_all(|on| { ctx(|ui, st| uninst::all(ui, st, on)); });
    a.on_app_show(|v| { ctx(|ui, st| uninst::view(ui, st, v)); });
    a.on_app_order(|o| { ctx(|ui, st| { ui.global::<AppState>().set_app_sort(o); uninst::filter(ui, st); }); });
    a.on_app_reload(|| { ctx(uninst::load); });
    a.on_app_left_toggle(|| { ctx(|ui, st| { let a = ui.global::<AppState>(); a.set_app_left(!a.get_app_left()); uninst::filter(ui, st); }); });
    a.on_app_parts(|i| { ctx(|ui, st| uninst::open_parts(ui, st, i)); });
    a.on_parts_close(|| { ctx(uninst::close_parts); });
    a.on_part_toggle(|i| { ctx(|ui, st| uninst::toggle_part(ui, st, i)); });
    a.on_parts_ask_reset(|| { ctx(|ui, st| {
        let Some(job) = uninst::reset_job(st) else { toast(ui, st, "Tick what the reset should clear first"); return };
        let name = job.app.name.clone();
        ask(ui, st, 4, &name, Ask::Reset(job));
    }); });
    a.on_result_close(|| { ctx(|ui, _| ui.global::<AppState>().set_result_open(false)); });
    // anything that cannot be undone asks first
    a.on_ask(|kind, id, name| { ctx(|ui, st| {
        let what = match kind {
            0 => Ask::Delete(st.held.iter().map(|b| (b.store, b.id)).collect()),
            1 => Ask::Delete(if id.is_empty() { held::picks(st) } else { held::parse(&id).into_iter().collect() }),
            2 => Ask::Uninstall(uninst::jobs(ui, st)),
            5 => Ask::Gone(uninst::jobs(ui, st)),
            _ => match id.parse() { Ok(p) => Ask::EndProcess(p), Err(_) => return },
        };
        if matches!(&what, Ask::Delete(v) if v.is_empty()) || matches!(&what, Ask::Uninstall(v) | Ask::Gone(v) if v.is_empty()) { return; }
        ask(ui, st, kind, &name, what);
    }); });
    a.on_ask_quit(|| { ctx(uninst::quit); });
    a.on_ask_reveal(|| { ctx(|_, st| uninst::reveal(st)); });
    a.on_ask_no(|| { ctx(|ui, st| { st.pending = None; ui.global::<AppState>().set_ask_open(false); }); });
    a.on_ask_yes(|| { ctx(|ui, st| {
        ui.global::<AppState>().set_ask_open(false);
        match st.pending.take() {
            Some(Ask::Delete(keys)) => held::act(ui, st, keys, false),
            Some(Ask::Uninstall(jobs)) => uninst::run(ui, st, jobs, "removed"),
            Some(Ask::Gone(jobs)) => uninst::run(ui, st, jobs, "cleaned up"),
            Some(Ask::Reset(job)) => { uninst::close_parts(ui, st); uninst::run(ui, st, vec![job], "reset"); }
            Some(Ask::Files(_, go)) => go(ui, st),
            Some(Ask::EndProcess(pid)) => { let ok = monitor::terminate(pid); toast(ui, st, if ok { "Asked the process to quit" } else { "You are not allowed to end that process" }); }
            None => {}
        }
    }); });
    a.on_startup_toggle(|i| { ctx(|_, st| {
        let Some(e) = st.startup.get(i as usize).cloned() else { return };
        // on a Mac this can wait for a password
        std::thread::spawn(move || {
            let r = startup::set(&e, !e.enabled);
            post(move |ui, st| { if let Err(m) = r { toast(ui, st, &format!("Failed: {m}")); } load_startup(ui, st); });
        });
    }); });
    a.on_grant(|| { ctx(|ui, _| ui.global::<AppState>().set_grant_open(true)); });
    a.on_grant_no(|| { ctx(|ui, _| ui.global::<AppState>().set_grant_open(false)); });
    a.on_grant_yes(|| { ctx(|ui, st| {
        ui.global::<AppState>().set_grant_open(false);
        os::open_place("full-disk");
        // macOS does not tell when the switch is turned on, so look now and then
        st.grant_timer.start(TimerMode::Repeated, Duration::from_secs(2), || { ctx(|ui, st| {
            if !os::full_disk() { return; }
            st.grant_timer.stop();
            ui.global::<AppState>().set_full_disk(true);
            if ui.global::<AppState>().get_scan_state() == 2 { start_scan(ui, st); }
        }); });
    }); });
    a.on_open_place(|what| os::open_place(&what));
    a.on_boost_memory(|| { ctx(|ui, st| {
        toast(ui, st, "Requesting permission to drop the page cache…");
        std::thread::spawn(|| {
            let r = proto::call(&proto::Request::DropCaches);
            post(move |ui, st| match r { Ok(r) if r.ok => toast(ui, st, "Page cache dropped"), Ok(r) => toast(ui, st, &format!("Failed: {}", r.message)), Err(e) => toast(ui, st, &format!("Failed: {e}")) });
        });
    }); });

    a.on_q_restore(|id| { ctx(|ui, st| held::act(ui, st, held::parse(&id).into_iter().collect(), true)); });
    a.on_q_restore_picked(|| { ctx(|ui, st| { let k = held::picks(st); held::act(ui, st, k, true); }); });
    a.on_q_toggle(|i| { ctx(|ui, st| held::toggle(ui, st, i)); });
    a.on_q_all(|on| { ctx(|ui, st| held::all(ui, st, on)); });
    a.on_set_dark(|v| { ctx(|ui, st| { st.cfg.dark = v; st.cfg.save(); retheme(ui, st, |t| t.set_dark(v)); }); });
    a.on_set_accent(|i| { ctx(|ui, st| { let i = i.clamp(0, 5); st.cfg.accent = i as u8; st.cfg.save(); retheme(ui, st, |t| t.set_accent_id(i)); }); });
    a.on_set_motion(|v| { ctx(|ui, st| { st.cfg.reduce_motion = !v; st.cfg.save(); st.motion_timer.stop(); ui.global::<Theme>().set_motion(v); kick(ui, st); }); });
    a.on_tap(|| { ctx(|_, st| st.snd.play(sound::Sfx::Tap)); });
    a.on_set_sound(|v| { ctx(|ui, st| { st.cfg.sound = v; st.cfg.save(); st.snd.on = v; ui.global::<AppState>().set_sound_on(v); if v { st.snd.play(sound::Sfx::Success); } }); });
    a.on_set_dry(|v| { ctx(|ui, st| { st.cfg.dry_run = v; st.cfg.save(); ui.global::<AppState>().set_dry_run(v); }); });
    a.on_bump(|w, d| { ctx(|ui, st| {
        let a = ui.global::<AppState>();
        match w {
            0 => st.cfg.quarantine_days = (st.cfg.quarantine_days as i32 + d).clamp(*docnux_core::config::KEEP_DAYS.start() as i32, *docnux_core::config::KEEP_DAYS.end() as i32) as u32,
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

/// Ask before something that cannot simply be taken back. More than one thing is listed, so that nothing goes unseen.
fn ask(ui: &MainWindow, st: &mut State, kind: i32, name: &str, what: Ask) {
    let a = ui.global::<AppState>();
    // `on` is for a file that goes along with the line above it
    let line = |n: String, b: u64, on: bool| RLine { name: ss(n), value: ss(fmt::bytes(b)), on };
    let of = |j: &Job| std::iter::once(line(j.app.name.clone(), j.bytes(), false)).chain(j.parts.iter().map(|p| line(tilde(&p.path), p.bytes, true))).collect::<Vec<_>>();
    let lines: Vec<RLine> = match &what {
        Ask::Uninstall(v) | Ask::Gone(v) => v.iter().flat_map(of).collect(),
        Ask::Reset(j) => of(j),
        Ask::Delete(v) if kind == 1 => v.iter().filter_map(|k| held::name(st, *k)).map(|(n, b)| line(n, b, false)).collect(),
        _ => vec![],
    };
    let admin = match &what {
        Ask::Uninstall(v) | Ask::Gone(v) => v.iter().any(|j| os::needs_admin(j)),
        Ask::Reset(j) => os::needs_admin(j),
        Ask::Delete(v) => v.iter().any(|k| k.0 == quarantine::Store::Locked),
        Ask::EndProcess(_) | Ask::Files(..) => false,
    };
    // the only batch that is ticked has no name in the call
    a.set_ask_name(ss(if name.is_empty() { lines.first().map_or("", |l| l.name.as_str()) } else { name }));
    a.set_ask_count(if let Ask::Files(n, _) = &what { *n as i32 } else { lines.iter().filter(|l| !l.on).count() as i32 });
    a.set_ask_lines(model(lines));
    a.set_ask_admin(admin); a.set_ask_kind(kind); a.set_ask_open(true);
    st.pending = Some(what);
    uninst::watch(ui, st);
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

/// The group of every row in Duplicates, `None` for a heading.
fn copies(st: &State) -> Vec<Option<usize>> { st.dup_rows.iter().map(|r| r.1.as_ref().map(|_| r.0)).collect() }

fn gone(p: &std::path::Path) -> bool { std::fs::symlink_metadata(p).is_err() }

fn dup_totals(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    let rows = a.get_dupes();
    for (i, on) in st.dup_checked.iter().enumerate() { if let Some(mut r) = rows.row_data(i) { if r.checked != *on { r.checked = *on; rows.set_row_data(i, r); } } }
    let (mut b, mut n) = (0u64, 0);
    for (i, r) in st.dup_rows.iter().enumerate() { if st.dup_checked[i] { if let Some((_, s)) = &r.1 { b += s; n += 1; } } }
    a.set_dupe_sel_text(ss(fmt::bytes(b))); a.set_dupe_sel_count(n);
    receipt(ui, st);
}
fn large_totals(ui: &MainWindow, st: &State) {
    let a = ui.global::<AppState>();
    pick::show_files(a.get_large(), &st.large_checked);
    let (mut b, mut n) = (0u64, 0);
    for (i, f) in st.large.iter().enumerate() { if st.large_checked[i] { b += f.bytes; n += 1; } }
    a.set_large_sel_text(ss(fmt::bytes(b))); a.set_large_sel_count(n);
    receipt(ui, st);
}

/// The app, or a command. `version` is that of Docnux or DocMac.
pub fn run(version: &'static str) {
    os::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::run(&args, version) { return; }
    if !os::has_display() {
        eprintln!("No graphical display detected. Falling back to CLI mode.\n");
        cli::run(&["--scan".to_string()], version);
        return;
    }
    paths::migrate_legacy();
    if let Ok(exe) = std::env::current_exe() { std::thread::spawn(move || schedule::migrate_legacy(&exe)); }
    let cfg = Config::load();
    let distro = distro::detect();
    os::renderer();
    let ui = match MainWindow::new() { Ok(u) => u, Err(e) => { eprintln!("Failed to open window: {e}\nTry: SLINT_BACKEND=winit-software {0}, or CLI mode: {0} --scan", docnux_core::BIN); std::process::exit(1); } };
    let _tray = os::window(&ui);
    {
        let a = ui.global::<AppState>();
        sync_settings(&a, &cfg);
        let t = ui.global::<Theme>();
        t.set_dark(cfg.dark); t.set_accent_id((cfg.accent as i32).min(5)); t.set_motion(!cfg.reduce_motion);
        a.set_version(ss(version));
        a.set_brand(ss(NAME)); a.set_mac(cfg!(target_os = "macos")); a.set_full_disk(os::full_disk());
        a.set_distro(ss(&distro.name));
        a.set_helper_path(ss(proto::helper_path().map(|p| p.display().to_string()).unwrap_or_default()));
    }
    let disk = lens::disk(std::path::Path::new("/"));
    let qd = cfg.quarantine_days;
    let cfg_sound = cfg.sound;
    ST.with(|s| *s.borrow_mut() = Some(State {
        motion_timer: Timer::default(), pending: None, checks: vec![], media: vec![], media_checked: vec![], hist: history::Hist::load(), pending_fix: None,
        cfg, distro, findings: vec![], selected: HashSet::new(), unticked: HashSet::new(), scan_prog: Arc::new(scan::Progress::default()), flash: None,
        sp: [Sp::default(); 4], feed: Tween::done(), ticker: Timer::default(), prog_timer: Timer::default(), dup_timer: Timer::default(), mon_timer: Timer::default(), toast_timer: Timer::default(), grant_timer: Timer::default(), ask_timer: Timer::default(), ask_ticks: 0,
        dup_prog: Arc::new(dupes::Progress::default()), snd: sound::Sound::new(cfg_sound), dup_rows: vec![], dup_checked: vec![], dup_at: 0, lens_at: 0, large_at: 0, media_at: 0, lens_path: paths::home(), lens_nodes: vec![], lens_checked: vec![],
        large: vec![], large_checked: vec![], apps: Default::default(), held: vec![], held_picked: HashSet::new(), last_click: None, startup: vec![], sampler: Sampler::new(),
        cpu_hist: VecDeque::new(), net_hist: VecDeque::new(), disk,
    }));
    UIW.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    wire(&ui);
    post(|ui, _| os::frame(ui)); // once the window is there
    ctx(|ui, st| { set_disk(ui, st); receipt(ui, st); });
    std::thread::spawn(move || { quarantine::purge_old(qd); });
    if let Some(p) = std::env::var("DOCNUX_PAGE").ok().and_then(|v| v.parse::<i32>().ok()) { ctx(|ui, st| nav(ui, st, p)); }
    if std::env::var_os("DOCNUX_DOCTOR").is_some() { ui.global::<AppState>().invoke_doctor_run(); }
    if std::env::var_os("DOCNUX_MEDIA").is_some() { ui.global::<AppState>().invoke_media_scan(); }
    if std::env::var_os("DOCNUX_AUTOSCAN").is_some() { ctx(|ui, st| start_scan(ui, st)); }
    if let Err(e) = ui.run() { eprintln!("{e}"); }
}
