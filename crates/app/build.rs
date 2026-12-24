fn main() {
    let cfg = slint_build::CompilerConfiguration::new().with_bundled_translations("lang").with_default_translation_context(slint_build::DefaultTranslationContext::None);
    // the menu bar icon only exists on macOS
    let mac = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|t| t == "macos");
    slint_build::compile_with_config(if mac { "ui/mac.slint" } else { "ui/app.slint" }, cfg).unwrap();
    println!("cargo:rerun-if-changed=lang");
}
