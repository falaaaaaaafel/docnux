//! Soft synthesized UI sounds. No audio assets and no audio crate: tones are generated as tiny WAV
//! files in the cache dir once, then played through whatever system player exists (pw-play, paplay, aplay, play, or afplay on macOS).
use docnux_core::{distro::which, paths};
use std::f32::consts::TAU;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub enum Sfx { Nav, Tap, ScanStart, ScanDone, Success, Warn, Error }

/// One synthesized voice. Everything is generated in code; no audio assets are shipped.
#[derive(Clone, Copy)]
enum V {
    /// glide sine (bubble / sweep): start, f0 -> f1 Hz over dur, amplitude, decay speed
    Tone { t: f32, f0: f32, f1: f32, dur: f32, amp: f32, k: f32 },
    /// bell: fundamental plus inharmonic partials with a long decay
    Bell { t: f32, f: f32, dur: f32, amp: f32 },
    /// whoosh: low-passed noise whose cutoff sweeps c0 -> c1
    Whoosh { t: f32, dur: f32, amp: f32, c0: f32, c1: f32 },
}

impl Sfx {
    fn name(self) -> &'static str {
        match self { Sfx::Nav => "nav", Sfx::Tap => "tap", Sfx::ScanStart => "scan-start", Sfx::ScanDone => "scan-done", Sfx::Success => "success", Sfx::Warn => "warn", Sfx::Error => "error" }
    }
    fn voices(self) -> Vec<V> {
        use V::*;
        match self {
            Sfx::Nav => vec![Tone { t: 0.0, f0: 480.0, f1: 700.0, dur: 0.05, amp: 0.14, k: 50.0 }],
            Sfx::Tap => vec![Tone { t: 0.0, f0: 620.0, f1: 1180.0, dur: 0.075, amp: 0.30, k: 38.0 }],
            Sfx::ScanStart => vec![Whoosh { t: 0.0, dur: 0.5, amp: 0.10, c0: 300.0, c1: 2600.0 }, Tone { t: 0.0, f0: 330.0, f1: 990.0, dur: 0.45, amp: 0.16, k: 4.0 }, Tone { t: 0.38, f0: 700.0, f1: 1300.0, dur: 0.09, amp: 0.26, k: 34.0 }],
            Sfx::ScanDone => vec![Bell { t: 0.0, f: 783.99, dur: 0.9, amp: 0.26 }, Bell { t: 0.13, f: 1174.66, dur: 1.1, amp: 0.26 }],
            Sfx::Success => vec![Whoosh { t: 0.0, dur: 0.6, amp: 0.30, c0: 350.0, c1: 5200.0 }, Bell { t: 0.34, f: 1046.5, dur: 1.2, amp: 0.26 }, Bell { t: 0.42, f: 1318.5, dur: 1.2, amp: 0.22 }, Bell { t: 0.50, f: 1568.0, dur: 1.4, amp: 0.20 }],
            Sfx::Warn => vec![Tone { t: 0.0, f0: 520.0, f1: 380.0, dur: 0.16, amp: 0.30, k: 14.0 }, Tone { t: 0.18, f0: 520.0, f1: 380.0, dur: 0.2, amp: 0.30, k: 12.0 }],
            Sfx::Error => vec![Bell { t: 0.0, f: 233.08, dur: 0.7, amp: 0.30 }, Bell { t: 0.16, f: 174.61, dur: 0.9, amp: 0.30 }],
        }
    }
}

fn synth(voices: &[V]) -> Vec<i16> {
    const SR: f32 = 44100.0;
    let end = voices.iter().map(|v| match *v { V::Tone { t, dur, .. } | V::Bell { t, dur, .. } | V::Whoosh { t, dur, .. } => t + dur }).fold(0.0, f32::max) + 0.15;
    let mut buf = vec![0f32; (end * SR) as usize];
    let mut rng: u32 = 0x1234_5678;
    for v in voices {
        match *v {
            V::Tone { t, f0, f1, dur, amp, k } => {
                let (start, n) = ((t * SR) as usize, (dur * SR) as usize);
                let mut ph = 0f32;
                for i in 0..n {
                    let x = i as f32 / SR;
                    let u = i as f32 / n as f32;
                    ph += TAU * (f0 + (f1 - f0) * u) / SR;
                    let env = (x / 0.003).min(1.0) * (-x * k).exp() * (1.0 - u).powf(0.3);
                    if let Some(o) = buf.get_mut(start + i) { *o += (ph.sin() + 0.15 * (2.0 * ph).sin()) * env * amp; }
                }
            }
            V::Bell { t, f, dur, amp } => {
                let (start, n) = ((t * SR) as usize, ((dur + 0.1) * SR) as usize);
                for i in 0..n {
                    let x = i as f32 / SR;
                    let env = (x / 0.002).min(1.0);
                    let s = (TAU * f * x).sin() * (-x * 3.2).exp() + 0.35 * (TAU * f * 2.76 * x).sin() * (-x * 6.5).exp() + 0.14 * (TAU * f * 5.4 * x).sin() * (-x * 11.0).exp();
                    if let Some(o) = buf.get_mut(start + i) { *o += s * env * amp; }
                }
            }
            V::Whoosh { t, dur, amp, c0, c1 } => {
                let (start, n) = ((t * SR) as usize, (dur * SR) as usize);
                let mut y = 0f32;
                for i in 0..n {
                    let u = i as f32 / n as f32;
                    rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5;
                    let x = (rng as f32 / u32::MAX as f32) * 2.0 - 1.0;
                    let fc = c0 * (c1 / c0).powf(u);
                    let a = 1.0 - (-TAU * fc / SR).exp();
                    y += a * (x - y);
                    let env = (std::f32::consts::PI * u).sin().powi(2);
                    if let Some(o) = buf.get_mut(start + i) { *o += y * env * amp * 2.4; }
                }
            }
        }
    }
    buf.iter().map(|v| (v.tanh() * 0.8 * 32767.0) as i16).collect()
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let mut v = Vec::with_capacity(44 + samples.len() * 2);
    let data = (samples.len() * 2) as u32;
    v.extend_from_slice(b"RIFF"); v.extend_from_slice(&(36 + data).to_le_bytes()); v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes()); v.extend_from_slice(&1u16.to_le_bytes()); v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&44100u32.to_le_bytes()); v.extend_from_slice(&88200u32.to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes()); v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data"); v.extend_from_slice(&data.to_le_bytes());
    for s in samples { v.extend_from_slice(&s.to_le_bytes()); }
    v
}

pub struct Sound { player: Option<(PathBuf, Vec<&'static str>)>, dir: PathBuf, pub on: bool, last_tap: Instant }

impl Sound {
    pub fn new(on: bool) -> Sound {
        let player = [("pw-play", vec![]), ("paplay", vec![]), ("aplay", vec!["-q"]), ("play", vec!["-q"]), ("afplay", vec![])]
            .into_iter().find_map(|(b, a)| which(b).map(|p| (p, a)));
        Sound { player, dir: paths::app_cache().join("sfx2"), on, last_tap: Instant::now() - Duration::from_secs(1) }
    }

    pub fn play(&mut self, s: Sfx) {
        if !self.on { return; }
        let Some((bin, args)) = self.player.clone() else { return };
        if matches!(s, Sfx::Tap) {
            if self.last_tap.elapsed() < Duration::from_millis(70) { return; }
            self.last_tap = Instant::now();
        }
        let file = self.dir.join(format!("{}.wav", s.name()));
        if !file.exists() {
            let _ = std::fs::create_dir_all(&self.dir);
            let _ = std::fs::write(&file, wav(&synth(&s.voices())));
        }
        if let Ok(mut c) = Command::new(bin).args(args).arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            std::thread::spawn(move || { let _ = c.wait(); });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_effect_is_audible_and_never_clips() {
        for s in [Sfx::Tap, Sfx::ScanStart, Sfx::ScanDone, Sfx::Success, Sfx::Warn, Sfx::Error] {
            let pcm = synth(&s.voices());
            let peak = pcm.iter().map(|v| (*v as i32).abs()).max().unwrap() as f32 / 32767.0;
            assert!(peak > 0.10 && peak < 0.81, "{} peak {peak}", s.name());
            assert!(pcm.len() < 44100 * 3);
            assert!((pcm[pcm.len() - 1] as i32).abs() < 200, "{} should end silent", s.name());
        }
    }
}
