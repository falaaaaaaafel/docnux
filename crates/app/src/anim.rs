//! Critically-damped springs for fluid number / ring motion. The ticker only runs while something moves,
//! so an idle app costs ~0% CPU.
#[derive(Clone, Copy, Default)]
pub struct Sp { pub x: f32, pub v: f32, pub t: f32 }

impl Sp {
    pub fn step(&mut self, dt: f32) {
        // semi-implicit Euler with sub-steps keeps it stable at low frame rates
        let n = ((dt / 0.008).ceil() as i32).max(1);
        let h = dt / n as f32;
        for _ in 0..n { cleanmylinux_core::risk::spring(&mut self.x, &mut self.v, self.t, h); }
    }
    pub fn settled(&self) -> bool { (self.x - self.t).abs() < 0.0005 * self.t.abs().max(1.0) && self.v.abs() < 0.001 * self.t.abs().max(1.0) }
    pub fn snap(&mut self) { self.x = self.t; self.v = 0.0; }
}

pub fn arc(f: f32) -> String {
    let f = f.clamp(0.0, 1.0);
    if f < 0.004 { return "M0 0".into(); }
    let a = f.min(0.9999) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    format!("M50 6 A44 44 0 {} 1 {:.2} {:.2}", (f > 0.5) as u8, 50.0 + 44.0 * a.cos(), 50.0 + 44.0 * a.sin())
}

pub fn spark(vals: &std::collections::VecDeque<f32>) -> (String, String) {
    if vals.len() < 2 { return ("M0 30".into(), "M0 30".into()); }
    let n = vals.len();
    let mut line = String::new();
    for (i, v) in vals.iter().enumerate() {
        let x = i as f32 * 100.0 / (n - 1) as f32;
        let y = 28.0 - v.clamp(0.0, 1.0) * 26.0;
        line.push_str(&format!("{}{:.1} {:.1} ", if i == 0 { "M" } else { "L" }, x, y));
    }
    let area = format!("{}L100 30 L0 30 Z", line);
    (line, area)
}

/// Donut segment between fractions f0..f1 (radius 42 in a 100x100 viewbox), with a small visual gap.
pub fn arc_seg(f0: f32, f1: f32) -> String {
    if f1 - f0 > 0.995 { return "M50 8 A42 42 0 1 1 49.99 8".into(); }
    let gap = 0.006;
    let (a, b) = (f0 + gap, (f1 - gap).max(f0 + gap + 0.002));
    let pt = |f: f32| { let t = f * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2; (50.0 + 42.0 * t.cos(), 50.0 + 42.0 * t.sin()) };
    let (x0, y0) = pt(a); let (x1, y1) = pt(b);
    format!("M{:.2} {:.2} A42 42 0 {} 1 {:.2} {:.2}", x0, y0, (b - a > 0.5) as u8, x1, y1)
}
