//! The tray app: one instance, no Dock icon, an engine supervisor in the managed state.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ocr_core::cli::log_path;
use ocr_core::engine::{Engine, EngineConfig, ModelFiles, locate_server};
use ocr_core::models::{models_root, resolve_model_dir};
use ocr_core::supervisor::{EngineState, Supervisor};
use ocr_core::text::OutputOptions;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
#[cfg(not(target_os = "macos"))]
use tauri_plugin_notification::NotificationExt;

use crate::applog;
use crate::capture::{capture_region, has_screen_recording, request_screen_recording};
use crate::commands;
use crate::download::Downloads;
use crate::feedback::{self, feedback_actions};
use crate::flow::{CaptureOutcome, Effects, run_capture};
use crate::guide::{self, GuideCapture};
use crate::locale::{t, t_with};
use crate::pill;
use crate::settings::{self, Settings};
use crate::tray;
use crate::updates::{self, Updates};
use crate::windows::{self, Window};

/// The user's settings and where they live, plus the flag that keeps captures from overlapping.
pub struct AppState {
    pub settings: Mutex<Settings>,
    pub path: PathBuf,
    pub capturing: Arc<AtomicBool>,
}

impl AppState {
    pub fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Holds the one-capture-at-a-time flag; releases it when dropped, panic or not.
pub struct CaptureGuard(Arc<AtomicBool>);

impl CaptureGuard {
    pub fn try_acquire(flag: &Arc<AtomicBool>) -> Option<CaptureGuard> {
        (!flag.swap(true, Ordering::SeqCst)).then(|| CaptureGuard(Arc::clone(flag)))
    }
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Whether an active (or hand-placed, flat) model is ready to use.
fn model_present() -> bool {
    ModelFiles::from_dir(&resolve_model_dir(&models_root())).is_ok()
}

pub fn idle_timeout(minutes: Option<u32>) -> Option<Duration> {
    minutes.map(|m| Duration::from_secs(u64::from(m) * 60))
}

/// Change the settings from outside the settings window (the guide, the update window): persist, and
/// tell the open windows. `change` returns whether it changed anything.
pub fn change_settings(app: &AppHandle, from: &str, change: impl FnOnce(&mut Settings) -> bool) {
    let state = app.state::<AppState>();
    let snapshot = {
        let mut s = state.settings();
        let before = s.clone();
        if change(&mut s) {
            let changed = applog::changed_settings(&before, &s).join(", ");
            match settings::save(&state.path, &s) {
                Ok(()) => applog::log(&format!("settings: saved from {from} ({changed})")),
                Err(e) => {
                    eprintln!("tibetan-screen-ocr: cannot save settings: {e}");
                    applog::log(&format!("settings: could not save ({changed}): {e}"));
                }
            }
        }
        s.clone()
    };
    // Open windows must follow.
    let _ = app.emit("settings-changed", &snapshot);
}

pub fn notify(app: &AppHandle, body: String) {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        crate::notification_access::send(&t("notify.title"), &body);
    }
    #[cfg(not(target_os = "macos"))]
    if let Err(e) = app.notification().builder().title(t("notify.title")).body(body).show() {
        applog::log(&format!("notification: not shown: {e}"));
    }
}

/// What a launch that reached an already-running instance should do.
#[derive(Debug, PartialEq, Eq)]
pub enum LaunchAction {
    Capture,
    OpenSettings,
    Nothing,
}

/// Decide what a later launch means: `--capture` captures, a bare launch opens Settings (the way in
/// when the desktop shows no tray icon), and any other flag (the debug ones) is left to `handle_args`.
pub fn later_launch_action(args: &[String]) -> LaunchAction {
    if args.iter().any(|a| a == "--capture") {
        LaunchAction::Capture
    } else if args.len() <= 1 {
        LaunchAction::OpenSettings
    } else {
        LaunchAction::Nothing
    }
}

/// Called for the first launch's arguments and for every later launch forwarded by single-instance.
pub fn handle_args(app: &AppHandle, args: &[String]) {
    if args.iter().any(|a| a == "--capture") {
        eprintln!("tibetan-screen-ocr: --capture received");
        start_capture(app);
    }
    #[cfg(debug_assertions)]
    if args.iter().any(|a| a == "--preview-pill") {
        pill::preview(app);
    }
    // What "Check for updates…" in the menu does, to look at the update window while developing.
    #[cfg(debug_assertions)]
    if args.iter().any(|a| a == "--check-updates") {
        updates::check_now(app.clone());
    }
    // Open a window by its label, to look at it while developing.
    #[cfg(debug_assertions)]
    if let Some(label) = args.iter().position(|a| a == "--open").and_then(|i| args.get(i + 1)) {
        let which = match label.as_str() {
            "first-run" => Some(Window::FirstRun),
            "settings" => Some(Window::Settings),
            "update" => Some(Window::Update),
            _ => None,
        };
        if let Some(which) = which {
            windows::open(app, which);
        }
    }
}

/// Have macOS ask for the Screen Recording permission, and list the app in System Settings. Returns whether
/// its question shows: macOS asks once, then stays silent.
pub fn ask_for_screen_recording(app: &AppHandle) -> bool {
    request_screen_recording();
    let mut first = false;
    change_settings(app, "the Screen Recording question", |s| {
        first = !std::mem::replace(&mut s.screen_recording_asked, true);
        first
    });
    first
}

/// Start a capture on a worker thread. One at a time: a request made while another runs is ignored.
pub fn start_capture(app: &AppHandle) {
    // A forwarded launch can arrive before setup has managed the state.
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Some(guard) = CaptureGuard::try_acquire(&state.capturing) else {
        return;
    };
    let app = app.clone();
    // If the spawn fails, the closure and its guard are dropped, which releases the flag.
    let _ = std::thread::Builder::new().spawn(move || {
        let _guard = guard;
        capture_flow(&app);
    });
}

fn capture_flow(app: &AppHandle) {
    if !model_present() {
        applog::log("capture: no model installed, opening the first-run window");
        guide::report(app, GuideCapture::NoModel);
        windows::open(app, Window::FirstRun);
        return;
    }
    if !has_screen_recording() {
        applog::log("capture: Screen Recording is not allowed");
        ask_for_screen_recording(app);
        if guide::is_open(app) {
            guide::report(app, GuideCapture::NoPermission);
        } else {
            notify(app, t("notify.grant_screen_recording"));
        }
        return;
    }
    let opts = {
        let s = app.state::<AppState>();
        let s = s.settings();
        OutputOptions {
            wylie: s.wylie,
            join_lines: s.join_lines,
        }
    };
    let supervisor = app.state::<Supervisor>();
    let in_guide = guide::shows_captures(app);
    let started = Instant::now();
    let mut selected = None;
    let mut reading = None;
    let mut capture = || {
        let region = capture_region();
        selected = Some(Instant::now());
        if matches!(region, Ok(Some(_))) {
            reading = Some(pill::while_reading(app));
            guide::report(app, GuideCapture::Reading);
        }
        region
    };
    let mut ocr = |png: &[u8]| {
        supervisor.ocr_png(png).map_err(|e| {
            t_with(
                "error.server",
                &[("detail", &e.to_string()), ("log", &log_path().display().to_string())],
            )
        })
    };
    let mut copied = None;
    let mut write_clipboard = |text: &str| {
        app.clipboard().write_text(text).map_err(|e| e.to_string())?;
        copied = Some(text.to_owned());
        Ok(())
    };
    let outcome = run_capture(
        Effects {
            capture: &mut capture,
            ocr: &mut ocr,
            write_clipboard: &mut write_clipboard,
        },
        opts,
    );
    // The pill goes before the notification and the sound announce the result.
    drop(reading);
    let selected = selected.unwrap_or(started);
    applog::log(&applog::capture_message(
        &outcome,
        selected - started,
        selected.elapsed(),
    ));
    guide::report(app, GuideCapture::finished(&outcome, copied));
    if in_guide {
        guide::focus(app);
    }
    let actions = feedback_actions(&outcome, &app.state::<AppState>().settings());
    if let Some(sound) = &actions.sound {
        feedback::play(sound);
    }
    if actions.notify && !in_guide {
        match outcome {
            CaptureOutcome::Cancelled => {}
            CaptureOutcome::NoText => notify(app, t("notify.no_text")),
            CaptureOutcome::Copied { preview, .. } => notify(app, t_with("notify.copied", &[("preview", &preview)])),
            CaptureOutcome::Failed { message } => notify(app, t_with("notify.failed", &[("message", &message)])),
        }
    }
}

/// A supervisor whose backend is the real engine on the active (or bundled/dev) model.
fn new_supervisor(app: &AppHandle, idle: Option<Duration>) -> Supervisor {
    // On Linux the CPU backends ship as resources, beside nothing the server could find by itself.
    let backend_dir = if cfg!(target_os = "linux") {
        app.path().resource_dir().ok()
    } else {
        None
    };
    let factory = Box::new(move || {
        let server = locate_server()?;
        let model = ModelFiles::from_dir(&resolve_model_dir(&models_root()))?;
        let mut cfg = EngineConfig::new(server, model, log_path());
        cfg.backend_dir = backend_dir.clone();
        let engine = Engine::start(cfg)?;
        Ok(Box::new(engine) as Box<dyn ocr_core::supervisor::OcrBackend>)
    });
    let handle = app.clone();
    Supervisor::new(
        factory,
        idle,
        Arc::new(move |s: EngineState| tray::set_state(&handle, s)),
    )
    .with_events(Arc::new(|e| applog::log(&applog::engine_message(&e))))
}

/// Put panics in the app log too: a release build on Windows has no console, so stderr shows nothing.
fn log_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        applog::log(&format!("app: panicked: {info}"));
        default(info);
    }));
}

pub fn run(args: Vec<String>) -> ExitCode {
    log_panics();
    let first_args = args.clone();
    let shortcuts = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            // The handler fires on key down and key up.
            if event.state() == ShortcutState::Pressed {
                start_capture(app);
            }
        })
        .build();
    let app = tauri::Builder::default()
        // Registered first, as the plugin requires.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            handle_args(app, &argv);
            if later_launch_action(&argv) == LaunchAction::OpenSettings {
                windows::open(app, Window::Settings);
            }
        }))
        .plugin(shortcuts)
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Closing a window while it records a shortcut may lose the end of it: put the shortcut back.
        .on_window_event(|window, event| {
            if window.label() == Window::FirstRun.label() && matches!(event, tauri::WindowEvent::CloseRequested { .. })
            {
                guide::closed(window.app_handle());
            }
            if (window.label() == Window::Settings.label() || window.label() == Window::FirstRun.label())
                && matches!(
                    event,
                    tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
                )
            {
                commands::ensure_shortcut(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::pause_shortcut,
            commands::resume_shortcut,
            commands::shortcut_support,
            commands::capture_command,
            commands::portal_shortcut,
            commands::model_status,
            commands::start_download,
            commands::pause_download,
            commands::delete_model,
            commands::screen_recording_status,
            commands::open_screen_recording_settings,
            commands::capture_now,
            commands::open_guide,
            commands::open_settings,
            commands::set_guide_step,
            commands::restart_app,
            commands::settle_direct_access,
            commands::keep_guide_in_front,
            #[cfg(target_os = "macos")]
            commands::notification_access,
            #[cfg(target_os = "macos")]
            commands::allow_notifications,
            commands::locale,
            commands::app_version,
            commands::licences,
            commands::open_repository,
            commands::open_bdrc,
            commands::open_model_folder,
            commands::open_log_folder,
            commands::list_sounds,
            commands::importable_sound_formats,
            commands::preview_sound,
            commands::add_custom_sound,
            commands::remove_custom_sound,
            commands::update_status,
            commands::install_update,
            commands::check_for_updates,
            commands::set_auto_install,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            applog::log(&format!("app: started, version {}", handle.package_info().version));
            feedback::set_app_sounds_dir(app.path().resource_dir()?.join("sounds"));
            feedback::set_custom_sounds_dir(app.path().app_data_dir()?.join("sounds"));
            let path = app.path().app_config_dir()?.join("settings.json");
            let model_present = model_present();
            let loaded = settings::load_at_launch(&path, model_present);
            let guide_unfinished = loaded.guide_step.is_some();
            app.manage(new_supervisor(&handle, idle_timeout(loaded.idle_minutes)));
            tray::build(&handle, &loaded)?;
            #[cfg(target_os = "macos")]
            {
                app.set_menu(crate::presence::menu(&handle)?)?;
                crate::presence::apply(&handle, loaded.app_icon);
            }
            #[cfg(target_os = "macos")]
            crate::notification_access::start();
            let shortcut = loaded.shortcut.clone();
            // Managed before the shortcut is live, so a key press never finds the state missing.
            app.manage(Arc::new(Downloads::default()));
            app.manage(Updates::default());
            app.manage(AppState {
                settings: Mutex::new(loaded),
                path,
                capturing: Arc::new(AtomicBool::new(false)),
            });
            #[cfg(target_os = "linux")]
            crate::shortcut_linux::start(&handle, &shortcut);
            // Under Wayland the desktop owns the keys: the plugin has nothing to register.
            if commands::shortcut_support() == "app"
                && let Err(e) = handle.global_shortcut().register(shortcut.as_str())
            {
                eprintln!("tibetan-screen-ocr: shortcut {shortcut}: {e}");
                applog::log(&format!("shortcut: cannot register {shortcut}: {e}"));
                notify(&handle, t_with("notify.shortcut_failed", &[("shortcut", &shortcut)]));
            }
            if !model_present || guide_unfinished {
                windows::open(&handle, Window::FirstRun);
            }
            handle_args(&handle, &first_args);
            updates::announce_unattended_update(&handle);
            updates::spawn_checks(handle.clone());
            updates::spawn_unattended_installs(handle.clone());
            applog::log("app: ready");
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            eprintln!("tibetan-screen-ocr: {e}");
            applog::log(&format!("app: cannot start: {e}"));
            return ExitCode::FAILURE;
        }
    };
    app.run(|app, event| match event {
        // The app lives in the tray or the Dock: closing the last window must not end it.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => crate::presence::reopen(app),
        // Whatever ends the app, no llama-server may outlive it.
        RunEvent::Exit => {
            applog::log("app: quitting");
            if let Some(sup) = app.try_state::<Supervisor>() {
                sup.stop();
            }
        }
        _ => {}
    });
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_release_flag_when_guarded_work_panics() {
        let flag = Arc::new(AtomicBool::new(false));
        let guard = CaptureGuard::try_acquire(&flag).expect("free flag");
        assert!(CaptureGuard::try_acquire(&flag).is_none());
        let result = std::thread::spawn(move || {
            let _guard = guard;
            panic!("capture blew up");
        })
        .join();
        assert!(result.is_err());
        assert!(CaptureGuard::try_acquire(&flag).is_some());
    }

    fn argv(args: &[&str]) -> Vec<String> {
        args.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn should_open_settings_when_the_app_is_launched_again_without_arguments() {
        let args = argv(&["/usr/bin/tibetan-screen-ocr"]);
        assert_eq!(later_launch_action(&args), LaunchAction::OpenSettings);
    }

    #[test]
    fn should_capture_when_launched_again_with_capture() {
        let args = argv(&["/usr/bin/tibetan-screen-ocr", "--capture"]);
        assert_eq!(later_launch_action(&args), LaunchAction::Capture);
    }

    #[test]
    fn should_ignore_debug_flags_when_deciding() {
        let args = argv(&["/usr/bin/tibetan-screen-ocr", "--preview-pill"]);
        assert_eq!(later_launch_action(&args), LaunchAction::Nothing);
    }

    #[test]
    fn should_convert_minutes_to_a_duration_when_idle_is_set() {
        assert_eq!(idle_timeout(Some(10)), Some(Duration::from_secs(600)));
        assert_eq!(idle_timeout(None), None);
    }
}
