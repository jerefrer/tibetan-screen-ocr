//! The menu bar icon and its menu.

use ocr_core::cli::log_path;
use ocr_core::supervisor::{EngineState, Supervisor};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuBuilder, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::locale::{t, t_with};

const TRAY_ID: &str = "main";

pub mod id {
    pub const CAPTURE: &str = "capture";
    pub const FORMAT_UNICODE: &str = "format-unicode";
    pub const FORMAT_WYLIE: &str = "format-wylie";
    pub const KEEP_LINES: &str = "keep-lines";
    pub const SETTINGS: &str = "settings";
    pub const CHECK_UPDATES: &str = "check-updates";
    pub const INSTALL_UPDATE: &str = "install-update";
    pub const OPEN_LOGS: &str = "open-logs";
    pub const ABOUT: &str = "about";
    pub const QUIT: &str = "quit";
}

fn icon(state: EngineState) -> Image<'static> {
    let bytes: &[u8] = match state {
        EngineState::Stopped => include_bytes!("../icons/tray-stopped.png"),
        EngineState::Loading | EngineState::Busy => include_bytes!("../icons/tray-busy.png"),
        EngineState::Ready => include_bytes!("../icons/tray-ready.png"),
    };
    Image::from_bytes(bytes).expect("tray icons are valid PNGs")
}

/// The tray menu. `update_version` adds the "install update" item once an update is ready.
#[allow(dead_code)]
pub fn build_menu(app: &AppHandle, update_version: Option<&str>) -> tauri::Result<Menu<tauri::Wry>> {
    let mut menu = MenuBuilder::new(app)
        .item(&MenuItem::with_id(
            app,
            id::CAPTURE,
            t("tray.capture"),
            true,
            None::<&str>,
        )?)
        .separator()
        .item(&CheckMenuItem::with_id(
            app,
            id::FORMAT_UNICODE,
            t("tray.format_unicode"),
            true,
            true,
            None::<&str>,
        )?)
        .item(&CheckMenuItem::with_id(
            app,
            id::FORMAT_WYLIE,
            t("tray.format_wylie"),
            true,
            false,
            None::<&str>,
        )?)
        .item(&CheckMenuItem::with_id(
            app,
            id::KEEP_LINES,
            t("tray.keep_lines"),
            true,
            true,
            None::<&str>,
        )?)
        .separator()
        .item(&MenuItem::with_id(
            app,
            id::SETTINGS,
            t("tray.settings"),
            true,
            None::<&str>,
        )?)
        .item(&MenuItem::with_id(
            app,
            id::CHECK_UPDATES,
            t("tray.check_updates"),
            true,
            None::<&str>,
        )?);
    if let Some(version) = update_version {
        let label = t_with("tray.install_update", &[("version", version)]);
        menu = menu.item(&MenuItem::with_id(app, id::INSTALL_UPDATE, label, true, None::<&str>)?);
    }
    menu.item(&MenuItem::with_id(
        app,
        id::OPEN_LOGS,
        t("tray.open_logs"),
        true,
        None::<&str>,
    )?)
    .item(&MenuItem::with_id(app, id::ABOUT, t("tray.about"), true, None::<&str>)?)
    .item(&PredefinedMenuItem::separator(app)?)
    .item(&MenuItem::with_id(app, id::QUIT, t("tray.quit"), true, Some("Cmd+Q"))?)
    .build()
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id(TRAY_ID)
        .icon_templated(icon(EngineState::Stopped))
        .menu(&build_menu(app, None)?)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .build(app)?;
    Ok(())
}

/// Switch the tray icon to the one for the engine's state.
pub fn set_state(app: &AppHandle, s: EngineState) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_icon_templated(Some(icon(s)));
    }
}

fn on_menu(app: &AppHandle, menu_id: &str) {
    match menu_id {
        id::QUIT => {
            // Stop the engine first so no llama-server outlives the app.
            if let Some(sup) = app.try_state::<Supervisor>() {
                sup.stop();
            }
            app.exit(0);
        }
        id::OPEN_LOGS => {
            if let Some(dir) = log_path().parent() {
                let _ = std::process::Command::new("open").arg(dir).spawn();
            }
        }
        id::ABOUT => open_about(app),
        // The other items are wired in Tasks 6 to 8.
        _ => {}
    }
}

fn open_about(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("about") {
        let _ = w.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(app, "about", WebviewUrl::App("about.html".into()))
        .title(t("about.title"))
        .inner_size(360.0, 240.0)
        .resizable(false)
        .build();
}
