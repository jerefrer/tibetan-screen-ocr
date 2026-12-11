//! The app's own event log, `app.log` next to the engine's `llama-server.log` (the folder the tray's
//! "Open log folder" opens). One line per event with a local timestamp, rotated at 5 MB.
//!
//! Privacy: never log recognised text or clipboard content, only counts and timings.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use ocr_core::engine::rotate_log;
use ocr_core::supervisor::{EngineEvent, StopReason};

use crate::flow::CaptureOutcome;
use crate::settings::Settings;

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// `app.log` in the folder of the engine log.
pub fn path() -> PathBuf {
    ocr_core::cli::log_path().with_file_name("app.log")
}

/// Append `message` to the app log. Failures go to stderr: logging must never stop the app.
pub fn log(message: &str) {
    // One writer at a time, so rotation and appends from several threads do not interleave.
    static WRITER: Mutex<()> = Mutex::new(());
    let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = append(&path(), MAX_LOG_BYTES, &timestamp(), message) {
        eprintln!("tibetan-screen-ocr: cannot write the app log: {e}");
    }
}

fn append(path: &Path, max_bytes: u64, timestamp: &str, message: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A log that cannot be rotated only grows; the line is still worth writing.
    let _ = rotate_log(path, max_bytes);
    let flat = message.replace("\r\n", "\n").replace(['\n', '\r'], " | ");
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    // One write per line, so concurrent processes cannot split it.
    file.write_all(format!("{timestamp} {flat}\n").as_bytes())
}

fn timestamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f %z").to_string()
}

fn seconds(d: Duration) -> String {
    format!("{:.1} s", d.as_secs_f64())
}

/// The log line of a capture: what happened and how long selecting and reading took.
pub fn capture_message(outcome: &CaptureOutcome, selection: Duration, ocr: Duration) -> String {
    let timings = format!("(selection {}, OCR {})", seconds(selection), seconds(ocr));
    match outcome {
        CaptureOutcome::Cancelled => format!("capture: cancelled after {}", seconds(selection)),
        CaptureOutcome::NoText => format!("capture: no Tibetan text found {timings}"),
        // The preview is recognised text: only its length is logged.
        CaptureOutcome::Copied { chars, .. } => format!("capture: copied {chars} characters {timings}"),
        CaptureOutcome::Failed { message } => format!("capture: failed {timings}: {message}"),
    }
}

pub fn engine_message(event: &EngineEvent) -> String {
    match event {
        EngineEvent::Started { load, restart: false } => format!("engine: started in {}", seconds(*load)),
        EngineEvent::Started { load, restart: true } => {
            format!("engine: restarted in {} after it exited", seconds(*load))
        }
        EngineEvent::StartFailed { error } => format!("engine: failed to start: {error}"),
        EngineEvent::Stopped { reason } => match reason {
            StopReason::Idle => "engine: stopped after the idle timeout".into(),
            StopReason::Requested => "engine: stopped".into(),
            StopReason::Exited => "engine: exited unexpectedly".into(),
        },
    }
}

/// The names of the settings that differ, sorted.
pub fn changed_settings(old: &Settings, new: &Settings) -> Vec<String> {
    let (serde_json::Value::Object(old), serde_json::Value::Object(new)) = (
        serde_json::to_value(old).unwrap_or_default(),
        serde_json::to_value(new).unwrap_or_default(),
    ) else {
        return Vec::new();
    };
    let mut names: Vec<String> = new
        .iter()
        .filter(|(name, value)| old.get(*name) != Some(value))
        .map(|(name, _)| name.clone())
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Feedback;

    const TS: &str = "2026-12-11 14:03:22.123 +0100";

    #[test]
    fn should_append_one_timestamped_line_per_event_when_logging() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("sub").join("app.log");
        append(&log, 1000, TS, "app started").unwrap();
        append(&log, 1000, TS, "capture cancelled").unwrap();
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            format!("{TS} app started\n{TS} capture cancelled\n")
        );
    }

    #[test]
    fn should_keep_one_line_when_message_has_line_breaks() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("app.log");
        append(&log, 1000, TS, "engine failed:\nline one\r\nline two").unwrap();
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            format!("{TS} engine failed: | line one | line two\n")
        );
    }

    #[test]
    fn should_rotate_when_log_exceeds_limit() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("app.log");
        std::fs::write(&log, vec![b'a'; 100]).unwrap();
        append(&log, 50, TS, "next").unwrap();
        assert_eq!(std::fs::read(dir.path().join("app.log.1")).unwrap().len(), 100);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), format!("{TS} next\n"));
    }

    #[test]
    fn should_format_local_timestamp_with_milliseconds_and_offset() {
        let ts = timestamp();
        // "YYYY-MM-DD HH:MM:SS.mmm +hhmm"
        assert_eq!(ts.len(), TS.len(), "{ts}");
        assert_eq!(&ts[4..5], "-");
        assert_eq!(&ts[10..11], " ");
        assert_eq!(&ts[19..20], ".");
        assert!(ts[24..].starts_with(['+', '-']), "{ts}");
    }

    #[test]
    fn should_log_count_and_timings_but_never_the_text_when_copied() {
        let outcome = CaptureOutcome::Copied {
            preview: "བཀྲ་ཤིས་བདེ་ལེགས།".into(),
            chars: 17,
        };
        let line = capture_message(&outcome, Duration::from_millis(2300), Duration::from_millis(1450));
        assert_eq!(line, "capture: copied 17 characters (selection 2.3 s, OCR 1.4 s)");
        assert!(!line.contains("བཀྲ"));
    }

    #[test]
    fn should_log_each_capture_outcome_when_capture_ends() {
        let sel = Duration::from_millis(1000);
        let ocr = Duration::from_millis(500);
        assert_eq!(
            capture_message(&CaptureOutcome::Cancelled, sel, ocr),
            "capture: cancelled after 1.0 s"
        );
        assert_eq!(
            capture_message(&CaptureOutcome::NoText, sel, ocr),
            "capture: no Tibetan text found (selection 1.0 s, OCR 0.5 s)"
        );
        assert_eq!(
            capture_message(
                &CaptureOutcome::Failed {
                    message: "server died".into()
                },
                sel,
                ocr
            ),
            "capture: failed (selection 1.0 s, OCR 0.5 s): server died"
        );
    }

    #[test]
    fn should_describe_engine_events_when_engine_changes() {
        let cases = [
            (
                EngineEvent::Started {
                    load: Duration::from_millis(4200),
                    restart: false,
                },
                "engine: started in 4.2 s",
            ),
            (
                EngineEvent::Started {
                    load: Duration::from_millis(3000),
                    restart: true,
                },
                "engine: restarted in 3.0 s after it exited",
            ),
            (
                EngineEvent::StartFailed {
                    error: "no model".into(),
                },
                "engine: failed to start: no model",
            ),
            (
                EngineEvent::Stopped {
                    reason: StopReason::Idle,
                },
                "engine: stopped after the idle timeout",
            ),
            (
                EngineEvent::Stopped {
                    reason: StopReason::Requested,
                },
                "engine: stopped",
            ),
            (
                EngineEvent::Stopped {
                    reason: StopReason::Exited,
                },
                "engine: exited unexpectedly",
            ),
        ];
        for (event, line) in cases {
            assert_eq!(engine_message(&event), line);
        }
    }

    #[test]
    fn should_name_changed_settings_when_settings_saved() {
        let old = Settings::default();
        let new = Settings {
            wylie: true,
            feedback: Feedback::Sound,
            ..Settings::default()
        };
        assert_eq!(changed_settings(&old, &new), vec!["feedback", "wylie"]);
        assert!(changed_settings(&old, &old).is_empty());
    }
}
