//! DocMac is Docnux built for macOS. It has its own version and releases; everything else is in `crates/app` and `crates/core`.
fn main() {
    if cfg!(target_os = "macos") { docnux_app::run(env!("CARGO_PKG_VERSION")) }
    else { eprintln!("DocMac is for macOS. On Linux, use docnux."); std::process::exit(1); }
}
