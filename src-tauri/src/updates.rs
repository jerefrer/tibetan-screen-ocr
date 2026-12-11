//! Update checks against the signed releases on GitHub, and the restart that installs one.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ocr_core::supervisor::Supervisor;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::app::{AppState, notify};
use crate::locale::{t, t_with};
use crate::settings::Settings;
use crate::tray;

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// An update that is downloaded and verified, waiting for the user to restart.
struct Ready {
    update: Update,
    bytes: Vec<u8>,
}

/// The ready update, and the flag that keeps two checks from overlapping.
#[derive(Default)]
pub struct Updates {
    ready: Mutex<Option<Ready>>,
    checking: AtomicBool,
}

/// The tray label for a downloaded update.
fn install_label(version: &str) -> String {
    t_with("tray.install_update", &[("version", version)])
}

/// Whether the 24-hour background checks run at all.
fn should_schedule(settings: &Settings) -> bool {
    settings.check_updates
}

fn automatic_checks_enabled(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .is_some_and(|s| should_schedule(&s.settings()))
}

/// Check 30 seconds after launch, then every 24 hours. The setting is read on each tick, so the
/// settings window can switch checks on or off without a restart.
pub fn spawn_checks(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio_sleep(FIRST_CHECK_DELAY).await;
        loop {
            if automatic_checks_enabled(&app) {
                check(&app, false).await;
            }
            tokio_sleep(CHECK_EVERY).await;
        }
    });
}

async fn tokio_sleep(d: Duration) {
    // A plain thread sleep on the blocking pool: the app has no direct tokio dependency.
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(d)).await;
}

/// The tray's "Check for updates" item; `manual` also reports "up to date" and errors.
pub fn check_now(app: AppHandle, manual: bool) {
    tauri::async_runtime::spawn(async move { check(&app, manual).await });
}

async fn check(app: &AppHandle, manual: bool) {
    let Some(state) = app.try_state::<Updates>() else {
        return;
    };
    if state.checking.swap(true, Ordering::SeqCst) {
        return;
    }
    let outcome = find_and_download(app, &state).await;
    state.checking.store(false, Ordering::SeqCst);
    match outcome {
        Ok(Some(version)) => {
            tray::show_install_update(app, &install_label(&version));
            notify(app, t_with("notify.update_ready", &[("version", &version)]));
        }
        Ok(None) if manual => notify(app, t("notify.up_to_date")),
        Ok(None) => {}
        Err(e) if manual => notify(app, t_with("notify.update_failed", &[("message", &e)])),
        Err(e) => eprintln!("tibetan-screen-ocr: update check failed: {e}"),
    }
}

/// The version of an update that is ready to install, if there is one.
async fn find_and_download(app: &AppHandle, state: &Updates) -> Result<Option<String>, String> {
    if let Some(ready) = state.ready.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return Ok(Some(ready.update.version.clone()));
    }
    let updater = app.updater().map_err(|e| e.to_string())?;
    let Some(update) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    let version = update.version.clone();
    *state.ready.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ready { update, bytes });
    Ok(Some(version))
}

/// Stop the engine, install the downloaded update and relaunch.
pub fn install_and_restart(app: AppHandle) {
    let Some(state) = app.try_state::<Updates>() else {
        return;
    };
    let Some(ready) = state.ready.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    if let Some(sup) = app.try_state::<Supervisor>() {
        sup.stop();
    }
    match ready.update.install(&ready.bytes) {
        Ok(()) => app.restart(),
        Err(e) => {
            notify(&app, t_with("notify.update_failed", &[("message", &e.to_string())]));
            *state.ready.lock().unwrap_or_else(|e| e.into_inner()) = Some(ready);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_parse_version_label_when_update_found() {
        assert_eq!(install_label("0.2.0"), "Restart to update to 0.2.0");
    }

    #[test]
    fn should_skip_automatic_checks_when_disabled() {
        let off = Settings {
            check_updates: false,
            ..Settings::default()
        };
        assert!(!should_schedule(&off));
        assert!(should_schedule(&Settings::default()));
    }
}
