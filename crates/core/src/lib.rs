//! The core of Docnux and DocMac: scanning, risk model, safe deletion, analysis.
//!
//! Docnux is the app for Linux and DocMac the one for macOS. They share this crate; what differs is behind
//! `target_os`, in `mac/` and in the modules below that have a file for each system.

/// The app this is built for.
pub const NAME: &str = if cfg!(target_os = "macos") { "DocMac" } else { "Docnux" };
/// The command.
pub const BIN: &str = if cfg!(target_os = "macos") { "docmac" } else { "docnux" };
pub const BUNDLE_ID: &str = "io.github.falaaaaaaafel.DocMac";

#[cfg(target_os = "macos")]
pub mod mac;

#[cfg_attr(target_os = "macos", path = "mac/apps.rs")]
pub mod apps;
pub mod catalog;
pub mod clean;
pub mod config;
pub mod distro;
#[cfg_attr(target_os = "macos", path = "mac/doctor.rs")]
pub mod doctor;
pub mod history;
pub mod dupes;
#[cfg(any(target_os = "macos", test))]
mod feeds;
pub mod fmt;
pub mod guard;
pub mod ignore;
pub mod lens;
pub mod malware;
pub mod media;
#[cfg_attr(target_os = "macos", path = "mac/monitor.rs")]
pub mod monitor;
pub mod paths;
pub mod proto;
pub mod quarantine;
pub mod risk;
pub mod scan;
#[cfg(any(target_os = "macos", test))]
pub mod similar;
#[cfg_attr(target_os = "macos", path = "mac/schedule.rs")]
pub mod schedule;
#[cfg_attr(target_os = "macos", path = "mac/startup.rs")]
pub mod startup;
pub mod sqlite;
pub mod uninstall;
pub mod updates;
pub mod walk;
