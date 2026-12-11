//! Commands the windows call, and the events they listen to.

use std::sync::Arc;

use ocr_core::engine::ModelFiles;
use ocr_core::models::{active_model, models_root, resolve_model_dir};
use ocr_core::supervisor::Supervisor;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::GlobalShortcutExt;

use crate::app::{AppState, idle_timeout};
use crate::capture::{has_screen_recording, request_screen_recording};
use crate::download::{Downloads, State as DownloadState, manifest_url};
use crate::settings::{self, IDLE_CHOICES, Settings};
use crate::tray::TrayItems;

/// Refuse values the settings window never offers.
fn validate(s: &Settings) -> Result<(), String> {
    if !IDLE_CHOICES.contains(&s.idle_minutes) {
        return Err(format!("unsupported idle timeout: {:?}", s.idle_minutes));
    }
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Settings {
    state.settings().clone()
}

/// Apply and persist new settings. A shortcut that cannot be registered is an error and leaves the
/// old one (and every other setting) untouched.
#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Result<(), String> {
    validate(&settings)?;
    let old = state.settings().clone();

    let shortcut_changed = settings.shortcut != old.shortcut;
    if shortcut_changed {
        app.global_shortcut()
            .register(settings.shortcut.as_str())
            .map_err(|e| format!("{}: {e}", settings.shortcut))?;
    }
    let undo_shortcut = |app: &AppHandle| {
        if shortcut_changed {
            let _ = app.global_shortcut().unregister(settings.shortcut.as_str());
        }
    };

    if settings.start_at_login != old.start_at_login {
        let launch = app.autolaunch();
        let result = if settings.start_at_login {
            launch.enable()
        } else {
            launch.disable()
        };
        if let Err(e) = result {
            undo_shortcut(&app);
            return Err(e.to_string());
        }
    }
    if shortcut_changed {
        // The old one may never have registered (taken by another app at launch): nothing to undo then.
        let _ = app.global_shortcut().unregister(old.shortcut.as_str());
    }

    app.state::<Supervisor>()
        .set_idle_timeout(idle_timeout(settings.idle_minutes));
    if let Some(items) = app.try_state::<TrayItems>() {
        items.sync(&settings);
    }
    *state.settings() = settings.clone();
    settings::save(&state.path, &settings).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct ModelStatus {
    /// `None` for a model placed by hand in the models folder.
    pub version: Option<String>,
    pub bytes: u64,
    pub path: String,
}

#[tauri::command]
pub fn model_status() -> ModelStatus {
    let root = models_root();
    let dir = resolve_model_dir(&root);
    let bytes = ModelFiles::from_dir(&dir)
        .map(|m| {
            [m.text, m.mmproj]
                .iter()
                .filter_map(|p| std::fs::metadata(p).ok())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0);
    ModelStatus {
        version: active_model(&root).map(|(v, _)| v),
        bytes,
        path: dir.display().to_string(),
    }
}

/// The URL in `tauri.conf.json` (`plugins.distribution.modelManifestUrl`), when set.
fn config_manifest_url(app: &AppHandle) -> String {
    app.config()
        .plugins
        .0
        .get("distribution")
        .and_then(|d| d.get("modelManifestUrl"))
        .and_then(|u| u.as_str())
        .unwrap_or(ocr_core::models::DEFAULT_MANIFEST_URL)
        .to_string()
}

#[tauri::command]
pub fn start_download(app: AppHandle, state: State<AppState>, downloads: State<Arc<Downloads>>) -> Result<(), String> {
    let url = manifest_url(
        &state.settings(),
        std::env::var("TSO_MODEL_MANIFEST_URL").ok(),
        &config_manifest_url(&app),
    );
    let handle = app.clone();
    downloads.start(models_root(), url, move |progress| {
        if progress.state == DownloadState::Done {
            // The next capture must start the new model, not keep the old one loaded.
            handle.state::<Supervisor>().stop();
        }
        let _ = handle.emit("download-progress", progress);
    })
}

#[tauri::command]
pub fn pause_download(downloads: State<Arc<Downloads>>) {
    downloads.pause();
}

#[tauri::command]
pub fn screen_recording_status() -> bool {
    has_screen_recording()
}

/// Register the app in the Screen Recording list, then open that pane of System Settings.
#[tauri::command]
pub fn open_screen_recording_settings() -> Result<(), String> {
    if !has_screen_recording() {
        request_screen_recording();
    }
    std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[derive(Serialize)]
pub struct Licences {
    pub llama: &'static str,
    pub model: &'static str,
}

/// The licence texts shown in the about window.
#[tauri::command]
pub fn licences() -> Licences {
    Licences {
        llama: include_str!("../licenses/llama.cpp-MIT.txt"),
        model: include_str!("../licenses/yigdzin-model-Apache-2.0.txt"),
    }
}

/// Open the project page in the default browser. The URL is fixed here: the window passes none.
#[tauri::command]
pub fn open_repository() -> Result<(), String> {
    std::process::Command::new("open")
        .arg("https://github.com/jerefrer/tibetan-screen-ocr")
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The UI strings (`ui/locales/en.json`).
#[tauri::command]
pub fn locale() -> serde_json::Value {
    crate::locale::all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_reject_unknown_idle_value_when_saving() {
        let mut s = Settings {
            idle_minutes: Some(7),
            ..Settings::default()
        };
        assert!(validate(&s).is_err());
        s.idle_minutes = Some(0);
        assert!(validate(&s).is_err());
        for choice in IDLE_CHOICES {
            s.idle_minutes = choice;
            assert!(validate(&s).is_ok(), "{choice:?}");
        }
    }
}
