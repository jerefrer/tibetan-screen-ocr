//! The tray app: one instance, no Dock icon, an engine supervisor in the managed state.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use ocr_core::cli::log_path;
use ocr_core::engine::{Engine, EngineConfig, ModelFiles, locate_server};
use ocr_core::models::{models_root, resolve_model_dir};
use ocr_core::supervisor::{EngineState, Supervisor};
use tauri::{ActivationPolicy, AppHandle, Manager, RunEvent};

use crate::tray;

/// Engine idle timeout until the settings window (Task 7) sets one.
const DEFAULT_IDLE: Duration = Duration::from_secs(5 * 60);

/// Called for the first launch's arguments and for every later launch forwarded by single-instance.
pub fn handle_args(_app: &AppHandle, args: &[String]) {
    if args.iter().any(|a| a == "--capture") {
        // Wired to the capture pipeline in Task 6.
        eprintln!("--capture received");
    }
}

/// A supervisor whose backend is the real engine on the active (or bundled/dev) model.
fn new_supervisor(app: &AppHandle) -> Supervisor {
    let factory = Box::new(|| {
        let server = locate_server()?;
        let model = ModelFiles::from_dir(&resolve_model_dir(&models_root()))?;
        let engine = Engine::start(EngineConfig::new(server, model, log_path()))?;
        Ok(Box::new(engine) as Box<dyn ocr_core::supervisor::OcrBackend>)
    });
    let handle = app.clone();
    Supervisor::new(
        factory,
        Some(DEFAULT_IDLE),
        Arc::new(move |s: EngineState| tray::set_state(&handle, s)),
    )
}

pub fn run(args: Vec<String>) -> ExitCode {
    let first_args = args.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            handle_args(app, &argv);
        }))
        .setup(move |app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            let supervisor = new_supervisor(&handle);
            app.manage(supervisor);
            tray::build(&handle)?;
            handle_args(&handle, &first_args);
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            eprintln!("tibetan-screen-ocr: {e}");
            return ExitCode::FAILURE;
        }
    };
    app.run(|_app, event| {
        // The app lives in the tray: closing the last window must not end it.
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
    ExitCode::SUCCESS
}
