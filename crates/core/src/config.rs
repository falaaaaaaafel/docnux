use crate::paths;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub dark: bool,
    /// Index into the accent list in ui/theme.slint
    pub accent: u8,
    pub reduce_motion: bool,
    pub sound: bool,
    /// 0 off, 1 daily, 2 weekly (systemd user timer)
    pub schedule: u8,
    pub auto_clean: bool,
    pub notify_gb: u32,
    pub dry_run: bool,
    pub quarantine_days: u32,
    /// Items with risk <= this are auto-selected (0..1).
    pub risk_auto: f32,
    pub dup_min_kb: u64,
    pub artifact_days: u32,
    pub large_min_mb: u64,
    pub total_freed: u64,
    pub cleans: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config { dark: true, accent: 0, reduce_motion: false, sound: true, schedule: 0, auto_clean: false, notify_gb: 2, dry_run: false, quarantine_days: 7, risk_auto: 0.25, dup_min_kb: 256,
                 artifact_days: 45, large_min_mb: 100, total_freed: 0, cleans: 0 }
    }
}

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(paths::app_config().join("config.json"))
            .ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let dir = paths::app_config();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(s) = serde_json::to_string_pretty(self) { let _ = paths::write_atomic(&dir.join("config.json"), s.as_bytes()); }
    }
}
