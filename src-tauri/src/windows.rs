//! The three windows: first run, settings, about. Fixed size, one of each, focused when already open.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::locale::t;

#[derive(Clone, Copy)]
pub enum Window {
    FirstRun,
    Settings,
    About,
}

impl Window {
    fn label(self) -> &'static str {
        match self {
            Window::FirstRun => "first-run",
            Window::Settings => "settings",
            Window::About => "about",
        }
    }

    fn page(self) -> &'static str {
        match self {
            Window::FirstRun => "first-run.html",
            Window::Settings => "settings.html",
            Window::About => "about.html",
        }
    }

    fn title(self) -> String {
        match self {
            Window::FirstRun => t("first_run.title"),
            Window::Settings => t("settings.title"),
            Window::About => t("about.title"),
        }
    }

    /// Inner size in points. Settings and first run fit their content without scrolling at the default
    /// text size (checked with a download in progress); about scrolls only with both licences open.
    fn size(self) -> (f64, f64) {
        match self {
            Window::FirstRun => (520.0, 560.0),
            Window::Settings => (760.0, 600.0),
            Window::About => (460.0, 600.0),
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
                if matches!(which, Window::Settings) {
                    hide_unused_window_buttons(&w);
                }
                let _ = w.set_focus();
            }
            Err(e) => eprintln!("tibetan-screen-ocr: cannot open the {} window: {e}", which.label()),
        }
    });
}

/// Hide the minimise and zoom buttons, which a fixed-size settings window greys out: System Settings
/// shows only the close button that works.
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
