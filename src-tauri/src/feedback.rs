//! What the user hears and sees after a capture: a notification, a system sound, or both.
//!
//! Sounds are referenced by a stable id (`"screenshot"`, `"system:Glass"`) and resolved to a file the OS
//! ships only when played. An unknown or missing sound is silence, never an error.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::flow::CaptureOutcome;
use crate::settings::{Feedback, Settings};

/// The id of macOS's own screenshot sound.
pub const SCREENSHOT: &str = "screenshot";
/// The prefix of a sound from `/System/Library/Sounds`, followed by its name without extension.
const SYSTEM_PREFIX: &str = "system:";
const SCREENSHOT_PATH: &str =
    "/System/Library/Components/CoreAudio.component/Contents/SharedSupport/SystemSounds/system/Screen Capture.aif";
const SYSTEM_SOUNDS_DIR: &str = "/System/Library/Sounds";

/// Where the sounds live; tests point these at a temporary folder.
pub struct SoundRoots<'a> {
    pub screenshot: &'a Path,
    pub system_dir: &'a Path,
}

/// The folders of a real Mac.
pub fn system_roots() -> SoundRoots<'static> {
    SoundRoots {
        screenshot: Path::new(SCREENSHOT_PATH),
        system_dir: Path::new(SYSTEM_SOUNDS_DIR),
    }
}

/// One choice of the sound menus.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sound {
    pub id: String,
    pub label: String,
}

/// The sounds that exist on this Mac: the screenshot sound, then every `.aiff` of the system folder by name.
pub fn list_sounds(roots: &SoundRoots, screenshot_label: &str) -> Vec<Sound> {
    let mut sounds = Vec::new();
    if roots.screenshot.is_file() {
        sounds.push(Sound {
            id: SCREENSHOT.into(),
            label: screenshot_label.into(),
        });
    }
    let mut names: Vec<String> = std::fs::read_dir(roots.system_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let is_aiff = path.extension().is_some_and(|e| e == "aiff");
            let name = path.file_stem()?.to_str()?.to_owned();
            (is_aiff && is_plain_name(&name)).then_some(name)
        })
        .collect();
    names.sort();
    sounds.extend(names.into_iter().map(|name| Sound {
        id: format!("{SYSTEM_PREFIX}{name}"),
        label: name,
    }));
    sounds
}

/// A sound name that cannot leave the sounds folder.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_')
}

/// The file to play for `id`, if it names a sound the OS ships and the file is there.
pub fn resolve(id: &str, roots: &SoundRoots) -> Option<PathBuf> {
    let path = if id == SCREENSHOT {
        roots.screenshot.to_path_buf()
    } else {
        let name = id.strip_prefix(SYSTEM_PREFIX).filter(|n| is_plain_name(n))?;
        roots.system_dir.join(format!("{name}.aiff"))
    };
    path.is_file().then_some(path)
}

/// Play the sound `id` with `afplay`, without waiting for it. Unknown ids and failures are silent.
pub fn play(id: &str) {
    let Some(path) = resolve(id, &system_roots()) else {
        return;
    };
    if let Ok(mut child) = std::process::Command::new("/usr/bin/afplay").arg(path).spawn() {
        // Reap it off the caller's thread so it neither blocks a capture nor lingers as a zombie.
        let _ = std::thread::Builder::new()
            .name("afplay".into())
            .spawn(move || child.wait());
    }
}

/// What to do once a capture has ended.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedbackActions {
    pub notify: bool,
    /// The id of the sound to play.
    pub sound: Option<String>,
}

/// Nothing for a cancel; otherwise a notification unless the user chose sound only, and the success or
/// failure sound unless they chose notifications only. Finding no text counts as a failure.
pub fn feedback_actions(outcome: &CaptureOutcome, settings: &Settings) -> FeedbackActions {
    let sound = match outcome {
        CaptureOutcome::Cancelled => {
            return FeedbackActions {
                notify: false,
                sound: None,
            };
        }
        CaptureOutcome::Copied { .. } => &settings.success_sound,
        CaptureOutcome::NoText | CaptureOutcome::Failed { .. } => &settings.failure_sound,
    };
    FeedbackActions {
        notify: settings.feedback != Feedback::Sound,
        sound: if settings.feedback == Feedback::Notification {
            None
        } else {
            sound.clone()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots_in(dir: &Path) -> (PathBuf, PathBuf) {
        let system = dir.join("Sounds");
        std::fs::create_dir_all(&system).unwrap();
        for name in ["Glass", "Basso", "Tink"] {
            std::fs::write(system.join(format!("{name}.aiff")), b"FORM").unwrap();
        }
        std::fs::write(system.join("readme.txt"), b"not a sound").unwrap();
        let screenshot = dir.join("Screen Capture.aif");
        std::fs::write(&screenshot, b"FORM").unwrap();
        (screenshot, system)
    }

    fn copied() -> CaptureOutcome {
        CaptureOutcome::Copied {
            preview: "ཀ".into(),
            chars: 1,
        }
    }

    fn failed() -> CaptureOutcome {
        CaptureOutcome::Failed {
            message: "server died".into(),
        }
    }

    fn with(feedback: Feedback) -> Settings {
        Settings {
            feedback,
            success_sound: Some(SCREENSHOT.into()),
            failure_sound: Some("system:Basso".into()),
            ..Settings::default()
        }
    }

    #[test]
    fn should_resolve_screenshot_and_system_sounds_when_files_exist() {
        let dir = tempfile::tempdir().unwrap();
        let (screenshot, system) = roots_in(dir.path());
        let roots = SoundRoots {
            screenshot: &screenshot,
            system_dir: &system,
        };
        assert_eq!(resolve("screenshot", &roots), Some(screenshot.clone()));
        assert_eq!(resolve("system:Glass", &roots), Some(system.join("Glass.aiff")));
    }

    #[test]
    fn should_resolve_to_nothing_when_id_is_unknown_or_missing() {
        let dir = tempfile::tempdir().unwrap();
        let (screenshot, system) = roots_in(dir.path());
        let roots = SoundRoots {
            screenshot: &screenshot,
            system_dir: &system,
        };
        for id in [
            "",
            "none",
            "Glass",
            "system:",
            "system:Frog",
            "system:readme",
            "system:../Sounds/Glass",
            "system:/etc/hosts",
            "/System/Library/Sounds/Glass.aiff",
        ] {
            assert_eq!(resolve(id, &roots), None, "{id}");
        }
        let gone = SoundRoots {
            screenshot: &dir.path().join("missing.aif"),
            system_dir: &system,
        };
        assert_eq!(resolve("screenshot", &gone), None);
    }

    #[test]
    fn should_list_screenshot_first_then_system_sounds_by_name_when_listing() {
        let dir = tempfile::tempdir().unwrap();
        let (screenshot, system) = roots_in(dir.path());
        let roots = SoundRoots {
            screenshot: &screenshot,
            system_dir: &system,
        };
        let ids: Vec<(String, String)> = list_sounds(&roots, "Screenshot")
            .into_iter()
            .map(|s| (s.id, s.label))
            .collect();
        let expected: Vec<(String, String)> = [
            ("screenshot", "Screenshot"),
            ("system:Basso", "Basso"),
            ("system:Glass", "Glass"),
            ("system:Tink", "Tink"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        assert_eq!(ids, expected);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn should_list_every_default_sound_when_running_on_macos() {
        let ids: Vec<String> = list_sounds(&system_roots(), "Screenshot")
            .into_iter()
            .map(|s| s.id)
            .collect();
        let defaults = Settings::default();
        for id in [defaults.success_sound.unwrap(), defaults.failure_sound.unwrap()] {
            assert!(ids.contains(&id), "{id} not in {ids:?}");
            assert!(resolve(&id, &system_roots()).is_some(), "{id}");
        }
    }

    #[test]
    fn should_do_nothing_when_capture_cancelled() {
        for f in [Feedback::Notification, Feedback::Sound, Feedback::Both] {
            assert_eq!(
                feedback_actions(&CaptureOutcome::Cancelled, &with(f)),
                FeedbackActions {
                    notify: false,
                    sound: None
                },
                "{f:?}"
            );
        }
    }

    #[test]
    fn should_notify_and_play_success_sound_when_text_copied_with_both() {
        assert_eq!(
            feedback_actions(&copied(), &with(Feedback::Both)),
            FeedbackActions {
                notify: true,
                sound: Some(SCREENSHOT.into())
            }
        );
    }

    #[test]
    fn should_play_failure_sound_when_capture_failed_or_found_no_text() {
        for outcome in [failed(), CaptureOutcome::NoText] {
            assert_eq!(
                feedback_actions(&outcome, &with(Feedback::Both)),
                FeedbackActions {
                    notify: true,
                    sound: Some("system:Basso".into())
                },
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn should_only_notify_when_feedback_is_notification() {
        for outcome in [copied(), failed(), CaptureOutcome::NoText] {
            assert_eq!(
                feedback_actions(&outcome, &with(Feedback::Notification)),
                FeedbackActions {
                    notify: true,
                    sound: None
                },
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn should_play_without_notifying_when_feedback_is_sound() {
        let s = with(Feedback::Sound);
        assert_eq!(
            feedback_actions(&copied(), &s),
            FeedbackActions {
                notify: false,
                sound: Some(SCREENSHOT.into())
            }
        );
        assert_eq!(
            feedback_actions(&failed(), &s),
            FeedbackActions {
                notify: false,
                sound: Some("system:Basso".into())
            }
        );
    }

    #[test]
    fn should_stay_silent_when_chosen_sound_is_none() {
        let s = Settings {
            success_sound: None,
            failure_sound: None,
            ..with(Feedback::Both)
        };
        for outcome in [copied(), failed(), CaptureOutcome::NoText] {
            assert_eq!(feedback_actions(&outcome, &s).sound, None, "{outcome:?}");
        }
    }
}
