//! The risk model. Every deletable item gets a probability-like score in (0,1)
//! from a logistic regression with hand-tuned weights (priors, no training data).
//!
//!   z = b + w_r·(1-regen) + w_s·sensitivity + w_u·in_use + w_f·e^(-age/τ) + w_b·ln(1+MB)/ln(1+10240)
//!   risk = σ(z)
//!
//! Interpretation: how likely the user is to regret removing the item.

pub const TAU_DAYS: f32 = 14.0;

pub fn sigmoid(x: f32) -> f32 { 1.0 / (1.0 + (-x).exp()) }

#[derive(Clone, Copy, Debug)]
pub struct Features { pub regen: f32, pub sens: f32, pub in_use: bool, pub age_days: f32, pub bytes: u64 }

pub fn risk(f: &Features) -> f32 {
    let fresh = (-f.age_days.max(0.0) / TAU_DAYS).exp();
    let mb = f.bytes as f32 / 1_048_576.0;
    let big = ((1.0 + mb).ln() / (1.0 + 10240.0f32).ln()).min(1.0);
    let z = -3.2 + 3.4 * (1.0 - f.regen) + 2.6 * f.sens + 3.0 * (f.in_use as u8 as f32) + 1.4 * fresh + 0.5 * big;
    sigmoid(z)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier { Safe = 0, Review = 1, Risky = 2 }

pub fn tier(r: f32) -> Tier {
    if r < 0.25 { Tier::Safe } else if r < 0.60 { Tier::Review } else { Tier::Risky }
}

/// System health 0..100.
/// score = 100 · e^(-9·w) · (1 - 0.35·σ(14·(p-0.85)))
/// w = safely reclaimable fraction of the disk, p = disk fullness.
pub fn health(safe_bytes: u64, total: u64, used: u64) -> u32 {
    if total == 0 { return 100; }
    let w = safe_bytes as f32 / total as f32;
    let p = used as f32 / total as f32;
    let s = 100.0 * (-9.0 * w).exp() * (1.0 - 0.35 * sigmoid(14.0 * (p - 0.85)));
    s.round().clamp(0.0, 100.0) as u32
}

/// Greedy fractional-knapsack style plan: pick candidates by bytes/(risk+ε) until `target`
/// is met, then prune redundant picks (least efficient first). cands = (index, bytes, risk).
pub fn plan_target(cands: &[(usize, u64, f32)], target: u64, max_risk: f32) -> Vec<usize> {
    let mut v: Vec<_> = cands.iter().filter(|c| c.2 <= max_risk && c.1 > 0).cloned().collect();
    v.sort_by(|a, b| {
        let ea = a.1 as f64 / (a.2 as f64 + 0.05);
        let eb = b.1 as f64 / (b.2 as f64 + 0.05);
        eb.partial_cmp(&ea).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut sum = 0u64;
    let mut pick = Vec::new();
    for c in &v { if sum >= target { break; } sum += c.1; pick.push(*c); }
    // prune from the least efficient end while the target still holds
    let mut i = pick.len();
    while i > 0 {
        i -= 1;
        if sum - pick[i].1 >= target { sum -= pick[i].1; pick.remove(i); }
    }
    pick.into_iter().map(|c| c.0).collect()
}

/// Critically-damped spring step used for UI number/ring animation.
pub fn spring(x: &mut f32, v: &mut f32, target: f32, dt: f32) {
    let k = 120.0f32; let c = 2.0 * k.sqrt();
    let a = k * (target - *x) - c * *v;
    *v += a * dt; *x += *v * dt;
}
