use crate::paths;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub dark: bool,
    /// Index into the accent list in ui/theme.slint
    pub accent: u8,
    /// Order of the accent list this file was written for. Files from before 1.1 have none.
    #[serde(default)]
    pub look: u32,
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
    /// DocMac: what stands next to the icon in the menu bar. 0 nothing, 1 CPU, 2 memory, 3 free space
    pub bar_title: u8,
    /// DocMac: say so when the disk is nearly full or memory is very short.
    pub warn: bool,
    /// DocMac: ask the makers of apps for new versions, over the internet.
    pub ask_makers: bool,
    /// DocMac: the parts of Smart Care that take part, and those with a tick: cleanup, protection, performance, apps, files.
    pub smart_show: [bool; 5],
    pub smart_tick: [bool; 5],
    pub total_freed: u64,
    pub cleans: u32,
}

const LOOK: u32 = 2;
/// DocMac always keeps what it removes for a while: there is no "off".
pub const KEEP_DAYS: std::ops::RangeInclusive<u32> = if cfg!(target_os = "macos") { 1..=90 } else { 0..=90 };

impl Default for Config {
    fn default() -> Self {
        Config { dark: true, accent: 0, look: LOOK, reduce_motion: false, sound: true, schedule: 0, auto_clean: false, notify_gb: 2, dry_run: false, quarantine_days: if cfg!(target_os = "macos") { 30 } else { 7 }, risk_auto: 0.25, dup_min_kb: 256,
                 artifact_days: 45, large_min_mb: 100, bar_title: 0, warn: true, ask_makers: true, smart_show: [true; 5], smart_tick: [true, false, false, false, false], total_freed: 0, cleans: 0 }
    }
}

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(paths::app_config().join("config.json")).ok().and_then(|s| Config::parse(&s)).unwrap_or_default()
    }
    fn parse(s: &str) -> Option<Config> {
        let mut c: Config = serde_json::from_str(s).ok()?;
        // 1.1 made orange the default and moved it to the front of the list, so a picked orange follows it
        if c.look < LOOK { if c.accent == 4 { c.accent = 0; } c.look = LOOK; }
        c.quarantine_days = c.quarantine_days.max(*KEEP_DAYS.start());
        Some(c)
    }
    pub fn save(&self) {
        let dir = paths::app_config();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(s) = serde_json::to_string_pretty(self) { let _ = paths::write_atomic(&dir.join("config.json"), s.as_bytes()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_survives_the_new_order() {
        let accent = |s: &str| Config::parse(s).unwrap().accent;
        assert_eq!(accent(r#"{"accent":4}"#), 0);            // orange, before 1.1
        assert_eq!(accent(r#"{"accent":2}"#), 2);            // violet kept its place
        assert_eq!(accent(r#"{"accent":4,"look":2}"#), 4);   // mint, picked in 1.1
        assert_eq!(Config::parse("{}").unwrap().look, LOOK);
    }
}
