//! Commands the windows call, and the events they listen to.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ocr_core::cli::log_path;
use ocr_core::engine::ModelFiles;
use ocr_core::models::{active_model, delete_downloaded, models_root, resolve_model_dir};
use ocr_core::supervisor::{EngineState, Supervisor};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use crate::app::{AppState, CaptureGuard, ask_for_screen_recording, idle_timeout};
use crate::applog;
use crate::capture::has_screen_recording;
use crate::custom_sounds::{self, ImportError};
use crate::download::{Downloads, Progress, State as DownloadState, manifest_url};
use crate::feedback::{self, Sound};
use crate::guide;
use crate::locale::{t, t_with};
use crate::settings::{self, GuideStep, IDLE_CHOICES, Settings};
use crate::tray;
use crate::updates;
use crate::windows::{self, Window};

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

/// Whether two accelerator strings name the same key combination (`CommandOrControl` versus `Command`,
/// case, modifier order). Strings that do not parse are compared as text.
fn same_shortcut(a: &str, b: &str) -> bool {
    match (a.parse::<Shortcut>(), b.parse::<Shortcut>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Apply and persist new settings. Order: validate, register the new shortcut (the old one stays live),
/// autostart, write the file, and only then commit the in-memory state and drop the old shortcut. Any
/// failure on the way undoes what was done and leaves the old settings in force.
#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Result<(), String> {
    let changed = applog::changed_settings(&state.settings(), &settings).join(", ");
    let result = apply_settings(&app, &state, settings);
    match &result {
        Ok(()) => {
            applog::log(&format!("settings: saved ({changed})"));
            // The update window shows "install updates automatically" too.
            let _ = app.emit("settings-changed", &*state.settings());
        }
        Err(e) => applog::log(&format!("settings: could not save ({changed}): {e}")),
    }
    result
}

fn apply_settings(app: &AppHandle, state: &State<AppState>, mut settings: Settings) -> Result<(), String> {
    validate(&settings)?;
    let old = state.settings().clone();
    // The app keeps these two itself: a settings window opened earlier holds old ones.
    settings.guide_step = old.guide_step;
    settings.screen_recording_asked = old.screen_recording_asked;

    // Only the in-app recorder changes the keys; under Wayland the desktop owns them.
    let shortcut_changed = shortcut_support() == "app" && !same_shortcut(&settings.shortcut, &old.shortcut);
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

    let autostart_changed = settings.start_at_login != old.start_at_login;
    let set_autostart = |app: &AppHandle, on: bool| {
        let launch = app.autolaunch();
        if on { launch.enable() } else { launch.disable() }
    };
    if autostart_changed && let Err(e) = set_autostart(app, settings.start_at_login) {
        undo_shortcut(app);
        return Err(e.to_string());
    }

    if let Err(e) = settings::save(&state.path, &settings) {
        undo_shortcut(app);
        if autostart_changed {
            let _ = set_autostart(app, old.start_at_login);
        }
        return Err(e.to_string());
    }

    if shortcut_changed {
        // The old one may never have registered (taken by another app at launch): nothing to undo then.
        let _ = app.global_shortcut().unregister(old.shortcut.as_str());
    }
    app.state::<Supervisor>()
        .set_idle_timeout(idle_timeout(settings.idle_minutes));
    if shortcut_changed {
        tray::show_shortcut(app, &settings.shortcut);
    }
    if settings.theme != old.theme {
        windows::apply_theme(app, settings.theme);
    }
    #[cfg(target_os = "macos")]
    if settings.app_icon != old.app_icon {
        crate::presence::apply(app, settings.app_icon);
        windows::keep_in_front(app, Window::Settings);
    }
    *state.settings() = settings;
    Ok(())
}

/// The settings window starts recording a shortcut: release the live one so pressing it there does not
/// start a capture.
#[tauri::command]
pub fn pause_shortcut(app: AppHandle, state: State<AppState>) {
    if shortcut_support() != "app" {
        return;
    }
    let shortcut = state.settings().shortcut.clone();
    let _ = app.global_shortcut().unregister(shortcut.as_str());
}

/// Put the live shortcut back if it is not registered. Idempotent: safe to call when nothing was paused.
pub fn ensure_shortcut(app: &AppHandle) {
    if shortcut_support() != "app" {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let shortcut = state.settings().shortcut.clone();
    if !app.global_shortcut().is_registered(shortcut.as_str()) {
        let _ = app.global_shortcut().register(shortcut.as_str());
    }
}

/// The recorder lost focus.
#[tauri::command]
pub fn resume_shortcut(app: AppHandle) {
    ensure_shortcut(&app);
}

/// How the windows treat the capture shortcut: `"app"` (the in-app recorder: macOS, Windows, Linux under X11),
/// `"portal"` (Wayland: the desktop picks the keys) or `"system"` (Wayland without that portal: the user
/// binds [`capture_command`] in the desktop's keyboard settings).
#[tauri::command]
pub fn shortcut_support() -> &'static str {
    #[cfg(target_os = "linux")]
    return crate::shortcut_linux::support();
    #[cfg(not(target_os = "linux"))]
    "app"
}

/// The command the desktop's keyboard settings must run to start a capture.
#[tauri::command]
pub fn capture_command() -> String {
    #[cfg(target_os = "linux")]
    return crate::shortcut_linux::capture_command();
    #[cfg(not(target_os = "linux"))]
    "tibetan-screen-ocr --capture".to_string()
}

/// The keys the desktop reports for the capture shortcut under Wayland, once it has bound them.
#[tauri::command]
pub fn portal_shortcut() -> Option<String> {
    #[cfg(target_os = "linux")]
    return crate::shortcut_linux::trigger();
    #[cfg(not(target_os = "linux"))]
    None
}

#[derive(Serialize)]
pub struct ModelStatus {
    /// `None` for a model placed by hand in the models folder.
    pub version: Option<String>,
    pub bytes: u64,
    pub path: String,
    pub downloading: bool,
    /// Whether a stopped download left files to continue from.
    pub partial: bool,
}

#[tauri::command]
pub fn model_status(downloads: State<Arc<Downloads>>) -> ModelStatus {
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
        downloading: downloads.is_running(),
        partial: has_partial_download(&root),
    }
}

/// Whether a `.staging-<version>` folder holds the start of a file (see `ocr_core::models`).
fn has_partial_download(root: &std::path::Path) -> bool {
    let entries = |dir: &std::path::Path| std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries(root)
        .filter(|e| e.file_name().to_string_lossy().starts_with(".staging-"))
        .flat_map(|e| entries(&e.path()).collect::<Vec<_>>())
        .any(|f| f.metadata().is_ok_and(|m| m.len() > 0))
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
    let source = url.clone();
    let started = downloads.start(models_root(), url, move |progress| {
        if let Some(line) = download_message(&progress) {
            applog::log(&line);
        }
        if progress.state == DownloadState::Done {
            // The next capture must start the new model, not keep the old one loaded.
            handle.state::<Supervisor>().stop();
        }
        let _ = handle.emit("download-progress", progress);
    });
    match &started {
        Ok(()) => applog::log(&format!("download: started from {source}")),
        Err(e) => applog::log(&format!("download: could not start: {e}")),
    }
    started
}

/// The log line for a download event; `None` for the many progress updates.
fn download_message(p: &Progress) -> Option<String> {
    let mb = |n: u64| n / 1_000_000;
    match p.state {
        DownloadState::Running | DownloadState::Verifying => None,
        DownloadState::Paused => Some(format!(
            "download: paused at {} of {} MB",
            mb(p.downloaded),
            mb(p.total)
        )),
        DownloadState::Done => Some(format!("download: done, {} MB verified and installed", mb(p.total))),
        DownloadState::Error => Some(format!(
            "download: failed at {} of {} MB: {}",
            mb(p.downloaded),
            mb(p.total),
            p.message.as_deref().unwrap_or("unknown error")
        )),
    }
}

#[tauri::command]
pub fn pause_download(downloads: State<Arc<Downloads>>) {
    downloads.pause();
}

/// How long the engine may take to let go of the model's files.
const ENGINE_STOP_WAIT: Duration = Duration::from_secs(5);

/// Settings' "Delete…": remove the downloaded model from the disk. No capture starts meanwhile. Off the main
/// thread: it waits for the engine, whose open files Windows refuses to delete.
#[tauri::command(async)]
pub fn delete_model(app: AppHandle, state: State<AppState>, downloads: State<Arc<Downloads>>) -> Result<(), String> {
    let Some(_no_capture) = CaptureGuard::try_acquire(&state.capturing) else {
        return Err(t("settings.delete_model_busy"));
    };
    if downloads.is_running() {
        return Err(t("settings.delete_model_busy"));
    }
    let engine = app.state::<Supervisor>();
    engine.stop();
    let asked = Instant::now();
    while engine.state() != EngineState::Stopped && asked.elapsed() < ENGINE_STOP_WAIT {
        std::thread::sleep(Duration::from_millis(50));
    }
    let result = delete_downloaded(&models_root());
    match &result {
        Ok(()) => applog::log("models: deleted from Settings"),
        Err(e) => applog::log(&format!("models: could not delete: {e}")),
    }
    // Also after a failure: part of it may be gone.
    let _ = app.emit("model-deleted", ());
    result.map_err(|e| t_with("settings.delete_model_failed", &[("message", &e.to_string())]))
}

/// Asked every second or so by the guide. Off the main thread: it may start a process to know.
#[tauri::command(async)]
pub fn screen_recording_status() -> bool {
    has_screen_recording()
}

/// Lead to the Screen Recording switch. The first time, macOS's own question does, with its button to System
/// Settings; opening the pane as well would put two windows in the way. Windows has no such permission.
#[tauri::command(async)]
pub fn open_screen_recording_settings(app: AppHandle) -> Result<(), String> {
    if !has_screen_recording() && ask_for_screen_recording(&app) {
        return Ok(());
    }
    if cfg!(target_os = "macos") {
        crate::open::open("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
    } else {
        Ok(())
    }
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[derive(Serialize)]
pub struct Licences {
    pub llama: &'static str,
    pub model: &'static str,
    pub fonts: &'static str,
}

/// The guide's "Capture" button, for desktops where the shortcut is not set up yet.
#[tauri::command]
pub fn capture_now(app: AppHandle) {
    crate::app::start_capture(&app);
}

/// The guide's "Open Settings".
#[tauri::command]
pub fn open_settings(app: AppHandle) {
    windows::open(&app, Window::Settings);
}

/// Settings' "Show again" beside the welcome guide.
#[tauri::command]
pub fn open_guide(app: AppHandle) {
    windows::open(&app, Window::FirstRun);
}

/// Keep the guide's step for the next launch; `null` when it is over.
#[tauri::command]
pub fn set_guide_step(app: AppHandle, step: Option<GuideStep>) {
    guide::set_step(&app, step);
}

/// Have macOS ask its last question about the screen before the guide's first capture (see `capture::macos`).
#[tauri::command(async)]
pub fn settle_direct_access() -> bool {
    crate::capture::settle_direct_access()
}

/// Keep the guide over the other windows while its text is to be captured: answering macOS's question would
/// otherwise leave it behind them.
#[tauri::command]
pub fn keep_guide_in_front(app: AppHandle, on: bool) {
    if let Some(window) = app.get_webview_window(Window::FirstRun.label()) {
        let _ = window.set_always_on_top(on);
    }
}

/// Whether macOS lets the app show notifications: `unasked`, `allowed` or `denied`.
#[cfg(target_os = "macos")]
#[tauri::command(async)]
pub fn notification_access() -> crate::notification_access::NotificationAccess {
    crate::notification_access::status()
}

/// Have macOS ask about notifications, or open their pane of System Settings when it already has: it asks once.
#[cfg(target_os = "macos")]
#[tauri::command(async)]
pub fn allow_notifications(app: AppHandle) -> Result<(), String> {
    use crate::notification_access::{NotificationAccess, request, status};
    if status() == NotificationAccess::Unasked {
        request();
        return Ok(());
    }
    crate::open::open(format!(
        "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={}",
        app.config().identifier
    ))
}

/// The guide's "Restart now": it comes back on the step it was on.
#[tauri::command]
pub fn restart_app(app: AppHandle) {
    guide::set_step(&app, Some(GuideStep::Permission));
    applog::log("app: restarting for the Screen Recording permission");
    app.restart();
}

/// The licence texts shown in the About section.
#[tauri::command]
pub fn licences() -> Licences {
    Licences {
        llama: include_str!("../licenses/llama.cpp-MIT.txt"),
        model: include_str!("../licenses/yigdzin-model-Apache-2.0.txt"),
        fonts: include_str!("../licenses/fonts-OFL-1.1.txt"),
    }
}

/// Open the project page in the default browser. The URL is fixed here: the window passes none.
#[tauri::command]
pub fn open_repository() -> Result<(), String> {
    crate::open::open("https://github.com/jerefrer/tibetan-screen-ocr")
}

/// Open BDRC's site in the default browser.
#[tauri::command]
pub fn open_bdrc() -> Result<(), String> {
    crate::open::open("https://www.bdrc.io")
}

/// Show the folder of the app's and the engine's logs.
#[tauri::command]
pub fn open_log_folder() -> Result<(), String> {
    let log = log_path();
    crate::open::open(log.parent().unwrap_or(&log))
}

/// Show the folder the model is in.
#[tauri::command]
pub fn open_model_folder() -> Result<(), String> {
    crate::open::open(resolve_model_dir(&models_root()))
}

/// The file extensions the settings window lets the user import as a sound on this OS.
#[tauri::command]
pub fn importable_sound_formats() -> &'static [&'static str] {
    custom_sounds::IMPORTABLE
}

/// The sounds the settings window offers, besides "None".
#[tauri::command]
pub fn list_sounds() -> Vec<Sound> {
    feedback::list_sounds(&feedback::installed_roots(), &|key| t(key))
}

/// Import the sound file the settings window read. The body is the file's bytes; the `x-file-name` header
/// its original name, `encodeURIComponent`-encoded. The new sound is returned so the window can select it.
#[tauri::command]
pub fn add_custom_sound(request: tauri::ipc::Request<'_>) -> Result<Sound, String> {
    let Some(bytes) = body_bytes(request.body()) else {
        return Err(t_with("sound.import_failed", &[("message", "expected the file bytes")]));
    };
    let bytes = bytes.as_ref();
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .map(custom_sounds::percent_decode)
        .unwrap_or_default();
    let result = custom_sounds::import(
        feedback::custom_sounds_dir(),
        &name,
        bytes,
        custom_sounds::sound_duration,
    );
    match result {
        Ok(file) => {
            applog::log(&format!("sounds: imported a custom sound ({} bytes)", bytes.len()));
            Ok(feedback::custom_sound(&file))
        }
        Err(e) => {
            applog::log(&format!("sounds: import refused: {e:?}"));
            Err(import_message(&e))
        }
    }
}

/// The file's bytes from an IPC body. Tauri sends a `Uint8Array` raw over its custom protocol, and as a
/// JSON array of numbers when it has to fall back to the webview's message channel.
fn body_bytes(body: &tauri::ipc::InvokeBody) -> Option<std::borrow::Cow<'_, [u8]>> {
    match body {
        tauri::ipc::InvokeBody::Raw(bytes) => Some(std::borrow::Cow::Borrowed(bytes)),
        tauri::ipc::InvokeBody::Json(serde_json::Value::Array(items)) => items
            .iter()
            .map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
            .collect::<Option<Vec<u8>>>()
            .map(std::borrow::Cow::Owned),
        tauri::ipc::InvokeBody::Json(_) => None,
    }
}

/// What the settings window shows for a refused import.
fn import_message(e: &ImportError) -> String {
    match e {
        ImportError::UnsupportedFormat if cfg!(target_os = "macos") => t("sound.import_format"),
        ImportError::UnsupportedFormat => t("sound.import_format_wav"),
        ImportError::TooLarge => t("sound.import_too_large"),
        ImportError::TooLong { seconds } => t_with("sound.import_too_long", &[("seconds", &format!("{seconds:.1}"))]),
        ImportError::NotAudio => t("sound.import_not_audio"),
        ImportError::Io(message) => t_with("sound.import_failed", &[("message", message)]),
    }
}

/// Delete a custom sound. An event that used it falls back to its default sound; the settings in force
/// afterwards are returned (and sent to every window).
#[tauri::command]
pub fn remove_custom_sound(app: AppHandle, state: State<AppState>, id: String) -> Result<Settings, String> {
    custom_sounds::remove(feedback::custom_sounds_dir(), &id)?;
    let next = state.settings().without_sound(&id);
    if next != *state.settings() {
        settings::save(&state.path, &next).map_err(|e| e.to_string())?;
        *state.settings() = next.clone();
        let _ = app.emit("settings-changed", &next);
    }
    applog::log("sounds: removed a custom sound");
    Ok(next)
}

/// Play a sound from the settings window. An unknown id plays nothing.
#[tauri::command]
pub fn preview_sound(id: String) {
    feedback::play(&id);
}

/// What the update window shows now; changes arrive with the `update-status` event.
#[tauri::command]
pub fn update_status(app: AppHandle) -> updates::Status {
    updates::status(&app)
}

/// The update window's "Restart now".
#[tauri::command]
pub fn install_update(app: AppHandle) {
    updates::install_and_restart(&app, false);
}

/// The update window's "Try again".
#[tauri::command]
pub fn check_for_updates(app: AppHandle) {
    updates::check_now(app);
}

/// The update window's "Install updates automatically". Ticking it turns the automatic checks on too.
#[tauri::command]
pub fn set_auto_install(app: AppHandle, on: bool) {
    crate::app::change_settings(&app, "the update window", |s| {
        let before = s.clone();
        s.auto_install = on;
        if on {
            s.check_updates = true;
        }
        *s != before
    });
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
    fn should_offer_to_resume_only_when_a_download_left_bytes_behind() {
        let root = tempfile::tempdir().unwrap();
        assert!(!has_partial_download(root.path()));
        let staging = root.path().join(".staging-1.0.0");
        std::fs::create_dir(&staging).unwrap();
        std::fs::write(staging.join("a.gguf.part"), b"").unwrap();
        assert!(!has_partial_download(root.path()));
        std::fs::write(staging.join("a.gguf.part"), b"bytes").unwrap();
        assert!(has_partial_download(root.path()));
    }

    #[test]
    fn should_treat_equivalent_accelerators_as_the_same_shortcut() {
        // CommandOrControl is Command on macOS, Control elsewhere.
        let primary = if cfg!(target_os = "macos") {
            "Command"
        } else {
            "Control"
        };
        assert!(same_shortcut(
            "CommandOrControl+Alt+Shift+T",
            &format!("{primary}+Alt+Shift+T")
        ));
        assert!(same_shortcut("Shift+Alt+Command+T", "command+alt+shift+t"));
        assert!(!same_shortcut("Command+Alt+T", "Command+Alt+Shift+T"));
        assert!(!same_shortcut("Command+Alt+T", "Command+Alt+Y"));
        assert!(same_shortcut("not a shortcut", "not a shortcut"));
    }

    fn progress(state: DownloadState, message: Option<&str>) -> Progress {
        Progress {
            downloaded: 512_000_000,
            total: 1_104_000_000,
            state,
            message: message.map(str::to_string),
        }
    }

    #[test]
    fn should_log_only_terminal_download_events_when_progress_arrives() {
        assert_eq!(download_message(&progress(DownloadState::Running, None)), None);
        assert_eq!(download_message(&progress(DownloadState::Verifying, None)), None);
        assert_eq!(
            download_message(&progress(DownloadState::Paused, None)).as_deref(),
            Some("download: paused at 512 of 1104 MB")
        );
        assert_eq!(
            download_message(&progress(DownloadState::Done, None)).as_deref(),
            Some("download: done, 1104 MB verified and installed")
        );
        assert_eq!(
            download_message(&progress(DownloadState::Error, Some("stalled"))).as_deref(),
            Some("download: failed at 512 of 1104 MB: stalled")
        );
    }

    #[test]
    fn should_read_the_file_bytes_from_either_ipc_transport() {
        use tauri::ipc::InvokeBody;
        let raw = InvokeBody::Raw(vec![1, 2, 255]);
        assert_eq!(body_bytes(&raw).as_deref(), Some(&[1u8, 2, 255][..]));
        let json = InvokeBody::Json(serde_json::json!([1, 2, 255]));
        assert_eq!(body_bytes(&json).as_deref(), Some(&[1u8, 2, 255][..]));
        for bad in [
            serde_json::json!([1, 256]),
            serde_json::json!([-1]),
            serde_json::json!({"0": 1}),
        ] {
            assert_eq!(body_bytes(&InvokeBody::Json(bad.clone())), None, "{bad}");
        }
    }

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
