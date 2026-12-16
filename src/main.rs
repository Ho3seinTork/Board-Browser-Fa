//! BoardBrowser: an infinite-canvas spatial web browser for Windows.
//!
//! One window. At the bottom is the board, a web page (ui/) with the dot
//! grid, toolbar, card frames and minimap. Every card's web page is its own
//! WebView2 in a native child window laid over the card body and clipped so
//! board UI that should be on top stays visible. All web views share one
//! WebView2 environment, so they share the browser and GPU processes.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod assets;
#[cfg(windows)]
mod cards;
#[cfg(windows)]
mod native;
#[cfg(windows)]
mod paths;
#[cfg(windows)]
mod selftest;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let selftest = selftest::Options::from_args(&args);
    if let Err(e) = app::run(selftest) {
        native::error_box(
            "BoardBrowser",
            &format!("BoardBrowser could not start.\n\n{e}"),
        );
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("BoardBrowser runs on Windows 10/11 (it uses Microsoft Edge WebView2).");
    std::process::exit(1);
}
