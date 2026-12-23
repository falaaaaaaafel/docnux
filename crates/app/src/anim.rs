//! Critically-damped springs for fluid numbers and meters. The ticker only runs while something moves,
//! so an idle app costs ~0% CPU.
#[derive(Clone, Copy, Default)]
pub struct Sp { pub x: f32, pub v: f32, pub t: f32 }

impl Sp {
    pub fn step(&mut self, dt: f32) {
        // semi-implicit Euler with sub-steps keeps it stable at low frame rates
        let n = ((dt / 0.008).ceil() as i32).max(1);
        let h = dt / n as f32;
        for _ in 0..n { docnux_core::risk::spring(&mut self.x, &mut self.v, self.t, h); }
    }
    pub fn settled(&self) -> bool { (self.x - self.t).abs() < 0.0005 * self.t.abs().max(1.0) && self.v.abs() < 0.001 * self.t.abs().max(1.0) }
    pub fn snap(&mut self) { self.x = self.t; self.v = 0.0; }
}

/// A one-shot timeline, 0..1 over a fixed time. Easing is applied where it is drawn.
#[derive(Clone, Copy, Default)]
pub struct Tween { pub p: f32, rate: f32 }

impl Tween {
    pub fn start(&mut self, seconds: f32) { self.p = 0.0; self.rate = 1.0 / seconds; }
    pub fn running(&self) -> bool { self.rate > 0.0 }
    /// Returns true in the step that reaches the end.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.running() { return false; }
        self.p = (self.p + dt * self.rate).min(1.0);
        if self.p >= 1.0 { self.rate = 0.0; }
        !self.running()
    }
}

/// Height of the last point of a chart line, in viewbox units from the top.
pub fn end_y(line: &str) -> f32 { line.split_whitespace().last().and_then(|v| v.parse().ok()).unwrap_or(30.0) }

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
