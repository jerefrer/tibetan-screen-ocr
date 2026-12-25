//! macOS: the system's `screencapture` and the Screen Recording permission.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use core_graphics::access::ScreenCaptureAccess;

use crate::locale::t_with;

/// The argument that makes the app answer [`probe`] and exit.
pub const PROBE_ARG: &str = "--screen-recording-probe";

/// Set once the permission was seen: it is not asked again, since macOS ends the app when it is withdrawn.
static GRANTED: AtomicBool = AtomicBool::new(false);

/// Whether the app may read the screen. macOS keeps answering a running process with what it knew when the
/// process first asked, so a permission given since then only shows to a new process: the app starts itself
/// once more to ask. `screencapture` is a new process too, so a capture then works without a restart.
/// Takes a moment while the permission is missing: not for the main thread.
pub fn has_screen_recording() -> bool {
    let granted = GRANTED.load(Ordering::SeqCst) || ScreenCaptureAccess.preflight() || granted_to_a_new_process();
    if granted {
        GRANTED.store(true, Ordering::SeqCst);
    }
    granted
}

fn granted_to_a_new_process() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    Command::new(exe)
        .arg(PROBE_ARG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// What the process started with [`PROBE_ARG`] answers.
pub fn probe() -> bool {
    ScreenCaptureAccess.preflight()
}

pub fn request_screen_recording() {
    ScreenCaptureAccess.request();
}

/// Whether this macOS asks, at an app's first capture, to let it read the screen without the system's window
/// picker. The question comes on top of the Screen Recording permission, since macOS 15.
fn asks_for_direct_access(major: isize) -> bool {
    major >= 15
}

/// Take a one-point picture and throw it away, so that macOS asks for direct access now rather than in the
/// middle of the first real capture. Returns whether this macOS asks at all; it does not say if it just did.
pub fn settle_direct_access() -> bool {
    let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    if !asks_for_direct_access(version.majorVersion) {
        return false;
    }
    if let Ok(tmp) = tempfile::Builder::new().prefix("tso-access-").suffix(".png").tempfile() {
        let _ = Command::new("/usr/sbin/screencapture")
            .args(["-x", "-R0,0,1,1"])
            .arg(tmp.path())
            .status();
    }
    true
}

/// Interactive region selection; `None` when the user cancelled.
pub fn capture_region() -> Result<Option<Vec<u8>>, String> {
    let tmp = tempfile::Builder::new()
        .prefix("tso-capture-")
        .suffix(".png")
        .tempfile()
        .map_err(|e| e.to_string())?
        .into_temp_path(); // removes the file on drop, whatever happens below
    let status = Command::new("/usr/sbin/screencapture")
        .args(["-i", "-x"])
        .arg(&tmp)
        .status()
        .map_err(|e| t_with("error.screencapture_run", &[("detail", &e.to_string())]))?;
    interpret(
        status.success(),
        read_capture(&tmp),
        &t_with("error.screencapture_failed", &[("status", &status.to_string())]),
    )
}

/// The file decides: bytes are a capture whatever the exit status, an empty or missing file is a
/// cancel (Esc makes `screencapture` leave no image), and only an unreadable file after a failed run
/// is reported, with the status message.
fn interpret(
    status_ok: bool,
    file: Result<Option<Vec<u8>>, String>,
    failed_message: &str,
) -> Result<Option<Vec<u8>>, String> {
    match file {
        Ok(bytes) => Ok(bytes),
        Err(_) if !status_ok => Err(failed_message.to_owned()),
        Err(e) => Err(e),
    }
}

/// The PNG `screencapture` wrote; a missing or empty file means cancelled. The file is deleted.
fn read_capture(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let _ = std::fs::remove_file(path);
    Ok(if bytes.is_empty() { None } else { Some(bytes) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_expect_the_direct_access_question_only_since_macos_15() {
        assert!(!asks_for_direct_access(14));
        assert!(asks_for_direct_access(15));
    }

    #[test]
    fn should_treat_empty_file_as_cancel_when_status_is_non_zero() {
        assert_eq!(interpret(false, Ok(None), "failed"), Ok(None));
        assert_eq!(interpret(true, Ok(None), "failed"), Ok(None));
    }

    #[test]
    fn should_return_bytes_when_file_has_content_whatever_the_status() {
        assert_eq!(
            interpret(false, Ok(Some(b"png".to_vec())), "failed"),
            Ok(Some(b"png".to_vec()))
        );
        assert_eq!(
            interpret(true, Ok(Some(b"png".to_vec())), "failed"),
            Ok(Some(b"png".to_vec()))
        );
    }

    #[test]
    fn should_report_status_message_when_run_failed_and_file_unreadable() {
        assert_eq!(interpret(false, Err("denied".into()), "failed"), Err("failed".into()));
        assert_eq!(interpret(true, Err("denied".into()), "failed"), Err("denied".into()));
    }

    #[test]
    fn should_return_none_when_capture_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.png");
        std::fs::write(&path, b"").unwrap();
        assert_eq!(read_capture(&path), Ok(None));
        assert!(!path.exists());
        assert_eq!(read_capture(&dir.path().join("missing.png")), Ok(None));
    }

    #[test]
    fn should_return_bytes_and_delete_file_when_capture_has_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.png");
        std::fs::write(&path, b"png").unwrap();
        assert_eq!(read_capture(&path), Ok(Some(b"png".to_vec())));
        assert!(!path.exists());
    }
}
