//! Screen capture: the user selects a region with the system's own tool, and the app gets its pixels.
//!
//! - macOS: `screencapture -i`, behind the Screen Recording permission.
//! - Windows: the snipping overlay (`ms-screenclip:`), which puts the selection on the clipboard.

#[cfg(target_os = "macos")]
mod macos;
#[cfg_attr(not(windows), allow(dead_code))]
mod snip;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::{capture_region, has_screen_recording, request_screen_recording};
#[cfg(windows)]
pub use windows::capture_region;

/// Windows needs no permission to read the screen.
#[cfg(windows)]
pub fn has_screen_recording() -> bool {
    true
}

/// Windows needs no permission to read the screen.
#[cfg(windows)]
pub fn request_screen_recording() {}
