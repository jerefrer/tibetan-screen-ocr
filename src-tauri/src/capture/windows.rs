//! Windows: open the snipping overlay, then wait for the selection on the clipboard (see `snip`).

use std::collections::HashSet;
use std::io::Cursor;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

use super::snip::{Next, Observation, SnipWatch};
use crate::locale::t_with;

/// How often the clipboard and the overlay are looked at.
const POLL: Duration = Duration::from_millis(100);
/// The processes that draw the snipping overlay: Snip & Sketch on Windows 10 and early Windows 11, the
/// Snipping Tool on later Windows 11.
const OVERLAY_PROCESSES: [&str; 2] = ["screenclippinghost.exe", "snippingtool.exe"];

/// Interactive region selection; `None` when the user cancelled (or nothing came before the timeout).
pub fn capture_region() -> Result<Option<Vec<u8>>, String> {
    // SAFETY: no arguments; reads a counter the system keeps.
    let sequence = unsafe { GetClipboardSequenceNumber() };
    // An overlay process already running (the Snipping Tool left open) is not ours to watch.
    let already_running = overlay_pids();
    std::process::Command::new("explorer.exe")
        .arg("ms-screenclip:")
        .spawn()
        .map_err(|e| t_with("error.screencapture_run", &[("detail", &e.to_string())]))?;
    let opened = Instant::now();
    let mut watch = SnipWatch::default();
    loop {
        std::thread::sleep(POLL);
        // SAFETY: as above.
        let changed = unsafe { GetClipboardSequenceNumber() } != sequence;
        let image = if changed { clipboard_png() } else { None };
        let overlay_running = overlay_pids().difference(&already_running).next().is_some();
        let seen = Observation {
            new_image: image.is_some(),
            overlay_running,
            elapsed: opened.elapsed(),
        };
        match watch.next(seen) {
            Next::Wait => {}
            Next::TakeImage => return Ok(image),
            Next::Cancelled => return Ok(None),
            Next::TimedOut => {
                crate::applog::log("capture: no snip after two minutes, giving up");
                return Ok(None);
            }
        }
    }
}

/// The clipboard's image as PNG bytes, if it holds one.
fn clipboard_png() -> Option<Vec<u8>> {
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let rgba = image::RgbaImage::from_raw(
        u32::try_from(image.width).ok()?,
        u32::try_from(image.height).ok()?,
        image.bytes.into_owned(),
    )?;
    let mut png = Vec::new();
    rgba.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// The ids of the running overlay processes.
fn overlay_pids() -> HashSet<u32> {
    let mut pids = HashSet::new();
    // SAFETY: a process snapshot, walked with an entry whose size field is set, and closed once.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return pids;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
            if OVERLAY_PROCESSES.contains(&name.as_str()) {
                pids.insert(entry.th32ProcessID);
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    pids
}
