//! Open a folder or a web address the way the OS does when the user double-clicks it.

use std::ffi::OsStr;

/// Open `target` (a folder path or an `https:` / settings address) with the OS's default handler.
pub fn open(target: impl AsRef<OsStr>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let program = "open";
    // Explorer opens folders, and hands addresses to their default app.
    #[cfg(windows)]
    let program = "explorer.exe";
    #[cfg(not(any(target_os = "macos", windows)))]
    let program = "xdg-open";
    std::process::Command::new(program)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
