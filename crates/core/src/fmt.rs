pub fn bytes(n: u64) -> String {
    const U: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if n < 1000 { return format!("{} B", n); }
    let mut v = n as f64;
    let mut i = 0;
    // Roll over at 1000 so a number never needs four digits (0.99 GB, not 1016 MB).
    while v >= 999.5 && i < U.len() - 1 { v /= 1024.0; i += 1; }
    if v >= 100.0 { format!("{:.0} {}", v, U[i]) }
    else if v >= 10.0 { format!("{:.1} {}", v, U[i]) }
    else { format!("{:.2} {}", v, U[i]) }
}

pub fn age(days: f32) -> String {
    if days < 1.0 { "today".into() }
    else if days < 30.0 { format!("{:.0} d ago", days) }
    else if days < 365.0 { format!("{:.0} mo ago", days / 30.0) }
    else { format!("{:.1} y ago", days / 365.0) }
}

pub fn dur(secs: u64) -> String {
    let d = secs / 86400; let h = secs % 86400 / 3600; let m = secs % 3600 / 60;
    if d > 0 { format!("{}d {}h", d, h) } else if h > 0 { format!("{}h {}m", h, m) } else { format!("{}m", m) }
}

pub fn rate(bps: f64) -> String {
    format!("{}/s", bytes(bps.max(0.0) as u64))
}

/// Local date and time, "2026-12-24 14:20".
pub fn stamp(t: i64) -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = t as libc::time_t;
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() { return String::new(); }
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Days from 1970 to a date of the calendar.
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    // counting years from March
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719468
}
