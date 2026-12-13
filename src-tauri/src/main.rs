// A release build on Windows opens no console window; `ocr` attaches to the one it was started from.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod applog;
mod capture;
mod commands;
mod custom_sounds;
mod download;
mod feedback;
mod flow;
mod locale;
mod open;
mod pill;
mod release_notes;
mod settings;
#[cfg(target_os = "linux")]
mod shortcut_linux;
mod tray;
mod updates;
mod windows;

use std::process::ExitCode;

fn main() -> ExitCode {
    // Finder adds `-psn_<n>_<n>` when it launches an app; neither the CLI nor the app should see it.
    let args: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .filter(|a| !a.starts_with("-psn_"))
        .collect();
    if args.get(1).map(String::as_str) == Some("ocr") {
        #[cfg(windows)]
        attach_console();
        ocr_core::cli::run(args)
    } else {
        app::run(args)
    }
}

/// Print to the console the command line was typed in: a GUI-subsystem program has none of its own.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: no pointers; fails harmlessly when there is no parent console or one is attached already.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
