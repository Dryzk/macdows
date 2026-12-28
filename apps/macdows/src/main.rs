#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! The dashboard owns the app lifecycle. The session worker owns input and
//! window transfers. Both the UI and worker use the same platform adapter.

mod app;
mod clipboard;
mod media;
mod native;
mod platform;
mod session;
mod wire;

const MAC: bool = cfg!(target_os = "macos");

fn main() -> std::process::ExitCode {
    app::run()
}
