//! User settings, stored as JSON in the app config folder.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// How a finished capture is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Feedback {
    Notification,
    Sound,
    #[default]
    Both,
}

/// The windows' colours: the system's, or always the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Where the app shows on a Mac. Windows and Linux ignore it: they only have the tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppIcon {
    #[default]
    Both,
    Dock,
    MenuBar,
}

impl AppIcon {
    /// Up to 0.4.1 the app was in the menu bar only; a file from then has no such field, and stays there.
    fn before_0_5() -> AppIcon {
        AppIcon::MenuBar
    }
}

/// Where the welcome guide stands: the step it shows again after a restart. Its last page is not a step to
/// come back to, so it has no value here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuideStep {
    Welcome,
    Model,
    Permission,
    Try,
    /// Only on a Mac, where notifications have to be allowed.
    Notify,
}

/// The capture shortcut of a new install. On a Mac ⌃, ⌥ and ⌘ sit side by side. On a PC the key between
/// Ctrl and Alt is the Windows key, whose combinations belong to the system, so Shift takes its place.
pub const DEFAULT_SHORTCUT: &str = if cfg!(target_os = "macos") {
    "Command+Control+Alt+T"
} else {
    "Control+Alt+Shift+T"
};

/// The default up to 0.4.1, kept for the installs that never changed it.
const SHORTCUT_BEFORE_0_5: &str = "CommandOrControl+Alt+Shift+T";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub shortcut: String,
    /// Minutes of inactivity before the engine stops; `None` keeps it loaded.
    pub idle_minutes: Option<u32>,
    pub wylie: bool,
    pub join_lines: bool,
    pub start_at_login: bool,
    pub check_updates: bool,
    /// Install a downloaded update by restarting while the app is idle, instead of asking.
    pub auto_install: bool,
    pub model_manifest_url: Option<String>,
    pub feedback: Feedback,
    /// Sound ids (see `feedback`); `None` is silent.
    pub success_sound: Option<String>,
    pub failure_sound: Option<String>,
    pub theme: Theme,
    #[serde(default = "AppIcon::before_0_5")]
    pub app_icon: AppIcon,
    /// `None` once the welcome guide is over. A file from before the guide has no such field, and its owner
    /// needs no introduction: missing means `None`, unlike in a new install's defaults.
    #[serde(default)]
    pub guide_step: Option<GuideStep>,
    /// macOS shows its own Screen Recording question once: after that, only System Settings can change the answer.
    pub screen_recording_asked: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            shortcut: DEFAULT_SHORTCUT.into(),
            idle_minutes: Some(10),
            wylie: false,
            join_lines: false,
            start_at_login: false,
            check_updates: true,
            auto_install: true,
            model_manifest_url: None,
            feedback: Feedback::default(),
            success_sound: Some(crate::feedback::DEFAULT_SUCCESS.into()),
            failure_sound: Some(crate::feedback::DEFAULT_FAILURE.into()),
            theme: Theme::default(),
            app_icon: AppIcon::default(),
            guide_step: Some(GuideStep::Welcome),
            screen_recording_asked: false,
        }
    }
}

impl Settings {
    /// Updates install on their own only when the automatic checks that find them are on as well.
    pub fn installs_updates_automatically(&self) -> bool {
        self.check_updates && self.auto_install
    }

    /// These settings without the sound `id`: an event that used it falls back to its default sound.
    pub fn without_sound(&self, id: &str) -> Settings {
        let defaults = Settings::default();
        let mut s = self.clone();
        if s.success_sound.as_deref() == Some(id) {
            s.success_sound = defaults.success_sound;
        }
        if s.failure_sound.as_deref() == Some(id) {
            s.failure_sound = defaults.failure_sound;
        }
        s
    }
}

/// Idle timeout choices offered in the settings window; anything else in a file is not trusted.
pub const IDLE_CHOICES: [Option<u32>; 5] = [Some(1), Some(5), Some(10), Some(30), None];

/// Missing or corrupt file gives the defaults; a corrupt file is kept as `<name>.bad`.
pub fn load(path: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Settings::default();
    };
    let mut s: Settings = serde_json::from_str(&text).unwrap_or_else(|_| {
        let mut bad = path.as_os_str().to_owned();
        bad.push(".bad");
        let _ = std::fs::rename(path, bad);
        Settings::default()
    });
    if !IDLE_CHOICES.contains(&s.idle_minutes) {
        s.idle_minutes = Settings::default().idle_minutes;
    }
    s
}

/// [`load`] at launch. No file beside an installed model is an app from before 0.5 whose settings were never
/// touched: it keeps the shortcut and the place its user knows, and is not shown the guide.
pub fn load_at_launch(path: &Path, model_present: bool) -> Settings {
    if model_present && !path.exists() {
        return Settings {
            shortcut: SHORTCUT_BEFORE_0_5.into(),
            app_icon: AppIcon::before_0_5(),
            guide_step: None,
            ..Settings::default()
        };
    }
    load(path)
}

/// Write through a temp file and a rename, so a crash never leaves half a file.
pub fn save(path: &Path, s: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let json = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_fall_back_to_default_sounds_when_the_sound_in_use_is_removed() {
        let s = Settings {
            success_sound: Some("custom:ding.wav".into()),
            failure_sound: Some("custom:ding.wav".into()),
            ..Settings::default()
        };
        let after = s.without_sound("custom:ding.wav");
        assert_eq!(after.success_sound, Settings::default().success_sound);
        assert_eq!(after.failure_sound, Settings::default().failure_sound);
    }

    #[test]
    fn should_keep_other_sounds_when_an_unused_sound_is_removed() {
        let s = Settings {
            success_sound: Some("custom:ding.wav".into()),
            failure_sound: None,
            ..Settings::default()
        };
        assert_eq!(s.without_sound("custom:other.wav"), s);
    }

    #[test]
    fn should_return_defaults_when_file_missing() {
        let dir = tempfile::tempdir().unwrap();
        let s = load(&dir.path().join("settings.json"));
        assert_eq!(s, Settings::default());
        assert_eq!(s.shortcut, DEFAULT_SHORTCUT);
        assert_eq!(s.theme, Theme::System);
        assert_eq!(s.guide_step, Some(GuideStep::Welcome));
        assert_eq!(s.idle_minutes, Some(10));
        assert!(s.check_updates);
        assert!(s.auto_install);
    }

    #[test]
    fn should_install_updates_automatically_only_when_checks_are_on_too() {
        let on = |check_updates, auto_install| Settings {
            check_updates,
            auto_install,
            ..Settings::default()
        };
        assert!(on(true, true).installs_updates_automatically());
        assert!(!on(false, true).installs_updates_automatically());
        assert!(!on(true, false).installs_updates_automatically());
    }

    #[test]
    fn should_fall_back_to_defaults_when_settings_file_is_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load(&path), Settings::default());
        assert!(dir.path().join("settings.json.bad").is_file());
        assert!(!path.exists());
    }

    #[test]
    fn should_keep_known_fields_when_file_has_unknown_or_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"wylie": true, "idle_minutes": null, "future_field": 3}"#).unwrap();
        let s = load(&path);
        assert!(s.wylie);
        assert_eq!(s.idle_minutes, None);
        assert_eq!(s.shortcut, Settings::default().shortcut);
    }

    #[test]
    fn should_fall_back_to_default_idle_when_file_has_unknown_idle_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"idle_minutes": 0, "wylie": true}"#).unwrap();
        let s = load(&path);
        assert_eq!(s.idle_minutes, Some(10));
        assert!(s.wylie);
    }

    #[test]
    fn should_use_feedback_defaults_when_file_predates_feedback_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"shortcut": "Alt+X", "idle_minutes": 5, "wylie": false, "join_lines": false,
                "start_at_login": false, "check_updates": true, "model_manifest_url": null}"#,
        )
        .unwrap();
        let s = load(&path);
        assert_eq!(s.shortcut, "Alt+X");
        assert_eq!(s.feedback, Feedback::Both);
        assert_eq!(s.success_sound.as_deref(), Some("app:drop4"));
        assert_eq!(s.failure_sound.as_deref(), Some("app:buzz"));
        assert!(s.auto_install);
    }

    #[test]
    fn should_skip_the_guide_when_the_file_predates_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"shortcut": "CommandOrControl+Alt+Shift+T"}"#).unwrap();
        let s = load_at_launch(&path, true);
        assert_eq!(s.guide_step, None);
        assert_eq!(s.shortcut, "CommandOrControl+Alt+Shift+T");
        assert_eq!(s.theme, Theme::System);
        assert_eq!(s.app_icon, AppIcon::MenuBar);
    }

    #[test]
    fn should_keep_the_old_shortcut_when_an_older_app_never_saved_settings() {
        let dir = tempfile::tempdir().unwrap();
        let s = load_at_launch(&dir.path().join("settings.json"), true);
        assert_eq!(s.shortcut, "CommandOrControl+Alt+Shift+T");
        assert_eq!(s.guide_step, None);
        assert_eq!(s.app_icon, AppIcon::MenuBar);
    }

    #[test]
    fn should_start_the_guide_when_nothing_is_installed_yet() {
        let dir = tempfile::tempdir().unwrap();
        let s = load_at_launch(&dir.path().join("settings.json"), false);
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn should_resume_the_guide_when_the_app_restarts_during_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = Settings {
            guide_step: Some(GuideStep::Permission),
            ..Settings::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(load_at_launch(&path, true).guide_step, Some(GuideStep::Permission));
    }

    #[test]
    fn should_store_feedback_in_lowercase_when_saved() {
        let s = Settings {
            feedback: Feedback::Sound,
            success_sound: None,
            ..Settings::default()
        };
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["feedback"], "sound");
        assert!(json["success_sound"].is_null());
    }

    #[test]
    fn should_round_trip_when_saved_and_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("settings.json");
        let s = Settings {
            shortcut: "Alt+X".into(),
            idle_minutes: None,
            wylie: true,
            join_lines: true,
            start_at_login: true,
            check_updates: false,
            auto_install: true,
            model_manifest_url: Some("https://example.org/m.json".into()),
            feedback: Feedback::Notification,
            success_sound: Some("system:Glass".into()),
            failure_sound: None,
            theme: Theme::Dark,
            app_icon: AppIcon::Dock,
            guide_step: None,
            screen_recording_asked: true,
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
    }
}
