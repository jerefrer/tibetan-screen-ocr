//! Screen capture through the system's `screencapture` and the Screen Recording permission.

use std::path::Path;

use core_graphics::access::ScreenCaptureAccess;

use crate::locale::t_with;

pub fn has_screen_recording() -> bool {
    ScreenCaptureAccess.preflight()
}

pub fn request_screen_recording() {
    ScreenCaptureAccess.request();
}

/// Interactive region selection; `None` when the user cancelled.
pub fn capture_region() -> Result<Option<Vec<u8>>, String> {
    let tmp = tempfile::Builder::new()
        .prefix("tso-capture-")
        .suffix(".png")
        .tempfile()
        .map_err(|e| e.to_string())?
        .into_temp_path(); // removes the file on drop, whatever happens below
    let status = std::process::Command::new("/usr/sbin/screencapture")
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
