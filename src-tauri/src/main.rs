mod app;
mod applog;
mod capture;
mod commands;
mod custom_sounds;
mod download;
mod feedback;
mod flow;
mod locale;
mod pill;
mod release_notes;
mod settings;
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
        ocr_core::cli::run(args)
    } else {
        app::run(args)
    }
}
