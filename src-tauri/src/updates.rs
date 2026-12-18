//! Update checks against the signed releases on GitHub, the update window's status, and the restart that
//! installs an update: on request, or on its own while the app is idle when the user chose automatic installs.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ocr_core::supervisor::Supervisor;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::app::{AppState, notify};
use crate::applog;
use crate::locale::t_with;
use crate::release_notes::{self, Block};
use crate::settings::Settings;
use crate::tray;
use crate::windows::{self, Window};

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// A stalled request to the release server must end, or `checking` would stay set forever.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// The whole download of the signed bundle (the updater applies one total timeout per request).
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// How often an update waiting for an unattended install looks for an idle moment.
const IDLE_POLL: Duration = Duration::from_secs(30);

/// What the update window shows. Sent with the `update-status` event on every change.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Status {
    Idle,
    Checking,
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    Ready {
        version: String,
        current: String,
        notes: Vec<Block>,
    },
    UpToDate {
        current: String,
    },
    Failed {
        message: String,
    },
}

/// An update that is downloaded and verified, waiting to be installed.
struct Ready {
    update: Update,
    bytes: Vec<u8>,
    notes: Vec<Block>,
}

/// The ready update, the window's status, and the flag that keeps two checks from overlapping.
pub struct Updates {
    ready: Mutex<Option<Ready>>,
    status: Mutex<Status>,
    checking: AtomicBool,
}

impl Default for Updates {
    fn default() -> Self {
        Updates {
            ready: Mutex::new(None),
            status: Mutex::new(Status::Idle),
            checking: AtomicBool::new(false),
        }
    }
}

/// Holds the `checking` flag; releases it when dropped, on every path including a panic.
struct CheckGuard<'a>(&'a AtomicBool);

impl<'a> CheckGuard<'a> {
    fn try_acquire(flag: &'a AtomicBool) -> Option<Self> {
        (!flag.swap(true, Ordering::SeqCst)).then_some(CheckGuard(flag))
    }
}

impl Drop for CheckGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// The tray label for a downloaded update.
fn install_label(version: &str) -> String {
    t_with("tray.install_update", &[("version", version)])
}

/// Whether the 24-hour background checks run at all.
fn should_schedule(settings: &Settings) -> bool {
    settings.check_updates
}

/// Whether a downloaded update may be installed now without asking: the user chose automatic installs,
/// and no capture or window would be cut short by the restart.
fn may_install_unattended(ready: bool, settings: &Settings, capturing: bool, windows_open: bool) -> bool {
    ready && settings.installs_updates_automatically() && !capturing && !windows_open
}

/// Whole percent of a download, when its size is known.
fn percent(downloaded: u64, total: Option<u64>) -> Option<u8> {
    let total = total.filter(|&t| t > 0)?;
    Some((downloaded.min(total) * 100 / total) as u8)
}

fn settings_of(app: &AppHandle) -> Option<Settings> {
    app.try_state::<AppState>().map(|s| s.settings().clone())
}

fn current_version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

fn set_status(app: &AppHandle, state: &Updates, status: Status) {
    *state.status.lock().unwrap_or_else(|e| e.into_inner()) = status.clone();
    let _ = app.emit("update-status", status);
}

/// The update window's current status.
pub fn status(app: &AppHandle) -> Status {
    app.try_state::<Updates>().map_or(Status::Idle, |s| {
        s.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    })
}

/// Check 30 seconds after launch, then every 24 hours. The setting is read on each tick, so the
/// settings window can switch checks on or off without a restart.
pub fn spawn_checks(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio_sleep(FIRST_CHECK_DELAY).await;
        loop {
            if settings_of(&app).is_some_and(|s| should_schedule(&s)) {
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

/// The tray's "Check for updates…" item and the window's "Try again": open the update window, which
/// follows the check from there.
pub fn check_now(app: AppHandle) {
    windows::open(&app, Window::Update);
    tauri::async_runtime::spawn(async move { check(&app, true).await });
}

async fn check(app: &AppHandle, manual: bool) {
    let Some(state) = app.try_state::<Updates>() else {
        return;
    };
    // A check already running keeps the window up to date by itself.
    let Some(guard) = CheckGuard::try_acquire(&state.checking) else {
        return;
    };
    let kind = if manual { "manual" } else { "automatic" };
    set_status(app, &state, Status::Checking);
    let outcome = find_and_download(app, &state).await;
    drop(guard);
    applog::log(&match &outcome {
        Ok(Some(version)) => format!("updates: {kind} check, version {version} is ready to install"),
        Ok(None) => format!("updates: {kind} check, up to date"),
        Err(e) => format!("updates: {kind} check failed: {e}"),
    });
    let current = current_version(app);
    match outcome {
        Ok(Some(version)) => {
            let notes = state
                .ready
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map(|r| r.notes.clone())
                .unwrap_or_default();
            set_status(
                app,
                &state,
                Status::Ready {
                    version: version.clone(),
                    current,
                    notes,
                },
            );
            tray::show_install_update(app, &install_label(&version));
            // With automatic installs the idle watcher takes it from here; otherwise the window asks.
            let unattended = settings_of(app).is_some_and(|s| s.installs_updates_automatically());
            if !manual && !unattended {
                windows::open(app, Window::Update);
            }
        }
        Ok(None) => set_status(app, &state, Status::UpToDate { current }),
        Err(e) => {
            if !manual {
                eprintln!("tibetan-screen-ocr: update check failed: {e}");
            }
            set_status(app, &state, Status::Failed { message: e });
        }
    }
}

/// The version of an update that is ready to install, if there is one.
async fn find_and_download(app: &AppHandle, state: &Updates) -> Result<Option<String>, String> {
    if let Some(ready) = state.ready.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return Ok(Some(ready.update.version.clone()));
    }
    let updater = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?;
    let Some(mut update) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let version = update.version.clone();
    set_status(
        app,
        state,
        Status::Downloading {
            version: version.clone(),
            percent: None,
        },
    );
    let mut downloaded = 0u64;
    let mut shown = None;
    let bytes = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                let now = percent(downloaded, total);
                // One event per whole percent, not one per network chunk.
                if now != shown {
                    shown = now;
                    set_status(
                        app,
                        state,
                        Status::Downloading {
                            version: version.clone(),
                            percent: now,
                        },
                    );
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    let notes = release_notes::parse(update.body.as_deref().unwrap_or_default());
    *state.ready.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ready { update, bytes, notes });
    Ok(Some(version))
}

/// Watch for an idle moment to install a downloaded update, for users who chose automatic installs.
pub fn spawn_unattended_installs(app: AppHandle) {
    let _ = std::thread::Builder::new()
        .name("update-install".into())
        .spawn(move || {
            loop {
                std::thread::sleep(IDLE_POLL);
                try_unattended_install(&app);
            }
        });
}

fn try_unattended_install(app: &AppHandle) {
    let (Some(updates), Some(app_state)) = (app.try_state::<Updates>(), app.try_state::<AppState>()) else {
        return;
    };
    let ready = updates.ready.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    let settings = app_state.settings().clone();
    let windows_open = !app.webview_windows().is_empty();
    if !may_install_unattended(
        ready,
        &settings,
        app_state.capturing.load(Ordering::SeqCst),
        windows_open,
    ) {
        return;
    }
    // Take the capture flag so no capture starts while the update installs; the restart ends the process.
    if app_state
        .capturing
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        install_and_restart(&handle, true);
        // Still here: the install failed, and captures may start again.
        if let Some(s) = handle.try_state::<AppState>() {
            s.capturing.store(false, Ordering::SeqCst);
        }
    });
}

/// The file that tells the next launch it was started by an unattended update.
fn marker_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("updated-to"))
}

fn write_marker(path: &Path, version: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, version)
}

/// The version an unattended update installed, if this launch is that version. The marker is removed
/// either way, so it is announced once.
fn take_marker(path: &Path, current: &str) -> Option<String> {
    let version = std::fs::read_to_string(path).ok()?;
    let _ = std::fs::remove_file(path);
    let version = version.trim().to_string();
    (version == current).then_some(version)
}

/// At launch: say so when an unattended update has just installed this version.
pub fn announce_unattended_update(app: &AppHandle) {
    let Some(path) = marker_path(app) else {
        return;
    };
    if let Some(version) = take_marker(&path, &current_version(app)) {
        applog::log(&format!("updates: now running version {version}, installed while idle"));
        notify(app, t_with("notify.updated", &[("version", &version)]));
    }
}

/// Whether the running executable sits in an app bundle the updater can replace. The updater takes the
/// folder three levels above the executable as the bundle: run from `target/debug`, it would replace
/// that folder with the new bundle's contents.
#[cfg(target_os = "macos")]
fn runs_from_app_bundle(exe: &Path) -> bool {
    let name = |p: Option<&Path>| p.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    let macos = exe.parent();
    let contents = macos.and_then(Path::parent);
    let bundle = contents.and_then(Path::parent);
    name(macos).as_deref() == Some("MacOS")
        && name(contents).as_deref() == Some("Contents")
        && name(bundle).is_some_and(|n| n.ends_with(".app"))
}

#[cfg(not(target_os = "macos"))]
fn runs_from_app_bundle(_exe: &Path) -> bool {
    true
}

/// Stop the engine, install the downloaded update and relaunch. `unattended` installs leave a marker
/// for the next launch to announce, and a failure drops the update instead of retrying it every poll.
pub fn install_and_restart(app: &AppHandle, unattended: bool) {
    let Some(state) = app.try_state::<Updates>() else {
        return;
    };
    let Some(ready) = state.ready.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let version = ready.update.version.clone();
    let bundled = std::env::current_exe().is_ok_and(|exe| runs_from_app_bundle(&exe));
    let marker = marker_path(app).filter(|_| unattended && bundled);
    let result = if bundled {
        if let Some(sup) = app.try_state::<Supervisor>() {
            sup.stop();
        }
        applog::log(&format!(
            "updates: installing version {version}{}",
            if unattended { " while idle" } else { "" }
        ));
        if let Some(path) = &marker {
            let _ = write_marker(path, &version);
        }
        ready.update.install(&ready.bytes).map_err(|e| e.to_string())
    } else {
        Err("this copy of the app does not run from an installed .app bundle".to_string())
    };
    match result {
        Ok(()) => app.restart(),
        Err(message) => {
            applog::log(&format!("updates: install failed: {message}"));
            notify(app, t_with("notify.update_failed", &[("message", &message)]));
            if let Some(path) = &marker {
                let _ = std::fs::remove_file(path);
            }
            if unattended {
                set_status(app, &state, Status::Failed { message });
            } else {
                *state.ready.lock().unwrap_or_else(|e| e.into_inner()) = Some(ready);
            }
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
    fn should_release_checking_flag_when_guard_is_dropped_or_panics() {
        let flag = AtomicBool::new(false);
        let guard = CheckGuard::try_acquire(&flag).expect("free flag");
        assert!(CheckGuard::try_acquire(&flag).is_none());
        drop(guard);
        assert!(CheckGuard::try_acquire(&flag).is_some());
        let r = std::panic::catch_unwind(|| {
            let _g = CheckGuard::try_acquire(&flag).expect("free flag");
            panic!("check blew up");
        });
        assert!(r.is_err());
        assert!(CheckGuard::try_acquire(&flag).is_some());
    }

    #[test]
    fn should_install_unattended_only_when_chosen_and_nothing_is_in_progress() {
        let auto = Settings {
            auto_install: true,
            ..Settings::default()
        };
        assert!(may_install_unattended(true, &auto, false, false));
        assert!(
            !may_install_unattended(false, &auto, false, false),
            "nothing downloaded"
        );
        let manual = Settings {
            auto_install: false,
            ..Settings::default()
        };
        assert!(!may_install_unattended(true, &manual, false, false), "not chosen");
        assert!(!may_install_unattended(true, &auto, true, false), "capture running");
        assert!(!may_install_unattended(true, &auto, false, true), "a window is open");
        let checks_off = Settings {
            check_updates: false,
            ..auto
        };
        assert!(
            !may_install_unattended(true, &checks_off, false, false),
            "checks are off"
        );
    }

    #[test]
    fn should_report_whole_percents_when_the_size_is_known() {
        assert_eq!(percent(0, Some(200)), Some(0));
        assert_eq!(percent(50, Some(200)), Some(25));
        assert_eq!(percent(300, Some(200)), Some(100));
        assert_eq!(percent(10, Some(0)), None);
        assert_eq!(percent(10, None), None);
    }

    #[test]
    fn should_announce_an_unattended_update_once_when_the_new_version_starts() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("sub").join("updated-to");
        write_marker(&marker, "0.3.0").unwrap();
        assert_eq!(take_marker(&marker, "0.3.0").as_deref(), Some("0.3.0"));
        assert_eq!(take_marker(&marker, "0.3.0"), None);
    }

    #[test]
    fn should_stay_silent_when_the_marker_names_another_version() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("updated-to");
        write_marker(&marker, "0.3.0").unwrap();
        assert_eq!(take_marker(&marker, "0.2.0"), None);
        assert!(!marker.exists());
    }

    #[test]
    fn should_tag_each_status_with_its_state_when_sent_to_the_window() {
        let ready = Status::Ready {
            version: "0.3.0".into(),
            current: "0.2.0".into(),
            notes: vec![],
        };
        let json = serde_json::to_value(&ready).unwrap();
        assert_eq!(json["state"], "ready");
        assert_eq!(json["version"], "0.3.0");
        assert_eq!(
            serde_json::to_value(Status::UpToDate {
                current: "0.2.0".into()
            })
            .unwrap()["state"],
            "up-to-date"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn should_install_only_when_running_from_an_app_bundle() {
        assert!(runs_from_app_bundle(Path::new(
            "/Applications/Tibetan Screen OCR.app/Contents/MacOS/tibetan-screen-ocr"
        )));
        // A dev build: the updater would replace target/debug with the new bundle's contents.
        assert!(!runs_from_app_bundle(Path::new(
            "/Users/me/tibetan-screen-ocr/target/debug/tibetan-screen-ocr"
        )));
        assert!(!runs_from_app_bundle(Path::new("/Contents/MacOS/tibetan-screen-ocr")));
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
