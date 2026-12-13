//! The capture shortcut on Linux.
//!
//! - X11: the in-app recorder and `tauri-plugin-global-shortcut`, as on macOS and Windows.
//! - Wayland: apps cannot grab keys. The GlobalShortcuts portal lets the desktop pick them (`"portal"`);
//!   a desktop without that portal leaves the user to bind a command in its keyboard settings
//!   (`"system"`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use tauri::{AppHandle, Emitter};

use crate::app::start_capture;
use crate::applog;
use crate::locale::t;

/// The id of the one shortcut the app binds.
const SHORTCUT_ID: &str = "capture";

/// The event that carries the trigger the portal reports (`null` when there is none).
const TRIGGER_EVENT: &str = "portal-trigger";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    X11,
    Wayland,
}

/// Which display server the desktop session runs. `get` reads an environment variable.
pub fn session_from_env(get: impl Fn(&str) -> Option<String>) -> Session {
    let wayland_type = get("XDG_SESSION_TYPE").is_some_and(|v| v.eq_ignore_ascii_case("wayland"));
    let wayland_display = get("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    if wayland_type || wayland_display {
        Session::Wayland
    } else {
        Session::X11
    }
}

/// A Tauri accelerator ("CommandOrControl+Alt+Shift+T") as the XDG shortcuts specification writes a
/// trigger ("CTRL+ALT+SHIFT+t"): modifiers in capitals, the key as an XKB keysym name.
pub fn portal_trigger(accelerator: &str) -> String {
    let mut parts: Vec<&str> = accelerator.split('+').map(str::trim).collect();
    let key = parts.pop().unwrap_or_default();
    let mut out: Vec<String> = parts.into_iter().map(modifier).collect();
    out.push(keysym(key));
    out.join("+")
}

fn modifier(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "commandorcontrol" | "cmdorctrl" | "control" | "ctrl" => "CTRL".into(),
        "alt" | "option" => "ALT".into(),
        "shift" => "SHIFT".into(),
        "super" | "command" | "cmd" | "meta" | "win" => "LOGO".into(),
        other => other.to_ascii_uppercase(),
    }
}

fn keysym(key: &str) -> String {
    let named = match key.to_ascii_lowercase().as_str() {
        "space" => "space",
        "enter" | "return" => "Return",
        "tab" => "Tab",
        "backspace" => "BackSpace",
        "escape" | "esc" => "Escape",
        "delete" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Page_Up",
        "pagedown" => "Page_Down",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "-" => "minus",
        "=" => "equal",
        "," => "comma",
        "." => "period",
        "/" => "slash",
        ";" => "semicolon",
        "'" => "apostrophe",
        "\\" => "backslash",
        "[" => "bracketleft",
        "]" => "bracketright",
        "`" => "grave",
        _ => "",
    };
    if !named.is_empty() {
        named.to_string()
    } else if key.chars().count() == 1 {
        key.to_lowercase()
    } else {
        // F1 to F24 and anything else already spelled as a keysym.
        key.to_string()
    }
}

/// The command a desktop's keyboard settings must run to start a capture: the AppImage's own path when the
/// app runs from one, else the installed program's name.
pub fn capture_command() -> String {
    capture_command_for(std::env::var("APPIMAGE").ok().as_deref())
}

fn capture_command_for(appimage: Option<&str>) -> String {
    match appimage.filter(|p| !p.is_empty()) {
        Some(path) => format!("{} --capture", shell_quote(path)),
        None => "tibetan-screen-ocr --capture".to_string(),
    }
}

/// `word` as one shell word: left bare when it holds only plain path characters, else in single quotes
/// (a single quote inside becomes `'\''`), which keep spaces, `$`, `"` and `\` literal.
fn shell_quote(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-./+@:,=%".contains(c);
    if word.chars().all(plain) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// How the capture shortcut is set up; what the windows ask through `shortcut_support`.
const APP: u8 = 0;
const PORTAL: u8 = 1;
const SYSTEM: u8 = 2;
static SUPPORT: AtomicU8 = AtomicU8::new(APP);

/// The trigger the portal reports for the shortcut, in the portal's own words ("Ctrl+Alt+Shift+T").
static TRIGGER: Mutex<Option<String>> = Mutex::new(None);

/// `"app"`: the in-app recorder; `"portal"`: the desktop picks the keys; `"system"`: the user binds
/// [`capture_command`] in the desktop's keyboard settings.
pub fn support() -> &'static str {
    match SUPPORT.load(Ordering::SeqCst) {
        PORTAL => "portal",
        SYSTEM => "system",
        _ => "app",
    }
}

/// The trigger the portal reports; `None` until the desktop has bound the shortcut.
pub fn trigger() -> Option<String> {
    TRIGGER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_trigger(app: &AppHandle, trigger: Option<String>) {
    *TRIGGER.lock().unwrap_or_else(|e| e.into_inner()) = trigger.clone();
    let _ = app.emit(TRIGGER_EVENT, trigger);
}

/// Decide how the shortcut works on this desktop and, under Wayland with the portal, bind it. Call once the
/// app state is managed: an activation starts a capture. `preferred` is the Tauri accelerator the desktop
/// is offered as the keys to use.
pub fn start(app: &AppHandle, preferred: &str) {
    if session_from_env(|k| std::env::var(k).ok()) == Session::X11 {
        SUPPORT.store(APP, Ordering::SeqCst);
        return;
    }
    // Connecting is quick and shows nothing; the dialog the first bind opens must not hold the setup.
    match tauri::async_runtime::block_on(open()) {
        Ok((portal, session)) => {
            SUPPORT.store(PORTAL, Ordering::SeqCst);
            let app = app.clone();
            let preferred = portal_trigger(preferred);
            tauri::async_runtime::spawn(async move {
                if let Err(e) = bind_and_listen(&app, portal, session, &preferred).await {
                    applog::log(&format!("shortcut: the desktop would not bind it: {e}"));
                    SUPPORT.store(SYSTEM, Ordering::SeqCst);
                    set_trigger(&app, None);
                }
            });
        }
        Err(e) => {
            applog::log(&format!(
                "shortcut: no GlobalShortcuts portal ({e}), the user binds a command"
            ));
            SUPPORT.store(SYSTEM, Ordering::SeqCst);
        }
    }
}

type Portal = (GlobalShortcuts, ashpd::desktop::Session<GlobalShortcuts>);

async fn open() -> Result<Portal, ashpd::Error> {
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(Default::default()).await?;
    Ok((portal, session))
}

/// Ask the desktop to bind the shortcut, then start a capture on every activation.
async fn bind_and_listen(
    app: &AppHandle,
    portal: GlobalShortcuts,
    session: ashpd::desktop::Session<GlobalShortcuts>,
    preferred: &str,
) -> Result<(), ashpd::Error> {
    // Subscribed before the bind, so no activation is missed.
    let mut activated = portal.receive_activated().await?;
    let mut changed = portal.receive_shortcuts_changed().await?;
    let shortcut = NewShortcut::new(SHORTCUT_ID, t("settings.shortcut")).preferred_trigger(preferred);
    let bound = portal
        .bind_shortcuts(&session, &[shortcut], None, Default::default())
        .await?
        .response()?;
    let reported = bound
        .shortcuts()
        .iter()
        .find(|s| s.id() == SHORTCUT_ID)
        .map(|s| s.trigger_description().to_string());
    applog::log(&format!("shortcut: the desktop bound {reported:?}"));
    set_trigger(app, reported);

    let watcher = app.clone();
    tauri::async_runtime::spawn(async move {
        // The session closes when it is dropped with its connection: keep it as long as the app listens.
        let _session = session;
        while let Some(update) = changed.next().await {
            if let Some(s) = update.shortcuts().iter().find(|s| s.id() == SHORTCUT_ID) {
                set_trigger(&watcher, Some(s.trigger_description().to_string()));
            }
        }
    });
    while let Some(event) = activated.next().await {
        if event.shortcut_id() == SHORTCUT_ID {
            start_capture(app);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string())
    }

    #[test]
    fn should_detect_wayland_when_session_type_says_so() {
        assert_eq!(
            session_from_env(env(&[("XDG_SESSION_TYPE", "wayland")])),
            Session::Wayland
        );
    }

    #[test]
    fn should_detect_wayland_when_only_wayland_display_is_set() {
        assert_eq!(
            session_from_env(env(&[("WAYLAND_DISPLAY", "wayland-0")])),
            Session::Wayland
        );
    }

    #[test]
    fn should_detect_x11_when_neither_is_set() {
        assert_eq!(session_from_env(env(&[])), Session::X11);
        assert_eq!(
            session_from_env(env(&[("XDG_SESSION_TYPE", "x11"), ("WAYLAND_DISPLAY", "")])),
            Session::X11
        );
    }

    #[test]
    fn should_convert_the_default_shortcut_when_asking_the_portal() {
        assert_eq!(portal_trigger("CommandOrControl+Alt+Shift+T"), "CTRL+ALT+SHIFT+t");
        assert_eq!(portal_trigger("Super+Shift+O"), "LOGO+SHIFT+o");
    }

    #[test]
    fn should_spell_named_keys_as_keysyms_when_asking_the_portal() {
        assert_eq!(portal_trigger("Control+Space"), "CTRL+space");
        assert_eq!(portal_trigger("Alt+F5"), "ALT+F5");
        assert_eq!(portal_trigger("Control+Alt+,"), "CTRL+ALT+comma");
        assert_eq!(portal_trigger("Control+5"), "CTRL+5");
    }

    #[test]
    fn should_name_the_appimage_when_capture_runs_from_one() {
        assert_eq!(
            capture_command_for(Some("/home/me/Tibetan.AppImage")),
            "/home/me/Tibetan.AppImage --capture"
        );
    }

    #[test]
    fn should_quote_the_appimage_path_when_it_has_a_space() {
        assert_eq!(
            capture_command_for(Some("/home/me/My Apps/Tibetan.AppImage")),
            "'/home/me/My Apps/Tibetan.AppImage' --capture"
        );
    }

    #[test]
    fn should_keep_the_appimage_path_one_word_when_it_has_shell_characters() {
        assert_eq!(
            capture_command_for(Some("/home/me/it's $HOME \"x\"/T.AppImage")),
            "'/home/me/it'\\''s $HOME \"x\"/T.AppImage' --capture"
        );
    }

    #[test]
    fn should_name_the_installed_program_when_not_run_from_an_appimage() {
        assert_eq!(capture_command_for(None), "tibetan-screen-ocr --capture");
        assert_eq!(capture_command_for(Some("")), "tibetan-screen-ocr --capture");
    }
}
