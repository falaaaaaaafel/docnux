//! Live system monitor from /proc and /sys (no dependencies).
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct Proc { pub pid: u32, pub name: String, pub cpu: f32, pub rss: u64 }

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub cpu: f32, pub mem_used: u64, pub mem_total: u64, pub swap_used: u64, pub swap_total: u64,
    pub load: f32, pub uptime: u64, pub rx: f64, pub tx: f64, pub temp: Option<f32>, pub battery: Option<(u8, bool)>,
    pub procs: Vec<Proc>, pub cores: usize,
}

pub struct Sampler {
    prev_cpu: (u64, u64), prev_net: (u64, u64), prev_proc: HashMap<u32, u64>, prev_t: Instant, ema: f32, init: bool,
    clk: f64, page: u64,
}

impl Sampler {
    pub fn new() -> Self {
        let clk = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
        Sampler { prev_cpu: (0, 0), prev_net: (0, 0), prev_proc: HashMap::new(), prev_t: Instant::now(), ema: 0.0, init: false, clk: if clk > 0.0 { clk } else { 100.0 }, page: if page > 0 { page } else { 4096 } }
    }

    pub fn sample(&mut self, with_procs: bool) -> Snapshot {
        let now = Instant::now();
        let dt = now.duration_since(self.prev_t).as_secs_f64().max(0.05);
        let mut s = Snapshot::default();
        s.cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);

        if let Ok(t) = std::fs::read_to_string("/proc/stat") {
            if let Some(l) = t.lines().next() {
                let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
                if v.len() >= 5 {
                    let total: u64 = v.iter().take(8).sum();
                    let idle = v[3] + v[4];
                    let (pt, pi) = self.prev_cpu;
                    if self.init && total > pt {
                        let raw = 100.0 * (1.0 - (idle - pi) as f32 / (total - pt) as f32);
                        self.ema = 0.4 * raw.clamp(0.0, 100.0) + 0.6 * self.ema; // EWMA smoothing
                    }
                    self.prev_cpu = (total, idle);
                }
            }
        }
        s.cpu = self.ema;

        if let Ok(t) = std::fs::read_to_string("/proc/meminfo") {
            let get = |k: &str| t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0) * 1024;
            s.mem_total = get("MemTotal:"); s.mem_used = s.mem_total.saturating_sub(get("MemAvailable:"));
            s.swap_total = get("SwapTotal:"); s.swap_used = s.swap_total.saturating_sub(get("SwapFree:"));
        }
        if let Ok(t) = std::fs::read_to_string("/proc/loadavg") { s.load = t.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0.0); }
        if let Ok(t) = std::fs::read_to_string("/proc/uptime") { s.uptime = t.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) as u64; }

        if let Ok(t) = std::fs::read_to_string("/proc/net/dev") {
            let (mut rx, mut tx) = (0u64, 0u64);
            for l in t.lines().skip(2) {
                if let Some((n, rest)) = l.split_once(':') {
                    if n.trim() == "lo" { continue; }
                    let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                    if f.len() >= 9 { rx += f[0]; tx += f[8]; }
                }
            }
            if self.init { s.rx = rx.saturating_sub(self.prev_net.0) as f64 / dt; s.tx = tx.saturating_sub(self.prev_net.1) as f64 / dt; }
            self.prev_net = (rx, tx);
        }

        let mut best: Option<f32> = None;
        if let Ok(rd) = std::fs::read_dir("/sys/class/thermal") {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with("thermal_zone") {
                    if let Some(v) = std::fs::read_to_string(e.path().join("temp")).ok().and_then(|x| x.trim().parse::<f32>().ok()) {
                        let c = v / 1000.0; if c > 0.0 && c < 130.0 { best = Some(best.map_or(c, |b: f32| b.max(c))); }
                    }
                }
            }
        }
        s.temp = best;
        if let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with("BAT") {
                    let cap = std::fs::read_to_string(e.path().join("capacity")).ok().and_then(|x| x.trim().parse::<u8>().ok());
                    let st = std::fs::read_to_string(e.path().join("status")).unwrap_or_default();
                    if let Some(c) = cap { s.battery = Some((c, st.trim() == "Charging")); break; }
                }
            }
        }

        if with_procs {
            let mut procs = vec![];
            let mut cur = HashMap::new();
            if let Ok(rd) = std::fs::read_dir("/proc") {
                for e in rd.flatten() {
                    let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
                    let Ok(st) = std::fs::read_to_string(e.path().join("stat")) else { continue };
                    let Some(rp) = st.rfind(')') else { continue };
                    let name = st[st.find('(').map_or(0, |i| i + 1)..rp].to_string();
                    let f: Vec<&str> = st[rp + 1..].split_whitespace().collect();
                    if f.len() < 13 { continue; }
                    let ticks: u64 = f[11].parse::<u64>().unwrap_or(0) + f[12].parse::<u64>().unwrap_or(0);
                    cur.insert(pid, ticks);
                    let cpu = if self.init { self.prev_proc.get(&pid).map_or(0.0, |p| (ticks.saturating_sub(*p) as f64 / self.clk / dt * 100.0) as f32) } else { 0.0 };
                    let rss = std::fs::read_to_string(e.path().join("statm")).ok().and_then(|x| x.split_whitespace().nth(1).and_then(|y| y.parse::<u64>().ok())).unwrap_or(0) * self.page;
                    if rss > 0 { procs.push(Proc { pid, name, cpu, rss }); }
                }
            }
            self.prev_proc = cur;
            let mt = s.mem_total.max(1) as f32;
            procs.sort_by(|a, b| {
                let sa = a.cpu + a.rss as f32 / mt * 50.0; let sb = b.cpu + b.rss as f32 / mt * 50.0;
                sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
            });
            procs.truncate(6);
            s.procs = procs;
        }
        self.prev_t = now; self.init = true;
        s
    }
}

pub fn terminate(pid: u32) -> bool { unsafe { libc::kill(pid as i32, libc::SIGTERM) == 0 } }
