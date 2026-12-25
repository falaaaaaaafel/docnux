//! The icon in the menu bar: live figures, the apps that use the most, and warnings. It is made with AppKit itself,
//! because the figures have to go on changing while the menu is open, and a click must never hit another app than the
//! one that is written there.
use crate::*;
use docnux_core::monitor::{self, Alarm, Sampler, Snapshot};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplicationActivationPolicy, NSCellImagePosition, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSMenuItemBadge, NSRunningApplication, NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSWorkspace};
use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer};
use std::cell::RefCell;

// what `AppState.bar-text` says
const NAMES: i32 = 0; // CPU, memory, disk, battery, network
const FREE: i32 = 10;
const CHARGING: i32 = 11;
const MOST: i32 = 12;
const QUIT_APP: i32 = 13;
const OPEN: i32 = 14;
const SCAN: i32 = 15;
const CARE: i32 = 16;
const QUIT: i32 = 17;
const FULL: i32 = 18;
const FULL_TEXT: i32 = 19;
const TIGHT: i32 = 20;
const TIGHT_TEXT: i32 = 21;
const MONITOR: i32 = 22;
const LEFT: i32 = 23;
fn say(ui: &MainWindow, what: i32, with: &str) -> String { ui.global::<AppState>().invoke_bar_text(what, ss(with)).to_string() }

// what a click does: the tag of an item. From APP on it is a place in `Bar::apps`
const PAGE: isize = 10;
const SHOW: isize = 1;
const START: isize = 2;
const END: isize = 3;
const LEFTOVERS: isize = 4;
const APP: isize = 1000;

#[derive(Clone, Copy, PartialEq)]
enum Line { Cpu, Memory, Disk, Battery, Network }
impl Line {
    const ALL: [Line; 5] = [Line::Cpu, Line::Memory, Line::Disk, Line::Battery, Line::Network];
    fn symbol(self) -> &'static str { match self { Line::Cpu => "cpu", Line::Memory => "memorychip", Line::Disk => "internaldrive", Line::Battery => "battery.100", Line::Network => "network" } }
    /// The page that says more about it.
    fn page(self) -> isize { if self == Line::Disk { 4 } else { 8 } }
    fn text(self, ui: &MainWindow, s: &Snapshot) -> Option<String> {
        Some(match self {
            Line::Cpu => format!("{:.0}%", s.cpu),
            Line::Memory => format!("{:.0}%  {}", s.mem_used as f32 / s.mem_total.max(1) as f32 * 100.0, fmt::bytes(s.mem_used)),
            Line::Disk => say(ui, FREE, &fmt::bytes(room().1)),
            Line::Battery => { let (n, on) = s.battery?; if on { say(ui, CHARGING, &format!("{n}%")) } else { format!("{n}%") } }
            Line::Network => format!("↓ {}  ↑ {}", fmt::rate(s.rx), fmt::rate(s.tx)),
        })
    }
}
/// Size of the disk and what is free on it.
fn room() -> (u64, u64) { let (total, used) = lens::disk(std::path::Path::new("/")); (total, total.saturating_sub(used)) }

struct Bar {
    item: Retained<NSStatusItem>, menu: Retained<NSMenu>, handler: Retained<Handler>, ui: Weak<MainWindow>,
    sampler: Sampler, ticks: u32,
    /// While the menu is open these stay the same, and only their figures change.
    lines: Vec<(Line, Retained<NSMenuItem>)>, apps: Vec<(PathBuf, Retained<NSMenuItem>)>,
    timer: Option<Retained<NSTimer>>,
    full: Alarm, tight: Alarm,
}
thread_local! { static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) }; }
fn with(f: impl FnOnce(&mut Bar, &MainWindow)) {
    BAR.with(|b| if let Ok(mut b) = b.try_borrow_mut() { if let Some(b) = b.as_mut() { if let Some(ui) = b.ui.upgrade() { f(b, &ui) } } })
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    struct Handler;

    unsafe impl NSObjectProtocol for Handler {}

    unsafe impl NSMenuDelegate for Handler {
        #[unsafe(method(menuNeedsUpdate:))]
        fn needs_update(&self, _: &NSMenu) { with(fill) }
        #[unsafe(method(menuWillOpen:))]
        fn will_open(&self, _: &NSMenu) { with(|b, _| b.follow()) }
        #[unsafe(method(menuDidClose:))]
        fn did_close(&self, _: &NSMenu) { with(|b, _| if let Some(t) = b.timer.take() { t.invalidate() }) }
    }

    impl Handler {
        #[unsafe(method(act:))]
        fn act(&self, from: &NSMenuItem) { act(from.tag()) }
    }
);
impl Handler {
    fn new(m: MainThreadMarker) -> Retained<Self> { let this = Self::alloc(m).set_ivars(()); unsafe { msg_send![super(this), init] } }
}

fn ns(s: &str) -> Retained<NSString> { NSString::from_str(s) }
fn badge(i: &NSMenuItem, s: &str) { i.setBadge(Some(&NSMenuItemBadge::initWithString(NSMenuItemBadge::alloc(), &ns(s)))); }
fn usage(a: &monitor::AppUse) -> String { format!("{:.0}%  {}", a.cpu, fmt::bytes(a.rss)) }

/// The apps with windows that a person can quit: where they are, their name, and the app itself.
fn open_apps() -> Vec<(PathBuf, String, Retained<NSRunningApplication>)> {
    let me = std::process::id() as i32;
    NSWorkspace::sharedWorkspace().runningApplications().iter().filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular && a.processIdentifier() != me)
        .filter_map(|a| Some((PathBuf::from(a.bundleURL()?.path()?.to_string()), a.localizedName()?.to_string(), a))).filter(|a| !a.0.ends_with("CoreServices/Finder.app")).collect()
}

/// Make the menu anew, right before it opens.
fn fill(b: &mut Bar, ui: &MainWindow) {
    let Some(m) = MainThreadMarker::new() else { return };
    let s = b.sampler.sample(true);
    let (menu, handler) = (b.menu.clone(), b.handler.clone());
    let make = |title: &str, tag: isize, symbol: &str| {
        let i = NSMenuItem::new(m);
        i.setTitle(&ns(title));
        i.setTag(tag);
        unsafe { i.setTarget(Some(&handler)); i.setAction(Some(sel!(act:))); }
        if !symbol.is_empty() { i.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(symbol), None).as_deref()); }
        i
    };
    menu.removeAllItems();
    b.lines.clear();
    for (n, l) in Line::ALL.into_iter().enumerate() {
        let Some(t) = l.text(ui, &s) else { continue };
        let i = make(&say(ui, NAMES + n as i32, ""), PAGE + l.page(), l.symbol());
        badge(&i, &t);
        menu.addItem(&i);
        b.lines.push((l, i));
    }
    b.apps.clear();
    let open = open_apps();
    for a in s.apps.iter().filter(|a| a.cpu >= 1.0 || a.rss >= 200 << 20) {
        let Some((path, name, _)) = open.iter().find(|o| o.0 == a.path) else { continue };
        if b.apps.is_empty() { menu.addItem(&NSMenuItem::separatorItem(m)); menu.addItem(&NSMenuItem::sectionHeaderWithTitle(&ns(&say(ui, MOST, "")), m)); }
        let i = make(name, 0, "");
        if let Some(p) = path.to_str() { let icon = NSWorkspace::sharedWorkspace().iconForFile(&ns(p)); icon.setSize(NSSize::new(16.0, 16.0)); i.setImage(Some(&icon)); }
        badge(&i, &usage(a));
        let sub = NSMenu::new(m);
        sub.addItem(&make(&say(ui, QUIT_APP, name), APP + b.apps.len() as isize, "xmark.circle"));
        sub.addItem(&make(&say(ui, MONITOR, ""), PAGE + 8, "waveform.path.ecg"));
        i.setSubmenu(Some(&sub));
        menu.addItem(&i);
        b.apps.push((path.clone(), i));
        if b.apps.len() == 5 { break; }
    }
    menu.addItem(&NSMenuItem::separatorItem(m));
    let left = ui.global::<AppState>().get_app_trashed();
    if !left.is_empty() { menu.addItem(&make(&say(ui, LEFT, &left), LEFTOVERS, "trash")); }
    for (what, tag, symbol) in [(OPEN, SHOW, "macwindow"), (SCAN, START, "sparkles"), (CARE, PAGE + 16, "wrench.and.screwdriver")] { menu.addItem(&make(&say(ui, what, ""), tag, symbol)); }
    menu.addItem(&NSMenuItem::separatorItem(m));
    menu.addItem(&make(&say(ui, QUIT, ""), END, ""));
}

impl Bar {
    /// Change the figures each second for as long as the menu is open.
    fn follow(&mut self) {
        let block = block2::RcBlock::new(|_: std::ptr::NonNull<NSTimer>| with(|b, ui| {
            let s = b.sampler.sample(true);
            for (l, i) in &b.lines { if let Some(t) = l.text(ui, &s) { badge(i, &t); } }
            for (p, i) in &b.apps { if let Some(a) = s.apps.iter().find(|a| a.path == *p) { badge(i, &usage(a)); } }
        }));
        // an open menu has a mode of its own, in which other timers stand still
        let t = unsafe { NSTimer::timerWithTimeInterval_repeats_block(1.0, true, &block) };
        unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&t, NSRunLoopCommonModes); }
        if let Some(old) = self.timer.replace(t) { old.invalidate(); }
    }
}

fn act(tag: isize) {
    match tag {
        END => { let _ = slint::quit_event_loop(); }
        SHOW => with(|_, ui| os::show(ui)),
        START => { with(|_, ui| os::show(ui)); post(|ui, st| { nav(ui, st, 0); smart_scan(ui, st); }); }
        LEFTOVERS => { with(|_, ui| os::show(ui)); post(uninst::show_trashed); }
        t if t >= APP => {
            let mut path = None;
            with(|b, _| path = b.apps.get((t - APP) as usize).map(|a| a.0.clone()));
            // as ⌘Q does: the app can still ask about unsaved work, or refuse
            if let Some((_, _, a)) = path.and_then(|p| open_apps().into_iter().find(|a| a.0 == p)) { a.terminate(); }
        }
        t if t >= PAGE => { with(|_, ui| os::show(ui)); post(move |ui, st| nav(ui, st, (t - PAGE) as i32)); }
        _ => {}
    }
}

/// Every 5 seconds: the text next to the icon, and a look at the disk and the memory.
fn tick(ui: &MainWindow, st: &mut State) {
    let (title, warn) = (st.cfg.bar_title, st.cfg.warn);
    let mut news = vec![];
    with(|b, _| {
        b.ticks += 1;
        // nobody sees the figures, so look less often
        if b.timer.is_some() || (title == 0 && b.ticks % 6 != 1) { return; }
        let s = b.sampler.sample(true);
        let (total, free) = room();
        if let Some(b) = MainThreadMarker::new().and_then(|m| b.item.button(m)) {
            b.setTitle(&ns(&match title { 1 => format!(" {:.0}%", s.cpu), 2 => format!(" {:.0}%", s.mem_used as f32 / s.mem_total.max(1) as f32 * 100.0), 3 => format!(" {}", fmt::bytes(free)), _ => String::new() }));
        }
        let low = monitor::nearly_full_below(total);
        if b.full.rise(total > 0 && free < low, free > low + low / 2) && warn { news.push((say(ui, FULL, ""), say(ui, FULL_TEXT, &fmt::bytes(free)))); }
        if b.tight.rise(s.pressure >= 4, s.pressure <= 1) && warn {
            let open = open_apps();
            let most = s.apps.iter().filter_map(|a| Some((a.rss, open.iter().find(|o| o.0 == a.path)?.1.clone()))).max().map_or(String::new(), |x| x.1);
            news.push((say(ui, TIGHT, ""), if most.is_empty() { String::new() } else { say(ui, TIGHT_TEXT, &most) }));
        }
    });
    if !news.is_empty() { std::thread::spawn(move || for (t, b) in news { schedule::notify(&t, &b); }); }
}
/// The text next to the icon was switched on, off, or to another figure.
pub fn changed(ui: &MainWindow, st: &mut State) { with(|b, _| b.ticks = 0); tick(ui, st); }

/// Put the icon in the menu bar. The result has to live as long as the window.
pub fn start(ui: &MainWindow) -> Option<Timer> {
    let m = MainThreadMarker::new()?;
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let (menu, handler) = (NSMenu::new(m), Handler::new(m));
    menu.setDelegate(Some(ProtocolObject::from_ref(&*handler)));
    if let Some(b) = item.button(m) {
        let icon = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(include_bytes!("../assets/menubar-dark.png")));
        // only its shape counts, and macOS gives it the colour that suits the bar
        if let Some(i) = &icon { i.setSize(NSSize::new(18.0, 18.0)); i.setTemplate(true); }
        b.setImage(icon.as_deref());
        b.setImagePosition(NSCellImagePosition::ImageLeading);
        b.setToolTip(Some(&ns(NAME)));
    }
    item.setMenu(Some(&menu));
    // for pictures: open the menu by itself
    if std::env::var_os("DOCNUX_MENU").is_some() {
        let i = item.clone();
        let block = block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| if let Some(b) = MainThreadMarker::new().and_then(|m| i.button(m)) { unsafe { b.performClick(None) } });
        unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&NSTimer::timerWithTimeInterval_repeats_block(6.0, false, &block), NSRunLoopCommonModes); }
    }
    BAR.with(|b| *b.borrow_mut() = Some(Bar { item, menu, handler, ui: ui.as_weak(), sampler: Sampler::new(), ticks: 0, lines: vec![], apps: vec![], timer: None, full: Alarm::default(), tight: Alarm::default() }));
    let t = Timer::default();
    t.start(TimerMode::Repeated, Duration::from_secs(5), || { ctx(tick); });
    Some(t)
}
