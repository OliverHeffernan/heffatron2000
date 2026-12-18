//! `ht2` for machines without the desktop app, such as a Raspberry Pi: the daemon and the
//! command line, with no Tauri or web view.
fn main() {
    let args = margin_core::cli::invocation().unwrap_or_default();
    std::process::exit(margin_core::cli::main(args));
}
