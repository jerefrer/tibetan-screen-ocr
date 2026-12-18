//! The menu bar icon and its menu.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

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
    pub const AUTO_INSTALL: &str = "auto-install";
    pub const INSTALL_UPDATE: &str = "install-update";
    pub const OPEN_LOGS: &str = "open-logs";
    pub const ABOUT: &str = "about";
    pub const QUIT: &str = "quit";
}

/// How long each frame of the loading/reading animation stays on screen.
const FRAME_INTERVAL: Duration = Duration::from_millis(500);

/// The engine state the tray currently shows, and whether an animation thread is running.
static SHOWN_STATE: AtomicU8 = AtomicU8::new(STOPPED);
static ANIMATING: AtomicBool = AtomicBool::new(false);
const STOPPED: u8 = 0;
const LOADING: u8 = 1;
const READY: u8 = 2;
const BUSY: u8 = 3;

fn encode(state: EngineState) -> u8 {
    match state {
        EngineState::Stopped => STOPPED,
        EngineState::Loading => LOADING,
        EngineState::Ready => READY,
        EngineState::Busy => BUSY,
    }
}

fn decode(code: u8) -> EngineState {
    match code {
        LOADING => EngineState::Loading,
        READY => EngineState::Ready,
        BUSY => EngineState::Busy,
        _ => EngineState::Stopped,
    }
}

/// While the engine loads or reads, the capture corners blink: frames alternate between solid and
/// faded corners around a solid letter.
fn is_animated(state: EngineState) -> bool {
    matches!(state, EngineState::Loading | EngineState::Busy)
}

/// The icon's colour. macOS tints a template icon for the menu bar itself; Windows shows it as drawn, so a
/// black icon disappears on a dark taskbar.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ink {
    Black,
    White,
}

fn icon_bytes(state: EngineState, frame: u32, ink: Ink) -> &'static [u8] {
    let (black, white): (&'static [u8], &'static [u8]) = match state {
        EngineState::Stopped => (
            include_bytes!("../icons/tray-stopped.png"),
            include_bytes!("../icons/tray-stopped-white.png"),
        ),
        EngineState::Ready => (
            include_bytes!("../icons/tray-ready.png"),
            include_bytes!("../icons/tray-ready-white.png"),
        ),
        EngineState::Loading | EngineState::Busy if frame.is_multiple_of(2) => (
            include_bytes!("../icons/tray-busy-a.png"),
            include_bytes!("../icons/tray-busy-a-white.png"),
        ),
        EngineState::Loading | EngineState::Busy => (
            include_bytes!("../icons/tray-busy-b.png"),
            include_bytes!("../icons/tray-busy-b-white.png"),
        ),
    };
    match ink {
        Ink::Black => black,
        Ink::White => white,
    }
}

/// The ink for a taskbar whose `SystemUsesLightTheme` value is `light` (1 light, 0 dark). Windows before
/// 10 1903 has no such value, and its taskbar is always dark.
#[cfg_attr(not(windows), allow(dead_code))]
fn ink_for_taskbar(light: Option<u32>) -> Ink {
    if light == Some(1) { Ink::Black } else { Ink::White }
}

/// The registry key holding the taskbar's theme.
#[cfg(windows)]
const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Read each time the icon is drawn; `follow_taskbar_theme` redraws it when the theme changes.
#[cfg(windows)]
fn ink() -> Ink {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let key = wide(PERSONALIZE_KEY);
    let value = wide("SystemUsesLightTheme");
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: NUL-terminated names, and a DWORD buffer whose size is passed with it.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut data).cast(),
            &mut size,
        )
    };
    ink_for_taskbar((status == 0).then_some(data))
}

#[cfg(not(windows))]
fn ink() -> Ink {
    Ink::Black
}

/// Redraw the icon whenever the taskbar's theme changes, so it never stays black on a newly dark taskbar.
/// The app may have no window open, so it watches the registry value rather than a window message.
#[cfg(windows)]
fn follow_taskbar_theme(app: AppHandle) {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RegCloseKey, RegNotifyChangeKeyValue,
        RegOpenKeyExW,
    };
    let _ = std::thread::Builder::new().name("tray-theme".into()).spawn(move || {
        let path = wide(PERSONALIZE_KEY);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: a NUL-terminated path and a valid out-pointer.
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_NOTIFY, &mut key) } != 0 {
            return;
        }
        // SAFETY: `key` is open; a synchronous call blocks until a value under it is written.
        while unsafe { RegNotifyChangeKeyValue(key, 0, REG_NOTIFY_CHANGE_LAST_SET, std::ptr::null_mut(), 0) } == 0 {
            let state = decode(SHOWN_STATE.load(Ordering::SeqCst));
            // A blinking icon picks up the new ink at its next frame.
            if !is_animated(state) {
                show(&app, state, 0);
            }
        }
        // SAFETY: opened above and no longer used.
        unsafe { RegCloseKey(key) };
    });
}

fn icon(state: EngineState, frame: u32) -> Image<'static> {
    Image::from_bytes(icon_bytes(state, frame, ink())).expect("tray icons are valid PNGs")
}

fn show(app: &AppHandle, state: EngineState, frame: u32) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_icon_templated(Some(icon(state, frame)));
    }
}

/// Run the blink until the engine leaves the loading/reading states. Only one thread animates; a
/// state change that lands while it is stopping restarts it.
fn animate(app: AppHandle) {
    if ANIMATING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let mut frame = 1;
        loop {
            std::thread::sleep(FRAME_INTERVAL);
            let state = decode(SHOWN_STATE.load(Ordering::SeqCst));
            if !is_animated(state) {
                ANIMATING.store(false, Ordering::SeqCst);
                if is_animated(decode(SHOWN_STATE.load(Ordering::SeqCst))) {
                    animate(app);
                }
                return;
            }
            show(&app, state, frame);
            frame = frame.wrapping_add(1);
        }
    });
}

/// The check items, kept so the menu can mirror the settings after any change.
#[derive(Clone)]
pub struct TrayItems {
    unicode: CheckMenuItem<tauri::Wry>,
    wylie: CheckMenuItem<tauri::Wry>,
    keep_lines: CheckMenuItem<tauri::Wry>,
    auto_install: CheckMenuItem<tauri::Wry>,
}

impl TrayItems {
    /// Format items are mutually exclusive; "keep line breaks" is the opposite of `join_lines`.
    pub fn sync(&self, s: &Settings) {
        let _ = self.unicode.set_checked(!s.wylie);
        let _ = self.wylie.set_checked(s.wylie);
        let _ = self.keep_lines.set_checked(!s.join_lines);
        let _ = self.auto_install.set_checked(s.installs_updates_automatically());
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
        auto_install: check(
            id::AUTO_INSTALL,
            "tray.auto_install",
            settings.installs_updates_automatically(),
        )?,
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
        )?)
        .item(&items.auto_install);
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
        .item(&MenuItem::with_id(
            app,
            id::QUIT,
            t("tray.quit"),
            true,
            QUIT_ACCELERATOR,
        )?)
        .build()?;
    Ok((menu, items))
}

/// ⌘Q beside Quit, as every Mac menu shows it. Windows rejects a Command modifier, which stopped the
/// app from starting there, and its tray menus show no shortcuts anyway.
#[cfg(target_os = "macos")]
const QUIT_ACCELERATOR: Option<&str> = Some("Cmd+Q");
#[cfg(not(target_os = "macos"))]
const QUIT_ACCELERATOR: Option<&str> = None;

/// The menu itself, kept so an item can be added to it once an update is ready.
struct TrayMenu(Menu<tauri::Wry>);

/// Put the "restart to update" item right after "Install updates automatically" (or relabel it when
/// present).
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
    let after_auto = menu
        .items()
        .ok()
        .and_then(|all| all.iter().position(|i| i.id().as_ref() == id::AUTO_INSTALL))
        .map_or(0, |at| at + 1);
    let _ = menu.insert(&item, after_auto);
}

pub fn build(app: &AppHandle, settings: &Settings) -> tauri::Result<()> {
    let (menu, items) = build_menu(app, settings, None)?;
    app.manage(items);
    app.manage(TrayMenu(menu.clone()));
    TrayIconBuilder::with_id(TRAY_ID)
        .icon_templated(icon(EngineState::Stopped, 0))
        .menu(&menu)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .build(app)?;
    #[cfg(windows)]
    follow_taskbar_theme(app.clone());
    Ok(())
}

/// Switch the tray icon to the one for the engine's state, blinking while it loads or reads.
pub fn set_state(app: &AppHandle, s: EngineState) {
    SHOWN_STATE.store(encode(s), Ordering::SeqCst);
    show(app, s, 0);
    if is_animated(s) {
        animate(app.clone());
    }
}

fn on_menu(app: &AppHandle, menu_id: &str) {
    match menu_id {
        // The engine is stopped on `RunEvent::Exit`, which `exit` leads to.
        id::QUIT => app.exit(0),
        id::CAPTURE => crate::app::start_capture(app),
        id::FORMAT_UNICODE | id::FORMAT_WYLIE | id::KEEP_LINES | id::AUTO_INSTALL => {
            crate::app::apply_menu_choice(app, menu_id)
        }
        id::OPEN_LOGS => {
            if let Some(dir) = log_path().parent() {
                let _ = crate::open::open(dir);
            }
        }
        id::ABOUT => windows::open(app, Window::About),
        id::SETTINGS => windows::open(app, Window::Settings),
        id::CHECK_UPDATES => crate::updates::check_now(app.clone()),
        id::INSTALL_UPDATE => crate::updates::install_and_restart(app, false),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [EngineState; 4] = [
        EngineState::Stopped,
        EngineState::Loading,
        EngineState::Ready,
        EngineState::Busy,
    ];

    #[test]
    fn should_alternate_frames_when_engine_is_loading_or_reading() {
        for state in [EngineState::Loading, EngineState::Busy] {
            assert!(is_animated(state));
            assert_ne!(icon_bytes(state, 0, Ink::Black), icon_bytes(state, 1, Ink::Black));
            assert_eq!(icon_bytes(state, 0, Ink::Black), icon_bytes(state, 2, Ink::Black));
        }
    }

    #[test]
    fn should_keep_one_icon_when_engine_is_stopped_or_ready() {
        for state in [EngineState::Stopped, EngineState::Ready] {
            assert!(!is_animated(state));
            assert_eq!(icon_bytes(state, 0, Ink::Black), icon_bytes(state, 1, Ink::Black));
        }
        assert_ne!(
            icon_bytes(EngineState::Stopped, 0, Ink::Black),
            icon_bytes(EngineState::Ready, 0, Ink::Black)
        );
    }

    #[test]
    fn should_draw_every_icon_in_white_when_ink_is_white() {
        for state in ALL {
            for frame in 0..2 {
                let white = image::load_from_memory(icon_bytes(state, frame, Ink::White))
                    .unwrap()
                    .to_rgba8();
                let black = image::load_from_memory(icon_bytes(state, frame, Ink::Black))
                    .unwrap()
                    .to_rgba8();
                assert!(white.pixels().filter(|p| p[3] > 0).all(|p| p.0[..3] == [255, 255, 255]));
                let alpha = |i: &image::RgbaImage| i.pixels().map(|p| p[3]).collect::<Vec<_>>();
                assert_eq!(
                    alpha(&white),
                    alpha(&black),
                    "{state:?} frame {frame} has another shape"
                );
            }
        }
    }

    #[test]
    fn should_use_white_ink_when_the_taskbar_is_dark() {
        assert_eq!(ink_for_taskbar(Some(0)), Ink::White);
    }

    #[test]
    fn should_use_black_ink_when_the_taskbar_is_light() {
        assert_eq!(ink_for_taskbar(Some(1)), Ink::Black);
    }

    #[test]
    fn should_use_white_ink_when_windows_does_not_say() {
        // Before Windows 10 1903 the taskbar was always dark, and the value did not exist.
        assert_eq!(ink_for_taskbar(None), Ink::White);
    }
}
