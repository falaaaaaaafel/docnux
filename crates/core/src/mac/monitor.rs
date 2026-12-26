//! Live CPU, memory, network and process figures. The Mach and sysctl calls behind them are the ones Activity Monitor's
//! command line relatives (top, vm_stat, netstat) use, and need no extra rights.
use crate::mac::sys;
use std::collections::HashMap;
use std::ffi::CString;
use std::mem::{size_of, zeroed};
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Proc { pub pid: u32, pub name: String, pub cpu: f32, pub rss: u64 }

/// macOS tells apps how hard it has to hold back because of heat, but no degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heat { Normal, Warm, Hot, Critical }
impl Heat { pub fn label(self) -> &'static str { match self { Heat::Normal => "Normal", Heat::Warm => "Warm", Heat::Hot => "Hot", Heat::Critical => "Very hot" } } }

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub cpu: f32, pub mem_used: u64, pub mem_total: u64, pub swap_used: u64, pub swap_total: u64,
    pub load: f32, pub uptime: u64, pub rx: f64, pub tx: f64, pub temp: Option<f32>, pub battery: Option<(u8, bool)>,
    pub procs: Vec<Proc>, pub cores: usize, pub heat: Option<Heat>,
    /// How short memory is: 1 not at all, 2 a little, 4 very
    pub pressure: u32,
    /// The apps with all their helpers, the hungriest first.
    pub apps: Vec<AppUse>,
}
/// What an app uses, together with everything that runs inside it.
#[derive(Clone, Debug)]
pub struct AppUse { pub path: PathBuf, pub cpu: f32, pub rss: u64 }

/// A disk of that size is nearly full when less than this is free.
pub fn nearly_full_below(total: u64) -> u64 { (total / 20).clamp(5 << 30, 20 << 30) }

/// Goes off once, and not again before all was well in between.
#[derive(Default)]
pub struct Alarm { seen: u8, on: bool }
impl Alarm {
    /// `bad` has to be so twice in a row, because a single look can be a coincidence.
    pub fn rise(&mut self, bad: bool, good: bool) -> bool {
        if good { *self = Alarm::default(); }
        self.seen = if bad { (self.seen + 1).min(2) } else { 0 };
        let now = self.seen == 2 && !self.on;
        self.on |= now;
        now
    }
}

pub struct Sampler {
    prev_cpu: (u64, u64), prev_net: (u64, u64), prev_proc: HashMap<u32, u64>, prev_t: Instant, ema: f32, init: bool,
    host: u32, heat: Option<c_int>, tick: f64,
}

extern "C" {
    fn notify_register_check(name: *const c_char, token: *mut c_int) -> u32;
    fn notify_get_state(token: c_int, state: *mut u64) -> u32;
}

/// A number or a plain structure from sysctl. `None` when macOS gives another size than asked for.
fn sysctl<T: Copy>(name: &str) -> Option<T> {
    let c = CString::new(name).ok()?;
    let mut v: T = unsafe { zeroed() };
    let mut n = size_of::<T>();
    let r = unsafe { libc::sysctlbyname(c.as_ptr(), &mut v as *mut T as *mut c_void, &mut n, std::ptr::null_mut(), 0) };
    (r == 0 && n == size_of::<T>()).then_some(v)
}

/// Bytes in and out since the start, over cable and Wi-Fi.
fn net() -> (u64, u64) {
    const ETHERNET: u8 = 6; // net/if_types.h; macOS counts Wi-Fi as this too
    let mut mib = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
    let mut n = 0usize;
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 6, std::ptr::null_mut(), &mut n, std::ptr::null_mut(), 0) } != 0 { return (0, 0); }
    let mut b = vec![0u8; n + 4096];
    n = b.len();
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 6, b.as_mut_ptr() as *mut c_void, &mut n, std::ptr::null_mut(), 0) } != 0 { return (0, 0); }
    let (mut at, mut rx, mut tx) = (0usize, 0u64, 0u64);
    while at + 4 <= n {
        let len = u16::from_ne_bytes([b[at], b[at + 1]]) as usize;
        if len == 0 { break; }
        if b[at + 3] as c_int == libc::RTM_IFINFO2 && at + size_of::<libc::if_msghdr2>() <= n {
            let m: libc::if_msghdr2 = unsafe { std::ptr::read_unaligned(b.as_ptr().add(at) as *const _) };
            let d = m.ifm_data;
            if d.ifi_type == ETHERNET { rx += d.ifi_ibytes; tx += d.ifi_obytes; }
        }
        at += len;
    }
    (rx, tx)
}

/// `pmset -g batt`: percent, and whether it is charging.
pub fn parse_battery(s: &str) -> Option<(u8, bool)> {
    let l = s.lines().find(|l| l.contains("InternalBattery"))?;
    let (head, rest) = l.split_once('%')?;
    let pct = head.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    let state = rest.trim_start_matches(';').split(';').next().unwrap_or("").trim().to_string();
    Some((pct, matches!(state.as_str(), "charging" | "charged" | "finishing charge" | "AC attached")))
}

/// The battery changes slowly and asking takes a moment, so it is asked in the background now and then.
fn battery() -> Option<(u8, bool)> {
    struct Last { at: Option<Instant>, v: Option<(u8, bool)> }
    static LAST: Mutex<Last> = Mutex::new(Last { at: None, v: None });
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if l.at.map_or(true, |t| t.elapsed() > Duration::from_secs(20)) {
        l.at = Some(Instant::now());
        std::thread::spawn(|| {
            let v = crate::scan::run_cmd("pmset", &["-g", "batt"]).and_then(|s| parse_battery(&s));
            LAST.lock().unwrap_or_else(|e| e.into_inner()).v = v;
        });
    }
    l.v
}

impl Default for Sampler { fn default() -> Self { Self::new() } }

#[allow(deprecated)] // libc would rather have another crate for the Mach calls; these three are stable
impl Sampler {
    pub fn new() -> Self {
        let mut t = -1;
        let heat = CString::new("com.apple.system.thermalpressurelevel").ok().filter(|c| unsafe { notify_register_check(c.as_ptr(), &mut t) } == 0).map(|_| t);
        let mut tb = libc::mach_timebase_info { numer: 0, denom: 0 };
        let tick = if unsafe { libc::mach_timebase_info(&mut tb) } == 0 && tb.denom > 0 { tb.numer as f64 / tb.denom as f64 } else { 1.0 };
        Sampler { prev_cpu: (0, 0), prev_net: (0, 0), prev_proc: HashMap::new(), prev_t: Instant::now(), ema: 0.0, init: false, host: unsafe { libc::mach_host_self() }, heat, tick }
    }

    pub fn sample(&mut self, with_procs: bool) -> Snapshot {
        let now = Instant::now();
        let dt = now.duration_since(self.prev_t).as_secs_f64().max(0.05);
        let mut s = Snapshot { cores: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1), ..Default::default() };

        let mut c: libc::host_cpu_load_info = unsafe { zeroed() };
        let mut n = libc::HOST_CPU_LOAD_INFO_COUNT;
        if unsafe { libc::host_statistics(self.host, libc::HOST_CPU_LOAD_INFO, &mut c as *mut _ as *mut _, &mut n) } == 0 {
            // user, system, idle, nice; 32 bit counters that start again at zero, so only differences count
            let t = c.cpu_ticks.map(|x| x as u64);
            let (total, idle) = (t.iter().sum::<u64>(), t[2]);
            let (pt, pi) = self.prev_cpu;
            if self.init && total > pt && idle >= pi {
                let raw = 100.0 * (1.0 - (idle - pi) as f32 / (total - pt) as f32);
                self.ema = 0.4 * raw.clamp(0.0, 100.0) + 0.6 * self.ema; // EWMA smoothing
            }
            self.prev_cpu = (total, idle);
        }
        s.cpu = self.ema;

        s.mem_total = sysctl::<u64>("hw.memsize").unwrap_or(0);
        let mut v: libc::vm_statistics64 = unsafe { zeroed() };
        let mut n = (size_of::<libc::vm_statistics64>() / 4) as u32;
        if unsafe { libc::host_statistics64(self.host, libc::HOST_VM_INFO64, &mut v as *mut _ as *mut _, &mut n) } == 0 {
            // what Activity Monitor calls Memory Used: of apps, wired, and compressed
            let pages = (v.internal_page_count as u64).saturating_sub(v.purgeable_count as u64) + v.wire_count as u64 + v.compressor_page_count as u64;
            s.mem_used = (pages * unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64).min(s.mem_total);
        }
        if let Some(x) = sysctl::<libc::xsw_usage>("vm.swapusage") { s.swap_total = x.xsu_total; s.swap_used = x.xsu_used; }
        s.pressure = sysctl::<u32>("kern.memorystatus_vm_pressure_level").unwrap_or(1);
        let mut l = [0f64; 1];
        if unsafe { libc::getloadavg(l.as_mut_ptr(), 1) } == 1 { s.load = l[0] as f32; }
        if let Some(t) = sysctl::<libc::timeval>("kern.boottime") { s.uptime = (crate::fmt::now() - t.tv_sec).max(0) as u64; }

        let (rx, tx) = net();
        if self.init && rx >= self.prev_net.0 && tx >= self.prev_net.1 { s.rx = (rx - self.prev_net.0) as f64 / dt; s.tx = (tx - self.prev_net.1) as f64 / dt; }
        self.prev_net = (rx, tx);

        let mut h = 0u64;
        s.heat = self.heat.filter(|t| unsafe { notify_get_state(*t, &mut h) } == 0).map(|_| match h { 0 => Heat::Normal, 1 => Heat::Warm, 2 => Heat::Hot, _ => Heat::Critical });
        s.battery = battery();

        if with_procs {
            let mut cur = HashMap::new();
            let mut apps: HashMap<PathBuf, (f32, u64)> = HashMap::new();
            for p in sys::processes().unwrap_or_default() {
                let mut i: libc::proc_taskinfo = unsafe { zeroed() };
                let size = size_of::<libc::proc_taskinfo>() as c_int;
                // macOS only answers for your own programs
                if unsafe { libc::proc_pidinfo(p.pid, libc::PROC_PIDTASKINFO, 0, &mut i as *mut _ as *mut c_void, size) } != size { continue; }
                let pid = p.pid as u32;
                let t = i.pti_total_user + i.pti_total_system;
                let cpu = match self.prev_proc.get(&pid) { Some(&b) if self.init && t >= b => ((t - b) as f64 * self.tick / 1e9 / dt * 100.0) as f32, _ => 0.0 };
                cur.insert(pid, t);
                if let Some(a) = p.exe.ancestors().filter(|a| a.extension().is_some_and(|e| e == "app")).last() { let e = apps.entry(a.into()).or_default(); e.0 += cpu; e.1 += i.pti_resident_size; }
                s.procs.push(Proc { pid, name: name(&p.exe), cpu, rss: i.pti_resident_size });
            }
            self.prev_proc = cur;
            let mt = s.mem_total.max(1) as f32;
            let weight = |p: &Proc| p.cpu + p.rss as f32 / mt * 50.0;
            s.procs.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
            s.procs.truncate(6);
            s.apps = apps.into_iter().map(|(path, (cpu, rss))| AppUse { path, cpu, rss }).collect();
            let weight = |p: &AppUse| p.cpu + p.rss as f32 / mt * 50.0;
            s.apps.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
        }
        self.prev_t = now; self.init = true;
        s
    }
}

fn name(exe: &Path) -> String { exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }

/// Ask a program to quit. The parts of macOS that keep you logged in are left alone.
pub fn terminate(pid: u32) -> bool {
    let Some(p) = sys::processes().unwrap_or_default().into_iter().find(|p| p.pid as u32 == pid) else { return false };
    if ["/System/Library", "/usr/libexec", "/usr/sbin", "/sbin"].iter().any(|d| p.exe.starts_with(d)) { return false; }
    unsafe { libc::kill(p.pid, libc::SIGTERM) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_text() {
        assert_eq!(parse_battery("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=22413411)\t85%; discharging; 4:12 remaining present: true\n"), Some((85, false)));
        assert_eq!(parse_battery("Now drawing from 'AC Power'\n -InternalBattery-0 (id=22413411)\t100%; charged; 0:00 remaining present: true\n"), Some((100, true)));
        assert_eq!(parse_battery("Now drawing from 'AC Power'\n"), None);
    }
    #[test]
    fn alarms_go_off_once() {
        let mut a = Alarm::default();
        assert_eq!([(true, false), (false, false), (true, false), (true, false), (true, false), (false, false), (true, false), (true, false)].map(|(b, g)| a.rise(b, g)), [false, false, false, true, false, false, false, false]);
        assert_eq!([(false, true), (true, false), (true, false)].map(|(b, g)| a.rise(b, g)), [false, false, true]);
        assert_eq!([128u64, 256, 1000].map(|g| nearly_full_below(g << 30) >> 30), [6, 12, 20]);
    }
    #[test]
    fn real_figures() {
        let mut m = Sampler::new();
        m.sample(true);
        std::thread::sleep(Duration::from_millis(300));
        let s = m.sample(true);
        assert!(s.mem_total > 1 << 30 && s.mem_used > 1 << 28 && s.mem_used <= s.mem_total, "{} of {}", s.mem_used, s.mem_total);
        assert!(s.uptime > 0 && s.cores > 0 && (0.0..=100.0).contains(&s.cpu));
        assert!([1, 2, 4].contains(&s.pressure));
        assert!(s.procs.iter().any(|p| p.rss > 0), "no processes");
    }
}
