use cleanmylinux_core::{catalog, clean, config::Config, distro, fmt, risk, scan};
use std::sync::Arc;

pub const HELP: &str = "CleanMyLinux — smart Linux cleaner

Usage:
  cleanmylinux                 open the graphical app
  cleanmylinux --scan          scan and show results (deletes nothing)
  cleanmylinux --clean         clean SAFE items (risk <= threshold); add --dry-run to simulate, --user-only to skip system areas, --only id1,id2 to limit, --risk 0.5 for the risk threshold
  cleanmylinux --scheduled     silent scan for the timer (notifies when safe junk exceeds the threshold)
  cleanmylinux --version
";

pub fn run(args: &[String]) -> bool {
    if args.iter().any(|a| a == "--help" || a == "-h") { print!("{HELP}"); return true; }
    if args.iter().any(|a| a == "--version") { println!("cleanmylinux {}", env!("CARGO_PKG_VERSION")); return true; }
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
    eprintln!("Distro: {} (packages: {})", d.name, d.pkg.label());
    let rules = catalog::build(&d);
    let pr = Arc::new(scan::Progress::default());
    let f = scan::scan(&rules, &d, &scan::ScanOpts { artifact_days: cfg.artifact_days as f32 }, &pr);
    let mut total = 0u64;
    println!("{:<34} {:>10}  {:>6}  {}", "CATEGORY", "SIZE", "RISK", "TIER");
    for x in &f {
        total += x.bytes;
        let t = risk::tier(x.risk);
        println!("{:<34} {:>10}  {:>5.0}%  {}{}", x.name, fmt::bytes(x.bytes), x.risk * 100.0,
            match t { risk::Tier::Safe => "safe", risk::Tier::Review => "review", risk::Tier::Risky => "risky" },
            if x.in_use { " (in use)" } else { "" });
    }
    println!("{:-<60}\nTotal found: {}", "", fmt::bytes(total));
    if do_clean {
        let sel: Vec<&scan::Finding> = f.iter().filter(|x| only.as_ref().map_or(true, |o| o.contains(&x.id))).filter(|x| !x.in_use && x.risk <= cfg.risk_auto && (!user_only || x.scope == catalog::Scope::User)).collect();
        let sum: u64 = sel.iter().map(|x| x.bytes).sum();
        println!("Cleaning {} safe items ({}){}", sel.len(), fmt::bytes(sum), if cfg.dry_run { " [dry-run]" } else { "" });
        let rep = clean::clean(&sel, &cfg, &d, "CLI", &|_| {});
        println!("Freed: {} from {} items", fmt::bytes(rep.freed), rep.removed);
        for e in rep.errors.iter().take(10) { eprintln!("  ! {e}"); }
    }
    true
}

/// Run by the systemd user timer: scan, record the disk sample, notify (and optionally clean the safe tier).
fn scheduled() {
    use cleanmylinux_core::{history::Hist, lens, schedule};
    let cfg = Config::load();
    let d = distro::detect();
    let rules = catalog::build(&d);
    let pr = Arc::new(scan::Progress::default());
    let f = scan::scan(&rules, &d, &scan::ScanOpts { artifact_days: cfg.artifact_days as f32 }, &pr);
    let safe: u64 = f.iter().filter(|x| risk::tier(x.risk) == risk::Tier::Safe && !x.in_use && x.scope == catalog::Scope::User).map(|x| x.bytes).sum();
    let mut h = Hist::load();
    let (t, u) = lens::disk(std::path::Path::new("/"));
    h.record_disk(u, t);
    if cfg.auto_clean && safe > 0 {
        let sel: Vec<&scan::Finding> = f.iter().filter(|x| risk::tier(x.risk) == risk::Tier::Safe && !x.in_use && x.scope == catalog::Scope::User).collect();
        let rep = clean::clean(&sel, &cfg, &d, "Scheduled", &|_| {});
        h.record_event(rep.freed, "Scheduled cleanup");
        schedule::notify("CleanMyLinux", &format!("{} cleaned automatically", fmt::bytes(rep.freed)));
    } else if safe >= cfg.notify_gb as u64 * 1_000_000_000 {
        schedule::notify("CleanMyLinux", &format!("{} of safe junk is ready to clean. Open the app to review.", fmt::bytes(safe)));
    }
    h.save();
}
