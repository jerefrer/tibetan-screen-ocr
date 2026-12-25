//! Where the app shows on a Mac: the Dock, the menu bar or both. Windows and Linux only have the tray icon.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{ActivationPolicy, AppHandle, Manager};

use crate::app::AppState;
use crate::locale::t;
use crate::settings::AppIcon;
use crate::tray::{self, id};
use crate::windows::{self, Window};

fn policy(icon: AppIcon) -> ActivationPolicy {
    match icon {
        AppIcon::Both | AppIcon::Dock => ActivationPolicy::Regular,
        AppIcon::MenuBar => ActivationPolicy::Accessory,
    }
}

/// Show the app where `icon` says. With a Dock icon the app also has ⌘Tab and the menus of [`menu`].
pub fn apply(app: &AppHandle, icon: AppIcon) {
    let _ = app.set_activation_policy(policy(icon));
    tray::set_visible(app, icon != AppIcon::Dock);
}

/// The Dock icon was clicked with no window open: back to the guide while it is unfinished, else Settings.
pub fn reopen(app: &AppHandle) {
    let in_guide = app
        .try_state::<AppState>()
        .is_some_and(|s| s.settings().guide_step.is_some());
    windows::open(app, if in_guide { Window::FirstRun } else { Window::Settings });
}

/// The menus at the top of the screen while the app is in front. The items with an id are the menu bar
/// icon's own (`tray::id`), and its handler receives them. "Edit" is what makes ⌘C and ⌘V work in a window.
pub fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let item = |id: &str, key: &str, keys: Option<&str>| MenuItem::with_id(app, id, t(key), true, keys);
    let line = || PredefinedMenuItem::separator(app);
    let main = Submenu::with_items(
        app,
        t("notify.title"),
        true,
        &[
            &item(id::CAPTURE, "tray.capture", None)?,
            &line()?,
            &item(id::SETTINGS, "tray.settings", Some("Cmd+,"))?,
            &item(id::CHECK_UPDATES, "tray.check_updates", None)?,
            &line()?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &line()?,
            &item(id::QUIT, "tray.quit", Some("Cmd+Q"))?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        t("menu.edit"),
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &line()?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        t("menu.window"),
        true,
        &[&PredefinedMenuItem::close_window(app, None)?],
    )?;
    Menu::with_items(app, &[&main, &edit, &window])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_have_a_dock_icon_unless_only_the_menu_bar_is_chosen() {
        assert!(matches!(policy(AppIcon::Both), ActivationPolicy::Regular));
        assert!(matches!(policy(AppIcon::Dock), ActivationPolicy::Regular));
        assert!(matches!(policy(AppIcon::MenuBar), ActivationPolicy::Accessory));
    }
}
