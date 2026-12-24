//! Linux: the Screenshot portal first (the desktop asks the user for the region, on Wayland and X11), then
//! the desktop's own screenshot tool when no portal answers. Reading the screen needs no permission from us.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

use crate::locale::t;

/// Each supported tool with the arguments that make it ask the user for a region and write a PNG to
/// `out`, in the order they are tried.
pub(crate) fn tool_commands(out: &Path) -> Vec<(&'static str, Vec<OsString>)> {
    let args = |flags: &[&str]| -> Vec<OsString> {
        flags
            .iter()
            .map(OsString::from)
            .chain(Some(out.as_os_str().to_owned()))
            .collect()
    };
    vec![
        ("gnome-screenshot", args(&["-a", "-f"])),
        ("spectacle", args(&["-r", "-b", "-n", "-o"])),
        ("maim", args(&["-s"])),
    ]
}

/// What the Screenshot portal made of the request.
pub(crate) enum PortalOutcome {
    Image(Vec<u8>),
    Cancelled,
    /// No portal service, or none that implements Screenshot: the tools may still work.
    Unavailable,
}

/// Interactive region selection; `None` when the user cancelled.
pub fn capture_region() -> Result<Option<Vec<u8>>, String> {
    capture_with(capture_with_portal, || {
        let tmp = tempfile::Builder::new()
            .prefix("tso-capture-")
            .suffix(".png")
            .tempfile()
            .map_err(|e| e.to_string())?
            .into_temp_path(); // removes the file on drop, whatever happens below
        capture_with_tools(&tmp, tool_installed, |program, args| {
            Command::new(program).args(args).status()
        })
    })
}

/// The portal first; the tools only when it is unavailable. A cancel or an error never reaches them: the
/// user would be asked for a region twice.
pub(crate) fn capture_with(
    portal: impl FnOnce() -> Result<PortalOutcome, String>,
    tools: impl FnOnce() -> Result<Option<Vec<u8>>, String>,
) -> Result<Option<Vec<u8>>, String> {
    match portal()? {
        PortalOutcome::Image(bytes) => Ok(Some(bytes)),
        PortalOutcome::Cancelled => Ok(None),
        PortalOutcome::Unavailable => {
            crate::applog::log("capture: no screenshot portal, trying the desktop's tools");
            tools()
        }
    }
}

fn capture_with_portal() -> Result<PortalOutcome, String> {
    use ashpd::desktop::screenshot::Screenshot;
    let request = async {
        let response = Screenshot::request().interactive(true).modal(true).send().await?;
        response.response()
    };
    // The capture already runs on its own thread, so blocking here stalls nothing.
    let screenshot = match tauri::async_runtime::block_on(request) {
        Ok(screenshot) => screenshot,
        Err(e) => {
            let gnome = desktop_is_gnome(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref());
            return classify_error(&e, gnome);
        }
    };
    let path = file_path_from_uri(screenshot.uri().as_str())
        .ok_or_else(|| format!("screenshot portal: unexpected address {}", screenshot.uri()))?;
    let bytes = std::fs::read(&path).map_err(|e| format!("screenshot portal: {}: {e}", path.display()));
    // The portal leaves its file in the user's Pictures folder: it holds what was on screen, so it goes.
    match std::fs::remove_file(&path) {
        Ok(()) => crate::applog::log("capture: portal file removed"),
        Err(e) => crate::applog::log(&format!("capture: portal file {} not removed: {e}", path.display())),
    }
    let bytes = bytes?;
    // A cancel is the portal's Cancelled response; an empty file after a success is a failure.
    if bytes.is_empty() {
        return Err("screenshot portal: it returned an empty screenshot".to_owned());
    }
    Ok(PortalOutcome::Image(bytes))
}

/// Whether `XDG_CURRENT_DESKTOP` (a colon-separated list, such as Ubuntu's `ubuntu:GNOME`) names GNOME.
pub(crate) fn desktop_is_gnome(current_desktop: Option<&str>) -> bool {
    current_desktop.is_some_and(|value| value.split(':').any(|name| name.eq_ignore_ascii_case("gnome")))
}

/// What a failed portal request means. The user's cancel is the only error that must never reach the
/// tools; whatever says there is no usable portal (no session bus, no portal service, no backend that
/// implements Screenshot, as on sway or i3) lets the tools try. Anything else is a real failure.
///
/// On GNOME (`gnome`), a request that ends without saying why is the user's cancel: GNOME's portal
/// answers a closed screenshot UI, or a request made while the UI is already open, that way
/// ("InteractiveScreenshot didn't return a file"), and its Screenshot backend is always there, so no tool
/// could do better.
pub(crate) fn classify_error(e: &ashpd::Error, gnome: bool) -> Result<PortalOutcome, String> {
    use ashpd::desktop::ResponseError;
    match e {
        ashpd::Error::Response(ResponseError::Cancelled) => Ok(PortalOutcome::Cancelled),
        ashpd::Error::Response(ResponseError::Other) if gnome => {
            crate::applog::log("capture: the GNOME portal ended without an image, taken as a cancel");
            Ok(PortalOutcome::Cancelled)
        }
        // The backend failed without saying why; the tools may still work.
        ashpd::Error::Response(ResponseError::Other) => Ok(PortalOutcome::Unavailable),
        ashpd::Error::Portal(ashpd::PortalError::NotFound(_)) => Ok(PortalOutcome::Unavailable),
        ashpd::Error::Portal(ashpd::PortalError::ZBus(z)) | ashpd::Error::Zbus(z) if bus_unusable(z) => {
            Ok(PortalOutcome::Unavailable)
        }
        ashpd::Error::PortalNotFound(_) | ashpd::Error::IO(_) => Ok(PortalOutcome::Unavailable),
        _ => Err(format!("screenshot portal: {e}")),
    }
}

/// Whether a D-Bus error says there is no session bus, or no portal service or interface on it.
fn bus_unusable(e: &ashpd::zbus::Error) -> bool {
    use ashpd::zbus::Error as Z;
    use ashpd::zbus::fdo::Error as Fdo;
    match e {
        Z::Address(_) | Z::InputOutput(_) | Z::Handshake(_) => true,
        Z::FDO(fdo) => matches!(
            **fdo,
            Fdo::ServiceUnknown(_) | Fdo::UnknownInterface(_) | Fdo::UnknownMethod(_) | Fdo::UnknownObject(_)
        ),
        Z::MethodError(name, ..) => matches!(
            name.as_str(),
            "org.freedesktop.DBus.Error.ServiceUnknown"
                | "org.freedesktop.DBus.Error.UnknownInterface"
                | "org.freedesktop.DBus.Error.UnknownMethod"
                | "org.freedesktop.DBus.Error.UnknownObject"
        ),
        _ => false,
    }
}

/// The path of a `file://` address, percent-decoded; anything else is not ours to read.
pub(crate) fn file_path_from_uri(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let rest = uri.strip_prefix("file://")?;
    // `file://host/path` is possible in theory; the portal always sends an empty host.
    let path = rest.strip_prefix('/').map(|p| format!("/{p}"))?;
    let raw = path.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = std::str::from_utf8(raw.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(OsString::from_vec(out)))
}

/// Whether `program` is an executable file in one of the `PATH` folders.
fn tool_installed(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            std::fs::metadata(dir.join(program)).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    })
}

/// Run the first installed tool of `tool_commands`. The file decides, as on macOS: bytes are a capture
/// whatever the exit status, and a missing or empty file is a cancel (each tool exits 0 or 1 on Esc).
/// Only a tool that cannot run, or no tool at all, is an error.
pub(crate) fn capture_with_tools(
    out: &Path,
    exists: impl Fn(&str) -> bool,
    mut run: impl FnMut(&str, &[OsString]) -> std::io::Result<ExitStatus>,
) -> Result<Option<Vec<u8>>, String> {
    let Some((program, args)) = tool_commands(out).into_iter().find(|(program, _)| exists(program)) else {
        return Err(t("error.no_screenshot_tool"));
    };
    run(program, &args).map_err(|e| format!("{program}: {e}"))?;
    read_capture(out)
}

/// The PNG the tool wrote; a missing or empty file means cancelled. The file is deleted.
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
    use crate::locale::t;
    use std::os::unix::process::ExitStatusExt;
    use std::path::PathBuf;

    fn ok() -> std::io::Result<ExitStatus> {
        Ok(ExitStatus::from_raw(0))
    }

    #[test]
    fn should_decode_spaces_when_the_uri_is_percent_encoded() {
        let path = file_path_from_uri("file:///home/a/Pictures/Screenshot%20from%202026.png");
        assert_eq!(path, Some(PathBuf::from("/home/a/Pictures/Screenshot from 2026.png")));
    }

    #[test]
    fn should_refuse_when_the_uri_is_not_a_file() {
        assert_eq!(file_path_from_uri("https://x/y.png"), None);
        assert_eq!(file_path_from_uri("file://host/y.png"), None);
        assert_eq!(file_path_from_uri("file:///a%2"), None);
    }

    #[test]
    fn should_fall_back_to_tools_only_when_the_portal_is_unavailable() {
        for (outcome, expected, tools_ran) in [
            (PortalOutcome::Cancelled, Ok(None), false),
            (PortalOutcome::Image(b"png".to_vec()), Ok(Some(b"png".to_vec())), false),
            (PortalOutcome::Unavailable, Ok(Some(b"tool".to_vec())), true),
        ] {
            let mut ran = false;
            let result = capture_with(
                || Ok(outcome),
                || {
                    ran = true;
                    Ok(Some(b"tool".to_vec()))
                },
            );
            assert_eq!((result, ran), (expected, tools_ran));
        }
    }

    #[test]
    fn should_not_run_the_tools_when_the_portal_fails() {
        let mut ran = false;
        let result = capture_with(
            || Err("boom".into()),
            || {
                ran = true;
                Ok(None)
            },
        );
        assert_eq!((result, ran), (Err("boom".to_owned()), false));
    }

    fn outcome(e: ashpd::Error) -> &'static str {
        outcome_on(e, false)
    }

    fn outcome_on(e: ashpd::Error, gnome: bool) -> &'static str {
        match classify_error(&e, gnome) {
            Ok(PortalOutcome::Cancelled) => "cancelled",
            Ok(PortalOutcome::Unavailable) => "unavailable",
            Ok(PortalOutcome::Image(_)) => "image",
            Err(_) => "error",
        }
    }

    #[test]
    fn should_map_a_user_cancel_to_cancelled_when_classifying_portal_errors() {
        use ashpd::desktop::ResponseError;
        assert_eq!(outcome(ashpd::Error::Response(ResponseError::Cancelled)), "cancelled");
    }

    #[test]
    fn should_treat_a_missing_service_as_unavailable_when_classifying_portal_errors() {
        use ashpd::zbus::fdo::Error as Fdo;
        let fdo = |e| ashpd::Error::Zbus(ashpd::zbus::Error::FDO(Box::new(e)));
        assert_eq!(outcome(fdo(Fdo::ServiceUnknown("x".into()))), "unavailable");
        assert_eq!(outcome(fdo(Fdo::AccessDenied("x".into()))), "error");
    }

    #[test]
    fn should_treat_a_missing_session_bus_as_unavailable_when_classifying_portal_errors() {
        let address = ashpd::Error::Zbus(ashpd::zbus::Error::Address("unset".into()));
        let io = ashpd::Error::IO(std::io::Error::other("no bus"));
        assert_eq!(outcome(address), "unavailable");
        assert_eq!(outcome(io), "unavailable");
    }

    #[test]
    fn should_treat_a_portal_without_a_screenshot_backend_as_unavailable_when_classifying() {
        use ashpd::desktop::ResponseError;
        assert_eq!(outcome(ashpd::Error::Response(ResponseError::Other)), "unavailable");
        assert_eq!(
            outcome(ashpd::Error::Portal(ashpd::PortalError::NotFound("x".into()))),
            "unavailable"
        );
    }

    #[test]
    fn should_treat_an_unexplained_end_as_a_cancel_when_the_portal_is_gnome() {
        // GNOME's portal answers a closed screenshot UI with "other", not "cancelled".
        use ashpd::desktop::ResponseError;
        assert_eq!(
            outcome_on(ashpd::Error::Response(ResponseError::Other), true),
            "cancelled"
        );
        assert_eq!(
            outcome_on(ashpd::Error::Response(ResponseError::Cancelled), true),
            "cancelled"
        );
    }

    #[test]
    fn should_still_report_a_missing_portal_when_the_desktop_is_gnome() {
        use ashpd::zbus::fdo::Error as Fdo;
        let missing = ashpd::Error::Zbus(ashpd::zbus::Error::FDO(Box::new(Fdo::ServiceUnknown("x".into()))));
        assert_eq!(outcome_on(missing, true), "unavailable");
    }

    #[test]
    fn should_recognise_gnome_when_reading_the_current_desktop() {
        for (value, expected) in [
            (Some("ubuntu:GNOME"), true),
            (Some("GNOME"), true),
            (Some("gnome"), true),
            (Some("GNOME-Flashback:GNOME"), true),
            (Some("KDE"), false),
            (Some("sway"), false),
            (Some(""), false),
            (None, false),
        ] {
            assert_eq!(desktop_is_gnome(value), expected, "{value:?}");
        }
    }

    #[test]
    fn should_report_an_error_when_the_portal_fails_for_another_reason() {
        assert_eq!(outcome(ashpd::Error::NoResponse), "error");
    }

    #[test]
    fn should_try_gnome_then_spectacle_then_maim_when_listing_tools() {
        let out = PathBuf::from("/tmp/c.png");
        let tools = tool_commands(&out);
        let names: Vec<_> = tools.iter().map(|(p, _)| *p).collect();
        assert_eq!(names, ["gnome-screenshot", "spectacle", "maim"]);
        for (_, args) in &tools {
            assert_eq!(args.last().map(OsString::as_os_str), Some(out.as_os_str()));
        }
    }

    #[test]
    fn should_use_the_first_installed_tool_when_several_are_missing() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("c.png");
        let mut ran = Vec::new();
        let result = capture_with_tools(
            &out,
            |p| p == "maim",
            |p, args| {
                ran.push(p.to_owned());
                std::fs::write(args.last().unwrap(), b"png").unwrap();
                ok()
            },
        );
        assert_eq!(ran, ["maim"]);
        assert_eq!(result, Ok(Some(b"png".to_vec())));
        assert!(!out.exists());
    }

    #[test]
    fn should_report_cancel_when_the_tool_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("c.png");
        for code in [0, 1 << 8] {
            let missing = capture_with_tools(&out, |_| true, |_, _| Ok(ExitStatus::from_raw(code)));
            assert_eq!(missing, Ok(None));
            std::fs::write(&out, b"").unwrap();
            let empty = capture_with_tools(&out, |_| true, |_, _| Ok(ExitStatus::from_raw(code)));
            assert_eq!(empty, Ok(None));
        }
    }

    #[test]
    fn should_name_the_tools_to_install_when_none_exists() {
        let out = PathBuf::from("/tmp/c.png");
        let result = capture_with_tools(&out, |_| false, |_, _| ok());
        assert_eq!(result, Err(t("error.no_screenshot_tool")));
    }
}
