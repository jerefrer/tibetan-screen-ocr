//! The four windows: first run, settings, about, software update. Fixed size, one of each, focused when already open.
//!
//! A window is built hidden and in the light theme (the pages have no dark theme), and the page shows it
//! once its content is drawn (`revealWindow` in `ui/src/i18n.ts`). Otherwise macOS paints an empty window
//! in the system's dark appearance first and the page replaces it a moment later.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::locale::t;

#[derive(Clone, Copy)]
pub enum Window {
    FirstRun,
    Settings,
    About,
    Update,
}

impl Window {
    fn label(self) -> &'static str {
        match self {
            Window::FirstRun => "first-run",
            Window::Settings => "settings",
            Window::About => "about",
            Window::Update => "update",
        }
    }

    fn page(self) -> &'static str {
        match self {
            Window::FirstRun => "first-run.html",
            Window::Settings => "settings.html",
            Window::About => "about.html",
            Window::Update => "update.html",
        }
    }

    fn title(self) -> String {
        match self {
            Window::FirstRun => t("first_run.title"),
            Window::Settings => t("settings.title"),
            Window::About => t("about.title"),
            Window::Update => t("update.title"),
        }
    }

    /// Inner size in points. Settings and first run fit their content without scrolling at the default
    /// text size (checked with a download in progress); about scrolls only with both licences open, and
    /// update scrolls its release notes (and shrinks to fit when it has none: `fitWindow` in update.ts).
    fn size(self) -> (f64, f64) {
        match self {
            Window::FirstRun => (520.0, 560.0),
            Window::Settings => (760.0, 600.0),
            Window::About => (460.0, 600.0),
            Window::Update => (520.0, 440.0),
        }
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
        let (width, height) = which.size();
        let builder = WebviewWindowBuilder::new(&handle, which.label(), WebviewUrl::App(which.page().into()))
            .title(which.title())
            .inner_size(width, height)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .center()
            .visible(false)
            .theme(Some(tauri::Theme::Light))
            .focused(true);
        // Settings looks like System Settings: no title bar, the traffic lights over the sidebar.
        #[cfg(target_os = "macos")]
        let builder = match which {
            Window::Settings => builder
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
                if matches!(which, Window::Settings | Window::Update) {
                    hide_unused_window_buttons(&w);
                }
                #[cfg(not(target_os = "macos"))]
                let _ = w;
                show_if_page_never_does(&handle, which);
            }
            Err(e) => eprintln!("tibetan-screen-ocr: cannot open the {} window: {e}", which.label()),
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

/// Hide the minimise and zoom buttons, which a fixed-size window greys out: System Settings and the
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
