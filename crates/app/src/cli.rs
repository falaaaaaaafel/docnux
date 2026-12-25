use docnux_core::{catalog, clean, config::Config, distro, fmt, risk, scan};
use std::sync::Arc;

#[cfg(target_os = "macos")]
pub const HELP: &str = "DocMac, a careful cleaner for macOS

Usage:
  docmac                 open the app
  docmac --scan          scan and show results (deletes nothing)
  docmac --clean         clean SAFE items (risk <= threshold); add --dry-run to simulate, --only id1,id2 to limit, --risk 0.5 for the risk threshold
  docmac --scheduled     silent scan for the schedule (notifies when safe junk exceeds the threshold, deletes nothing)
  docmac --version

In a terminal, Full Disk Access is that of the terminal app, not that of DocMac.
";
#[cfg(not(target_os = "macos"))]
pub const HELP: &str = "Docnux, a smart Linux cleaner

Usage:
  docnux                 open the graphical app
  docnux --scan          scan and show results (deletes nothing)
  docnux --clean         clean SAFE items (risk <= threshold); add --dry-run to simulate, --user-only to skip system areas, --only id1,id2 to limit, --risk 0.5 for the risk threshold
  docnux --scheduled     silent scan for the timer (notifies when safe junk exceeds the threshold)
  docnux --version
";

pub fn run(args: &[String], version: &str) -> bool {
    if args.iter().any(|a| a == "--help" || a == "-h") { print!("{HELP}"); return true; }
    if args.iter().any(|a| a == "--version") { println!("{} {version}", docnux_core::BIN); return true; }
    #[cfg(target_os = "macos")]
    if let [what, json] = args {
        use docnux_core::mac::admin;
        // started by `admin::call`, after macOS asked for the password
        if what == "--admin" { println!("{}", admin::serve(json)); return true; }
        // what would be started, for a test on a Mac without anyone to type the password
        if what == "--admin-command" { match admin::script_for(json) { Ok(s) => print!("{s}"), Err(e) => { eprintln!("{e}"); std::process::exit(1) } } return true; }
    }
    docnux_core::paths::migrate_legacy();
    if args.iter().any(|a| a == "--scheduled") { scheduled(); return true; }
    let scan_only = args.iter().any(|a| a == "--scan");
    let user_only = args.iter().any(|a| a == "--user-only");
    let only: Option<Vec<String>> = args.iter().position(|a| a == "--only").and_then(|i| args.get(i + 1)).map(|v| v.split(',').map(String::from).collect());
    let do_clean = args.iter().any(|a| a == "--clean");
    if !scan_only && !do_clean { return false; }
    let mut cfg = Config::load();
    if args.iter().any(|a| a == "--dry-run") { cfg.dry_run = true; }
    if let Some(r) = args.iter().position(|a| a == "--risk").and_then(|i| args.get(i + 1)).and_then(|v| v.parse::<f32>().ok()) { cfg.risk_auto = r.clamp(0.0, 1.0); }
    let d = distro::detect();
    if cfg!(target_os = "macos") { eprintln!("System: {}", d.name); } else { eprintln!("Distro: {} (packages: {})", d.name, d.pkg.label()); }
    let rules = catalog::build(&d);
    let pr = Arc::new(scan::Progress::default());
    let f = scan::scan(&rules, &d, &scan::ScanOpts { artifact_days: cfg.artifact_days as f32 }, &pr);
    let mut total = 0u64;
    println!("{:<34} {:>10}  {:>6}  {}", "CATEGORY", "SIZE", "RISK", "TIER");
    for x in &f {
        match x.hold {
            scan::Hold::Locked => { println!("{:<34} {:>10}  needs Full Disk Access", x.name, "-"); continue; }
            scan::Hold::ViewOnly => { println!("{:<34} {:>10}  only shown, never removed", x.name, fmt::bytes(x.bytes)); continue; }
            scan::Hold::None => {}
        }
        total += x.bytes;
        let t = risk::tier(x.risk);
        println!("{:<34} {:>10}  {:>5.0}%  {}{}", x.name, fmt::bytes(x.bytes), x.risk * 100.0,
            match t { risk::Tier::Safe => "safe", risk::Tier::Review => "review", risk::Tier::Risky => "risky" },
            if x.in_use { " (in use)" } else { "" });
    }
    println!("{:-<60}\nTotal found: {}", "", fmt::bytes(total));
    if do_clean {
        // what cannot wait in Quarantine needs a yes each time, and only the app can ask for one
        for x in f.iter().filter(|x| x.elsewhere() && only.as_ref().is_some_and(|o| o.contains(&x.id))) { eprintln!("{}: skipped, because it would be deleted for good. Do that in the app.", x.name); }
        let sel: Vec<&scan::Finding> = f.iter().filter(|x| only.as_ref().map_or(true, |o| o.contains(&x.id))).filter(|x| x.hold == scan::Hold::None && !x.elsewhere() && (!x.manual || only.is_some()) && !x.in_use && x.risk <= cfg.risk_auto && (!user_only || x.scope == catalog::Scope::User)).collect();
        let sum: u64 = sel.iter().map(|x| x.bytes).sum();
        println!("Cleaning {} categories ({}){}", sel.len(), fmt::bytes(sum), if cfg.dry_run { " [dry-run]" } else { "" });
        let rep = clean::clean(&sel, &cfg, &d, "Command line", &|_| {});
        println!("{}: {} in {} items", if cfg.dry_run { "Would remove" } else { "Removed" }, fmt::bytes(rep.freed), rep.removed);
        if rep.quarantined > 0 { println!("{} of it is in Quarantine. Restore it from the app.", fmt::bytes(rep.quarantined)); }
        for e in rep.errors.iter().take(10) { eprintln!("  ! {e}"); }
    }
    true
}

/// Run by the systemd user timer (a LaunchAgent on macOS): scan, record the disk sample, notify (and optionally clean the safe tier).
fn scheduled() {
    use docnux_core::{history::Hist, lens, schedule};
    let cfg = Config::load();
    let d = distro::detect();
    let rules = catalog::build(&d);
    let pr = Arc::new(scan::Progress::default());
    let f = scan::scan(&rules, &d, &scan::ScanOpts { artifact_days: cfg.artifact_days as f32 }, &pr);
    let safe: u64 = f.iter().filter(|x| risk::tier(x.risk) == risk::Tier::Safe && x.hold == scan::Hold::None && !x.manual && !x.in_use && x.scope == catalog::Scope::User).map(|x| x.bytes).sum();
    let mut h = Hist::load();
    let (t, u) = lens::disk(std::path::Path::new("/"));
    h.record_disk(u, t);
    // DocMac never cleans while nobody looks
    if cfg.auto_clean && safe > 0 && cfg!(not(target_os = "macos")) {
        let sel: Vec<&scan::Finding> = f.iter().filter(|x| risk::tier(x.risk) == risk::Tier::Safe && !x.in_use && x.scope == catalog::Scope::User).collect();
        let rep = clean::clean(&sel, &cfg, &d, "Scheduled", &|_| {});
        h.record_event(rep.freed, "Scheduled cleanup");
        schedule::notify(docnux_core::NAME, &format!("{} cleaned automatically", fmt::bytes(rep.freed)));
    } else if safe >= cfg.notify_gb as u64 * 1_000_000_000 {
        schedule::notify(docnux_core::NAME, &format!("{} of safe junk is ready to clean. Open the app to review.", fmt::bytes(safe)));
    }
    h.save();
}
