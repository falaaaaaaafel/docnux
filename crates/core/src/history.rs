//! Disk usage history, cleaning events, and a least-squares growth forecast.
use crate::{fmt, paths};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Event { pub t: i64, pub freed: u64, pub label: String }

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Hist {
    /// (unix time, used bytes, total bytes)
    pub disk: Vec<(i64, u64, u64)>,
    pub events: Vec<Event>,
}

fn file() -> std::path::PathBuf { paths::app_data().join("history.json") }

impl Hist {
    pub fn load() -> Hist { std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default() }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(paths::app_data());
        if let Ok(s) = serde_json::to_string(self) { let _ = paths::write_atomic(&file(), s.as_bytes()); }
    }
    /// Record at most one sample per 30 minutes (unless usage moved >0.5%).
    pub fn record_disk(&mut self, used: u64, total: u64) {
        let now = fmt::now();
        if let Some(&(t, u, _)) = self.disk.last() {
            let moved = (u as f64 - used as f64).abs() / total.max(1) as f64;
            if now - t < 1800 && moved < 0.005 { return; }
        }
        self.disk.push((now, used, total));
        if self.disk.len() > 3000 { let n = self.disk.len() - 3000; self.disk.drain(..n); }
    }
    pub fn record_event(&mut self, freed: u64, label: &str) {
        self.events.push(Event { t: fmt::now(), freed, label: label.into() });
        if self.events.len() > 500 { let n = self.events.len() - 500; self.events.drain(..n); }
    }
    pub fn window(&self, days: i64) -> Vec<(i64, u64, u64)> {
        let cut = fmt::now() - days * 86400;
        self.disk.iter().filter(|p| p.0 >= cut).cloned().collect()
    }
}

/// Least-squares slope in bytes/day over the points; None if fewer than 2 points or < 6h span.
pub fn growth_per_day(pts: &[(i64, u64, u64)]) -> Option<f64> {
    if pts.len() < 2 || pts.last()?.0 - pts[0].0 < 6 * 3600 { return None; }
    let n = pts.len() as f64;
    let t0 = pts[0].0;
    let xs: Vec<f64> = pts.iter().map(|p| (p.0 - t0) as f64 / 86400.0).collect();
    let ys: Vec<f64> = pts.iter().map(|p| p.1 as f64).collect();
    let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    if sxx < 1e-9 { return None; }
    Some(xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum::<f64>() / sxx)
}

/// Days until the disk is full at the current linear trend (None when flat or shrinking).
pub fn days_until_full(slope: f64, used: u64, total: u64) -> Option<f64> {
    if slope <= 1.0e6 { return None; }
    Some(total.saturating_sub(used) as f64 / slope)
}

/// Normalised polyline (viewbox 100x30) for the used-bytes series; also returns (min, max) bytes.
pub fn chart(pts: &[(i64, u64, u64)]) -> (String, String, u64, u64) {
    if pts.len() < 2 { return ("M0 15 L100 15".into(), "M0 0".into(), pts.first().map_or(0, |p| p.1), pts.first().map_or(0, |p| p.1)); }
    let (mn, mx) = (pts.iter().map(|p| p.1).min().unwrap(), pts.iter().map(|p| p.1).max().unwrap());
    let span = (mx - mn).max(mx / 200).max(1) as f32;
    let (t0, t1) = (pts[0].0, pts.last().unwrap().0);
    let dt = (t1 - t0).max(1) as f32;
    let mut line = String::new();
    for (i, p) in pts.iter().enumerate() {
        let x = (p.0 - t0) as f32 / dt * 100.0;
        let y = 27.0 - (p.1.saturating_sub(mn)) as f32 / span * 24.0;
        line.push_str(&format!("{}{:.2} {:.2} ", if i == 0 { "M" } else { "L" }, x, y));
    }
    let area = format!("{}L100 30 L0 30 Z", line);
    (line, area, mn, mx)
}
