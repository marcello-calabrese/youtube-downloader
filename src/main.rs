//! YouTube Downloader: a small Windows app that saves one YouTube video at a time.

// Release builds are a pure GUI program: Windows opens no console window for them.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ui;

fn main() {
    // Log to stderr. Release builds have no console, so this is visible in debug builds only.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    ui::run();
}
