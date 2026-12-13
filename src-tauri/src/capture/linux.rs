//! Linux: the desktop's own screenshot tool, asked for an interactive region. Reading the screen needs
//! no permission from us.

use std::ffi::OsString;
use std::path::Path;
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

/// Interactive region selection; `None` when the user cancelled.
pub fn capture_region() -> Result<Option<Vec<u8>>, String> {
    let tmp = tempfile::Builder::new()
        .prefix("tso-capture-")
        .suffix(".png")
        .tempfile()
        .map_err(|e| e.to_string())?
        .into_temp_path(); // removes the file on drop, whatever happens below
    capture_with_tools(&tmp, tool_installed, |program, args| {
        Command::new(program).args(args).status()
    })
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
