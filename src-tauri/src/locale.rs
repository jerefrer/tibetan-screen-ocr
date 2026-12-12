//! UI strings for the Rust side. English only for now; the same file feeds the web UI.

use std::collections::HashMap;
use std::sync::OnceLock;

fn strings() -> &'static HashMap<String, String> {
    static STRINGS: OnceLock<HashMap<String, String>> = OnceLock::new();
    STRINGS.get_or_init(|| {
        serde_json::from_str(include_str!("../../ui/locales/en.json")).expect("ui/locales/en.json is valid")
    })
}

/// Every string, as the JSON object the web windows read.
pub fn all() -> serde_json::Value {
    serde_json::to_value(strings()).expect("strings serialize")
}

/// The string for `key`; the key itself when it has no translation.
pub fn t(key: &str) -> String {
    strings().get(key).cloned().unwrap_or_else(|| key.to_string())
}

/// Like `t`, with each `{name}` placeholder replaced by its value in `vars`.
pub fn t_with(key: &str, vars: &[(&str, &str)]) -> String {
    vars.iter().fold(t(key), |text, (name, value)| {
        text.replace(&format!("{{{name}}}"), value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key the Rust code passes to `t` / `t_with`.
    const RUST_KEYS: &[&str] = &[
        "tray.capture",
        "tray.format_unicode",
        "tray.format_wylie",
        "tray.keep_lines",
        "tray.settings",
        "tray.check_updates",
        "tray.auto_install",
        "tray.install_update",
        "tray.open_logs",
        "tray.about",
        "tray.quit",
        "about.title",
        "first_run.title",
        "settings.title",
        "update.title",
        "pill.reading",
        "sound.screenshot",
        "sound.drop1",
        "sound.drop2",
        "sound.drop3",
        "sound.drop4",
        "sound.balloon",
        "sound.deny",
        "sound.buzz",
        "sound.import_format",
        "sound.import_format_wav",
        "sound.import_too_large",
        "sound.import_too_long",
        "sound.import_not_audio",
        "sound.import_failed",
        "notify.title",
        "notify.copied",
        "notify.no_text",
        "notify.failed",
        "notify.grant_screen_recording",
        "notify.shortcut_failed",
        "notify.update_failed",
        "notify.updated",
        "error.server",
        "error.screencapture_run",
        "error.screencapture_failed",
    ];

    #[test]
    fn should_return_key_when_translation_missing() {
        assert_eq!(t("no.such.key"), "no.such.key");
    }

    #[test]
    fn should_fill_placeholders_when_vars_given() {
        let s = t_with("tray.install_update", &[("version", "1.2.3")]);
        assert_eq!(s, "Restart to update to 1.2.3");
    }

    #[test]
    fn should_define_every_key_used_by_rust() {
        for key in RUST_KEYS {
            assert_ne!(t(key), *key, "missing in ui/locales/en.json: {key}");
        }
    }

    #[test]
    fn should_list_every_literal_key_passed_to_t_in_sources() {
        let sources = [
            include_str!("tray.rs"),
            include_str!("app.rs"),
            include_str!("capture.rs"),
            include_str!("windows.rs"),
            include_str!("commands.rs"),
            include_str!("updates.rs"),
        ];
        for src in sources {
            for call in ["t(\"", "t_with(\""] {
                for (at, _) in src.match_indices(call) {
                    // Skip `expect("…")`, `format("…")` and the like: only a bare call to `t`/`t_with`.
                    let before = src[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                        continue;
                    }
                    let key = src[at + call.len()..].split('"').next().unwrap();
                    assert!(RUST_KEYS.contains(&key), "{key} is used but not in RUST_KEYS");
                }
            }
        }
    }
}
