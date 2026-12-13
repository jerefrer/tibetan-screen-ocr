//! What the user hears and sees after a capture: a notification, a sound, or both.
//!
//! Sounds are referenced by a stable id (`"app:drop4"`, `"custom:My ding.m4a"`, `"screenshot"`,
//! `"system:Glass"`) and resolved to a file the app, the user or the OS provides only when played. An
//! unknown or missing sound is silence, never an error.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Serialize;

use crate::custom_sounds::{self, CUSTOM_PREFIX};
use crate::flow::CaptureOutcome;
use crate::settings::{Feedback, Settings};

/// The prefix of a sound the app ships, followed by its name.
const APP_PREFIX: &str = "app:";
/// The sounds the app ships (`src-tauri/sounds/<name>.wav`, CC0) and the locale key of their labels.
const APP_SOUNDS: [(&str, &str); 7] = [
    ("drop1", "sound.drop1"),
    ("drop2", "sound.drop2"),
    ("drop3", "sound.drop3"),
    ("drop4", "sound.drop4"),
    ("buzz", "sound.buzz"),
    ("balloon", "sound.balloon"),
    ("deny", "sound.deny"),
];
/// The default success sound.
pub const DEFAULT_SUCCESS: &str = "app:drop4";
/// The default failure sound.
pub const DEFAULT_FAILURE: &str = "app:buzz";
/// The id of macOS's own screenshot sound.
pub const SCREENSHOT: &str = "screenshot";
/// The prefix of a sound from the OS's sounds folder, followed by its name without extension.
const SYSTEM_PREFIX: &str = "system:";
#[cfg(target_os = "macos")]
const SCREENSHOT_PATH: &str =
    "/System/Library/Components/CoreAudio.component/Contents/SharedSupport/SystemSounds/system/Screen Capture.aif";
#[cfg(target_os = "macos")]
const SYSTEM_SOUNDS_DIR: &str = "/System/Library/Sounds";
#[cfg(target_os = "macos")]
const SYSTEM_EXTENSION: &str = "aiff";
// Windows has no screenshot sound file: the id resolves to nothing there.
#[cfg(windows)]
const SCREENSHOT_PATH: &str = "";
#[cfg(windows)]
const SYSTEM_SOUNDS_DIR: &str = r"C:\Windows\Media";
#[cfg(windows)]
const SYSTEM_EXTENSION: &str = "wav";
// Linux: the freedesktop sound theme, which ships Ogg Vorbis files.
#[cfg(target_os = "linux")]
const SCREENSHOT_PATH: &str = "/usr/share/sounds/freedesktop/stereo/camera-shutter.oga";
#[cfg(target_os = "linux")]
const SYSTEM_SOUNDS_DIR: &str = "/usr/share/sounds/freedesktop/stereo";
#[cfg(target_os = "linux")]
const SYSTEM_EXTENSION: &str = "oga";

/// The folder of the app's own sounds, inside the bundle's resources; set once at startup.
static APP_SOUNDS_DIR: OnceLock<PathBuf> = OnceLock::new();

/// The folder of the user's own sounds, in the app's data folder; set once at startup.
static CUSTOM_SOUNDS_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Record where the bundle keeps the app's sounds. Until then, app sounds resolve to nothing.
pub fn set_app_sounds_dir(dir: PathBuf) {
    let _ = APP_SOUNDS_DIR.set(dir);
}

/// Record where the user's own sounds are kept. Until then, custom sounds resolve to nothing.
pub fn set_custom_sounds_dir(dir: PathBuf) {
    let _ = CUSTOM_SOUNDS_DIR.set(dir);
}

/// The folder of the user's own sounds; empty before startup has set it.
pub fn custom_sounds_dir() -> &'static Path {
    CUSTOM_SOUNDS_DIR.get().map_or(Path::new(""), PathBuf::as_path)
}

/// Where the sounds live; tests point these at a temporary folder.
pub struct SoundRoots<'a> {
    pub app_dir: &'a Path,
    pub custom_dir: &'a Path,
    pub screenshot: &'a Path,
    pub system_dir: &'a Path,
}

/// The folders of this app, of this user and of a real Mac.
pub fn installed_roots() -> SoundRoots<'static> {
    SoundRoots {
        app_dir: APP_SOUNDS_DIR.get().map_or(Path::new(""), PathBuf::as_path),
        custom_dir: custom_sounds_dir(),
        screenshot: Path::new(SCREENSHOT_PATH),
        system_dir: Path::new(SYSTEM_SOUNDS_DIR),
    }
}

/// Where a sound comes from; the settings window groups by it and lets the user remove `Custom` ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SoundKind {
    App,
    Custom,
    System,
}

/// One choice of the sound lists.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sound {
    pub id: String,
    pub label: String,
    pub kind: SoundKind,
}

/// The entry for a custom sound file name.
pub fn custom_sound(file: &str) -> Sound {
    Sound {
        id: format!("{CUSTOM_PREFIX}{file}"),
        label: custom_sounds::label_of(file).to_string(),
        kind: SoundKind::Custom,
    }
}

/// The sounds that exist: the app's own, the user's own, the screenshot sound, then every sound file of the
/// system folder by name. `label` turns a locale key into the text shown.
pub fn list_sounds(roots: &SoundRoots, label: &dyn Fn(&str) -> String) -> Vec<Sound> {
    let mut sounds: Vec<Sound> = APP_SOUNDS
        .iter()
        .filter(|(name, _)| app_sound_path(roots, name).is_file())
        .map(|(name, key)| Sound {
            id: format!("{APP_PREFIX}{name}"),
            label: label(key),
            kind: SoundKind::App,
        })
        .collect();
    sounds.extend(custom_sounds::list(roots.custom_dir).iter().map(|f| custom_sound(f)));
    if roots.screenshot.is_file() {
        sounds.push(Sound {
            id: SCREENSHOT.into(),
            label: label("sound.screenshot"),
            kind: SoundKind::System,
        });
    }
    let mut names: Vec<String> = std::fs::read_dir(roots.system_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let is_sound = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(SYSTEM_EXTENSION));
            let name = path.file_stem()?.to_str()?.to_owned();
            (is_sound && is_plain_name(&name)).then_some(name)
        })
        .collect();
    names.sort();
    sounds.extend(names.into_iter().map(|name| Sound {
        id: format!("{SYSTEM_PREFIX}{name}"),
        label: name,
        kind: SoundKind::System,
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

fn app_sound_path(roots: &SoundRoots, name: &str) -> PathBuf {
    roots.app_dir.join(format!("{name}.wav"))
}

/// The file to play for `id`, if it names a sound the app or the OS ships and the file is there.
pub fn resolve(id: &str, roots: &SoundRoots) -> Option<PathBuf> {
    let path = if id == SCREENSHOT {
        roots.screenshot.to_path_buf()
    } else if let Some(name) = id.strip_prefix(APP_PREFIX) {
        let (name, _) = APP_SOUNDS.iter().find(|(known, _)| *known == name)?;
        app_sound_path(roots, name)
    } else if id.starts_with(CUSTOM_PREFIX) {
        custom_sounds::path_for(roots.custom_dir, id)?
    } else {
        let name = id.strip_prefix(SYSTEM_PREFIX).filter(|n| is_plain_name(n))?;
        roots.system_dir.join(format!("{name}.{SYSTEM_EXTENSION}"))
    };
    path.is_file().then_some(path)
}

/// Play the sound `id` without waiting for it. Unknown ids and failures are silent.
pub fn play(id: &str) {
    let Some(path) = resolve(id, &installed_roots()) else {
        return;
    };
    play_file(&path);
}

/// macOS: `afplay`, which plays every format the sound lists offer.
#[cfg(target_os = "macos")]
fn play_file(path: &Path) {
    if let Ok(mut child) = std::process::Command::new("/usr/bin/afplay").arg(path).spawn() {
        // Reap it off the caller's thread so it neither blocks a capture nor lingers as a zombie.
        let _ = std::thread::Builder::new()
            .name("afplay".into())
            .spawn(move || child.wait());
    }
}

/// Windows: `PlaySound`, which plays WAV files (the only format offered there) in the background.
#[cfg(windows)]
fn play_file(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: a NUL-terminated path; with SND_ASYNC the system copies what it needs before returning.
    unsafe {
        PlaySoundW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// The players Linux desktops ship, in order of preference: `pw-play` (PipeWire), `paplay` (PulseAudio),
/// then `aplay` (ALSA, WAV only).
#[cfg(target_os = "linux")]
const PLAYERS: [&str; 3] = ["pw-play", "paplay", "aplay"];

/// The first of `PLAYERS` that `installed` reports.
#[cfg(target_os = "linux")]
pub(crate) fn player(installed: impl Fn(&str) -> bool) -> Option<&'static str> {
    PLAYERS.into_iter().find(|p| installed(p))
}

/// Whether `player` can play the file: `aplay` reads WAV only, the others read Ogg too.
#[cfg(target_os = "linux")]
fn playable_by(player: &str, path: &Path) -> bool {
    player != "aplay" || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

/// Whether `program` is an executable on `PATH`.
#[cfg(target_os = "linux")]
fn on_path(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            dir.join(program)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    })
}

/// Linux: the first installed of `pw-play`, `paplay` and `aplay`. No player, or one that cannot read the
/// file, is silence, as an unknown sound is.
#[cfg(target_os = "linux")]
fn play_file(path: &Path) {
    let Some(program) = player(on_path) else {
        return;
    };
    if !playable_by(program, path) {
        return;
    }
    if let Ok(mut child) = std::process::Command::new(program).arg(path).spawn() {
        // Reap it off the caller's thread so it neither blocks a capture nor lingers as a zombie.
        let _ = std::thread::Builder::new()
            .name(program.into())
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

    fn roots_in(dir: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let app = dir.join("app");
        std::fs::create_dir_all(&app).unwrap();
        for (name, _) in APP_SOUNDS {
            std::fs::write(app.join(format!("{name}.wav")), b"RIFF").unwrap();
        }
        let system = dir.join("Sounds");
        std::fs::create_dir_all(&system).unwrap();
        for name in ["Glass", "Basso", "Tink"] {
            std::fs::write(system.join(format!("{name}.{SYSTEM_EXTENSION}")), b"FORM").unwrap();
        }
        std::fs::write(system.join("readme.txt"), b"not a sound").unwrap();
        let screenshot = dir.join("Screen Capture.aif");
        std::fs::write(&screenshot, b"FORM").unwrap();
        let custom = dir.join("custom");
        std::fs::create_dir_all(&custom).unwrap();
        for file in ["my ding.m4a", "Alarm.wav"] {
            std::fs::write(custom.join(file), b"RIFF").unwrap();
        }
        (app, custom, screenshot, system)
    }

    fn label(key: &str) -> String {
        format!("<{key}>")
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
            success_sound: Some(DEFAULT_SUCCESS.into()),
            failure_sound: Some(DEFAULT_FAILURE.into()),
            ..Settings::default()
        }
    }

    #[test]
    fn should_resolve_app_screenshot_and_system_sounds_when_files_exist() {
        let dir = tempfile::tempdir().unwrap();
        let (app, custom, screenshot, system) = roots_in(dir.path());
        let roots = SoundRoots {
            app_dir: &app,
            custom_dir: &custom,
            screenshot: &screenshot,
            system_dir: &system,
        };
        assert_eq!(resolve("screenshot", &roots), Some(screenshot.clone()));
        assert_eq!(
            resolve("system:Glass", &roots),
            Some(system.join(format!("Glass.{SYSTEM_EXTENSION}")))
        );
        assert_eq!(resolve("app:drop4", &roots), Some(app.join("drop4.wav")));
        assert_eq!(resolve("app:buzz", &roots), Some(app.join("buzz.wav")));
        assert_eq!(resolve("custom:my ding.m4a", &roots), Some(custom.join("my ding.m4a")));
    }

    #[test]
    fn should_resolve_to_nothing_when_id_is_unknown_or_missing() {
        let dir = tempfile::tempdir().unwrap();
        let (app, custom, screenshot, system) = roots_in(dir.path());
        let roots = SoundRoots {
            app_dir: &app,
            custom_dir: &custom,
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
            "app:",
            "app:Glass",
            "app:../Sounds/Glass",
            "drop4",
            "app:pop",
            "custom:gone.wav",
            "custom:../Sounds/Glass.aiff",
            "custom:my ding",
        ] {
            assert_eq!(resolve(id, &roots), None, "{id}");
        }
        let gone = SoundRoots {
            app_dir: &dir.path().join("missing"),
            custom_dir: &dir.path().join("missing"),
            screenshot: &dir.path().join("missing.aif"),
            system_dir: &system,
        };
        assert_eq!(resolve("screenshot", &gone), None);
        assert_eq!(resolve("app:drop4", &gone), None);
    }

    #[test]
    fn should_list_app_then_custom_then_screenshot_then_system_sounds_when_listing() {
        let dir = tempfile::tempdir().unwrap();
        let (app, custom, screenshot, system) = roots_in(dir.path());
        let roots = SoundRoots {
            app_dir: &app,
            custom_dir: &custom,
            screenshot: &screenshot,
            system_dir: &system,
        };
        let ids: Vec<(String, String, SoundKind)> = list_sounds(&roots, &label)
            .into_iter()
            .map(|s| (s.id, s.label, s.kind))
            .collect();
        let expected: Vec<(String, String, SoundKind)> = [
            ("app:drop1", "<sound.drop1>", SoundKind::App),
            ("app:drop2", "<sound.drop2>", SoundKind::App),
            ("app:drop3", "<sound.drop3>", SoundKind::App),
            ("app:drop4", "<sound.drop4>", SoundKind::App),
            ("app:buzz", "<sound.buzz>", SoundKind::App),
            ("app:balloon", "<sound.balloon>", SoundKind::App),
            ("app:deny", "<sound.deny>", SoundKind::App),
            ("custom:Alarm.wav", "Alarm", SoundKind::Custom),
            ("custom:my ding.m4a", "my ding", SoundKind::Custom),
            ("screenshot", "<sound.screenshot>", SoundKind::System),
            ("system:Basso", "Basso", SoundKind::System),
            ("system:Glass", "Glass", SoundKind::System),
            ("system:Tink", "Tink", SoundKind::System),
        ]
        .iter()
        .map(|(a, b, k)| (a.to_string(), b.to_string(), *k))
        .collect();
        assert_eq!(ids, expected);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn should_list_every_default_sound_when_app_sounds_are_bundled() {
        let app_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("sounds");
        let roots = SoundRoots {
            app_dir: &app_dir,
            ..installed_roots()
        };
        let ids: Vec<String> = list_sounds(&roots, &label).into_iter().map(|s| s.id).collect();
        let defaults = Settings::default();
        for id in [defaults.success_sound.unwrap(), defaults.failure_sound.unwrap()] {
            assert!(ids.contains(&id), "{id} not in {ids:?}");
            assert!(resolve(&id, &roots).is_some(), "{id}");
        }
    }

    #[test]
    fn should_default_to_the_app_drop4_and_buzz_sounds() {
        let defaults = Settings::default();
        assert_eq!(
            (defaults.success_sound.as_deref(), defaults.failure_sound.as_deref()),
            (Some(DEFAULT_SUCCESS), Some(DEFAULT_FAILURE))
        );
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
                sound: Some(DEFAULT_SUCCESS.into())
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
                    sound: Some(DEFAULT_FAILURE.into())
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
                sound: Some(DEFAULT_SUCCESS.into())
            }
        );
        assert_eq!(
            feedback_actions(&failed(), &s),
            FeedbackActions {
                notify: false,
                sound: Some(DEFAULT_FAILURE.into())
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

    #[cfg(target_os = "linux")]
    #[test]
    fn should_prefer_pipewire_when_every_player_is_installed() {
        assert_eq!(player(|_| true), Some("pw-play"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn should_fall_back_to_paplay_when_pipewire_is_missing() {
        assert_eq!(player(|p| p != "pw-play"), Some("paplay"));
        assert_eq!(player(|p| p == "aplay"), Some("aplay"));
        assert_eq!(player(|_| false), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn should_list_freedesktop_sounds_when_the_theme_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["bell.oga", "complete.oga", "notes.txt"] {
            std::fs::write(dir.path().join(file), b"OggS").unwrap();
        }
        let nothing = dir.path().join("missing");
        let roots = SoundRoots {
            app_dir: &nothing,
            custom_dir: &nothing,
            screenshot: &nothing,
            system_dir: dir.path(),
        };
        let ids: Vec<String> = list_sounds(&roots, &label).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["system:bell", "system:complete"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn should_skip_ogg_sounds_when_aplay_is_the_only_player() {
        assert!(!playable_by("aplay", Path::new("bell.oga")));
        assert!(playable_by("aplay", Path::new("drop4.wav")));
        assert!(playable_by("paplay", Path::new("bell.oga")));
    }
}
