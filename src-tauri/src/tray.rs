//! The menu bar icon and its menu.

use ocr_core::cli::log_path;
use ocr_core::supervisor::EngineState;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuBuilder, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager};

use crate::locale::{t, t_with};
use crate::settings::Settings;
use crate::windows::{self, Window};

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

/// The check items, kept so the menu can mirror the settings after any change.
#[derive(Clone)]
pub struct TrayItems {
    unicode: CheckMenuItem<tauri::Wry>,
    wylie: CheckMenuItem<tauri::Wry>,
    keep_lines: CheckMenuItem<tauri::Wry>,
}

impl TrayItems {
    /// Format items are mutually exclusive; "keep line breaks" is the opposite of `join_lines`.
    pub fn sync(&self, s: &Settings) {
        let _ = self.unicode.set_checked(!s.wylie);
        let _ = self.wylie.set_checked(s.wylie);
        let _ = self.keep_lines.set_checked(!s.join_lines);
    }
}

/// The tray menu, its check items mirroring `settings`. `update_version` adds the "install update"
/// item once an update is ready.
#[allow(dead_code)]
pub fn build_menu(
    app: &AppHandle,
    settings: &Settings,
    update_version: Option<&str>,
) -> tauri::Result<(Menu<tauri::Wry>, TrayItems)> {
    let check =
        |id: &str, key: &str, checked: bool| CheckMenuItem::with_id(app, id, t(key), true, checked, None::<&str>);
    let items = TrayItems {
        unicode: check(id::FORMAT_UNICODE, "tray.format_unicode", !settings.wylie)?,
        wylie: check(id::FORMAT_WYLIE, "tray.format_wylie", settings.wylie)?,
        keep_lines: check(id::KEEP_LINES, "tray.keep_lines", !settings.join_lines)?,
    };
    let mut menu = MenuBuilder::new(app)
        .item(&MenuItem::with_id(
            app,
            id::CAPTURE,
            t("tray.capture"),
            true,
            None::<&str>,
        )?)
        .separator()
        .item(&items.unicode)
        .item(&items.wylie)
        .item(&items.keep_lines)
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
    let menu = menu
        .item(&MenuItem::with_id(
            app,
            id::OPEN_LOGS,
            t("tray.open_logs"),
            true,
            None::<&str>,
        )?)
        .item(&MenuItem::with_id(app, id::ABOUT, t("tray.about"), true, None::<&str>)?)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&MenuItem::with_id(app, id::QUIT, t("tray.quit"), true, Some("Cmd+Q"))?)
        .build()?;
    Ok((menu, items))
}

/// The menu itself, kept so an item can be added to it once an update is ready.
struct TrayMenu(Menu<tauri::Wry>);

/// Put the "restart to update" item right after "Check for updates" (or relabel it when present).
pub fn show_install_update(app: &AppHandle, label: &str) {
    let Some(menu) = app.try_state::<TrayMenu>() else {
        return;
    };
    let menu = &menu.0;
    if let Some(existing) = menu.get(id::INSTALL_UPDATE).and_then(|k| k.as_menuitem().cloned()) {
        let _ = existing.set_text(label);
        return;
    }
    let Ok(item) = MenuItem::with_id(app, id::INSTALL_UPDATE, label, true, None::<&str>) else {
        return;
    };
    let after_check = menu
        .items()
        .ok()
        .and_then(|all| all.iter().position(|i| i.id().as_ref() == id::CHECK_UPDATES))
        .map_or(0, |at| at + 1);
    let _ = menu.insert(&item, after_check);
}

pub fn build(app: &AppHandle, settings: &Settings) -> tauri::Result<()> {
    let (menu, items) = build_menu(app, settings, None)?;
    app.manage(items);
    app.manage(TrayMenu(menu.clone()));
    TrayIconBuilder::with_id(TRAY_ID)
        .icon_templated(icon(EngineState::Stopped))
        .menu(&menu)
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
        // The engine is stopped on `RunEvent::Exit`, which `exit` leads to.
        id::QUIT => app.exit(0),
        id::CAPTURE => crate::app::start_capture(app),
        id::FORMAT_UNICODE | id::FORMAT_WYLIE | id::KEEP_LINES => crate::app::apply_menu_choice(app, menu_id),
        id::OPEN_LOGS => {
            if let Some(dir) = log_path().parent() {
                let _ = std::process::Command::new("open").arg(dir).spawn();
            }
        }
        id::ABOUT => windows::open(app, Window::About),
        id::SETTINGS => windows::open(app, Window::Settings),
        id::CHECK_UPDATES => crate::updates::check_now(app.clone(), true),
        id::INSTALL_UPDATE => crate::updates::install_and_restart(app.clone()),
        _ => {}
    }
}
