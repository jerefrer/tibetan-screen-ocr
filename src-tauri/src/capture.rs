//! Screen capture: the user selects a region of the screen, and the app gets its pixels.
//!
//! - macOS: the system's own tool, `screencapture -i`, behind the Screen Recording permission.
//! - Windows: our own overlay over a frozen image of the screens (see `select` and `windows`).
//! - Linux: the Screenshot portal, then the desktop's screenshot tool (`gnome-screenshot`, `spectacle` or
//!   `maim`) when no portal answers.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, test))]
mod select;
#[cfg(windows)]
pub(crate) mod windows;

#[cfg(target_os = "linux")]
pub use linux::capture_region;
#[cfg(target_os = "macos")]
pub use macos::{
    PROBE_ARG, capture_region, has_screen_recording, probe, request_screen_recording, settle_direct_access,
};
#[cfg(windows)]
pub use windows::capture_region;

/// Windows needs no permission to read the screen.
#[cfg(windows)]
pub fn has_screen_recording() -> bool {
    true
}

/// Only macOS asks for direct access.
#[cfg(not(target_os = "macos"))]
pub fn settle_direct_access() -> bool {
    false
}

/// Windows needs no permission to read the screen.
#[cfg(windows)]
pub fn request_screen_recording() {}

/// Linux needs no permission to read the screen.
#[cfg(target_os = "linux")]
pub fn has_screen_recording() -> bool {
    true
}

/// Linux needs no permission to read the screen.
#[cfg(target_os = "linux")]
pub fn request_screen_recording() {}
