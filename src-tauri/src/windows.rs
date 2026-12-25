//! The three windows: welcome guide, settings (which holds "About"), software update. One of each,
//! focused when already open. Fixed size, except that settings can be made taller or shorter.
//!
//! A window is built hidden, and the page shows it once its content is drawn (`revealWindow` in
//! `ui/src/i18n.ts`), so an empty window is never seen. The pages follow the window's theme, which is the
//! system's unless the settings say otherwise.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::app::AppState;
use crate::locale::t;
use crate::settings::Theme;

#[derive(Clone, Copy)]
pub enum Window {
    FirstRun,
    Settings,
    Update,
}

impl Window {
    pub fn label(self) -> &'static str {
        match self {
            Window::FirstRun => "first-run",
            Window::Settings => "settings",
            Window::Update => "update",
        }
    }

    fn page(self) -> &'static str {
        match self {
            Window::FirstRun => "first-run.html",
            Window::Settings => "settings.html",
            Window::Update => "update.html",
        }
    }

    fn title(self) -> String {
        match self {
            Window::FirstRun => t("first_run.title"),
            Window::Settings => t("settings.title"),
            Window::Update => t("update.title"),
        }
    }

    /// Inner size in points. The guide fits every step without scrolling and stays under 640 points, what a
    /// 1280x720 screen leaves. The page of settings sets its height again, from the user's own and the
    /// screen's (`restoreHeight` in settings.ts). Update scrolls its release notes (it shrinks to fit when
    /// it has none: `fitWindow` in update.ts).
    fn size(self) -> (f64, f64) {
        match self {
            Window::FirstRun => (780.0, 590.0),
            Window::Settings => (780.0, 720.0),
            Window::Update => (520.0, 440.0),
        }
    }
}

/// The heights the settings window can be dragged between; its width stays the same. The lower one is
/// `MIN_HEIGHT` in height.ts, the upper one is beyond any screen.
const SETTINGS_HEIGHTS: (f64, f64) = (480.0, 10_000.0);

fn window_theme(theme: Theme) -> Option<tauri::Theme> {
    match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    }
}

/// Give the open windows the chosen theme; later ones are built with it.
pub fn apply_theme(app: &AppHandle, theme: Theme) {
    for w in app.webview_windows().values() {
        let _ = w.set_theme(window_theme(theme));
    }
}

/// Open the window, or focus it when it already exists. Windows are built on the main thread: the
/// callers include the capture thread and menu callbacks.
pub fn open(app: &AppHandle, which: Window) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = handle.get_webview_window(which.label()) {
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let theme = handle
            .try_state::<AppState>()
            .map_or(Theme::default(), |s| s.settings().theme);
        let (width, height) = which.size();
        let builder = WebviewWindowBuilder::new(&handle, which.label(), WebviewUrl::App(which.page().into()))
            .title(which.title())
            .inner_size(width, height)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .center()
            .visible(false)
            .theme(window_theme(theme))
            .focused(true);
        let builder = match which {
            Window::Settings => builder
                .resizable(true)
                .min_inner_size(width, SETTINGS_HEIGHTS.0)
                .max_inner_size(width, SETTINGS_HEIGHTS.1),
            _ => builder,
        };
        // No title bar: the traffic lights sit over the sidebar, or over the guide's picture.
        #[cfg(target_os = "macos")]
        let builder = match which {
            Window::FirstRun | Window::Settings => builder
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true)
                .traffic_light_position(tauri::LogicalPosition::new(20.0, 27.0)),
            _ => builder,
        };
        let built = builder.build();
        match built {
            // A tray-only app is not frontmost by itself; without this the window opens behind others.
            Ok(w) => {
                #[cfg(target_os = "macos")]
                hide_unused_window_buttons(&w);
                #[cfg(not(target_os = "macos"))]
                let _ = w;
                show_if_page_never_does(&handle, which);
            }
            Err(e) => eprintln!("tibetan-screen-ocr: cannot open the {} window: {e}", which.label()),
        }
    });
}

/// Keep the window the user is in on screen while the app leaves the Dock. macOS deactivates the app a
/// moment after the change, not during it, and other apps' windows then cover this one: bringing it back
/// at once is too early, so it is done again over the next second.
#[cfg(target_os = "macos")]
pub fn keep_in_front(app: &AppHandle, which: Window) {
    use objc2_app_kit::NSWindow;
    let handle = app.clone();
    let _ = std::thread::Builder::new().name("window-front".into()).spawn(move || {
        for wait_ms in [0, 150, 250, 400] {
            std::thread::sleep(std::time::Duration::from_millis(wait_ms));
            let main = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                let Some(w) = main.get_webview_window(which.label()) else {
                    return;
                };
                if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) {
                    return;
                }
                let _ = main.show();
                if let Ok(ptr) = w.ns_window() {
                    // SAFETY: `ns_window` is this window's live NSWindow, used here on the main thread.
                    // In front even when macOS refuses to activate the app again.
                    unsafe { &*(ptr as *const NSWindow) }.orderFrontRegardless();
                }
                let _ = w.set_focus();
            });
        }
    });
}

/// How long a page has to show its own window before it is shown anyway.
const REVEAL_FALLBACK: std::time::Duration = std::time::Duration::from_millis(1500);

/// A page that fails before drawing must not leave an invisible window behind: show it after a delay.
fn show_if_page_never_does(app: &AppHandle, which: Window) {
    let handle = app.clone();
    let _ = std::thread::Builder::new().name("window-reveal".into()).spawn(move || {
        std::thread::sleep(REVEAL_FALLBACK);
        let main = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Some(w) = main.get_webview_window(which.label())
                && !w.is_visible().unwrap_or(true)
            {
                let _ = w.show();
                let _ = w.set_focus();
            }
        });
    });
}

/// Hide the minimise and zoom buttons, which are greyed out in these windows: System Settings and the
/// usual software-update window show only the close button that works.
#[cfg(target_os = "macos")]
fn hide_unused_window_buttons(w: &tauri::WebviewWindow) {
    use objc2_app_kit::{NSWindow, NSWindowButton};
    let Ok(ptr) = w.ns_window() else {
        return;
    };
    // SAFETY: `ns_window` is this window's live NSWindow, and `open` runs this on the main thread.
    let window = unsafe { &*(ptr as *const NSWindow) };
    for kind in [NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        if let Some(button) = window.standardWindowButton(kind) {
            button.setHidden(true);
        }
    }
}
