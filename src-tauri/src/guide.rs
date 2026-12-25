//! The welcome guide's side of a capture: while its window is open, it shows what a capture gave.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::app::{AppState, change_settings};
use crate::flow::CaptureOutcome;
use crate::settings::GuideStep;
use crate::windows::Window;

/// Payload of the `guide-capture` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GuideCapture {
    NoModel,
    NoPermission,
    Reading,
    Cancelled,
    NoText,
    Copied { text: String },
    Failed { message: String },
}

impl GuideCapture {
    /// What the guide shows for a finished capture; `text` is what went to the clipboard.
    pub fn finished(outcome: &CaptureOutcome, text: Option<String>) -> GuideCapture {
        match outcome {
            CaptureOutcome::Cancelled => GuideCapture::Cancelled,
            CaptureOutcome::NoText => GuideCapture::NoText,
            CaptureOutcome::Copied { preview, .. } => GuideCapture::Copied {
                text: text.unwrap_or_else(|| preview.clone()),
            },
            CaptureOutcome::Failed { message } => GuideCapture::Failed {
                message: message.clone(),
            },
        }
    }
}

pub fn is_open(app: &AppHandle) -> bool {
    app.get_webview_window(Window::FirstRun.label()).is_some()
}

/// Whether the guide is where the user looks for what a capture gave: on its "Try it here" step, or in front.
/// It then shows the result itself, and no notification repeats it.
pub fn shows_captures(app: &AppHandle) -> bool {
    let Some(window) = app.get_webview_window(Window::FirstRun.label()) else {
        return false;
    };
    let step = app.try_state::<AppState>().and_then(|s| s.settings().guide_step);
    step == Some(GuideStep::Try) || window.is_focused().unwrap_or(false)
}

/// Bring the guide back in front: a question from macOS leaves it behind the other windows.
pub fn focus(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(Window::FirstRun.label()) {
        let _ = window.set_focus();
    }
}

/// Tell the guide, if it is open. The recognised text goes to that window only.
pub fn report(app: &AppHandle, event: GuideCapture) {
    if is_open(app) {
        let _ = app.emit_to(Window::FirstRun.label(), "guide-capture", event);
    }
}

/// Keep the step to come back to; `None` when the guide is over.
pub fn set_step(app: &AppHandle, step: Option<GuideStep>) {
    change_settings(app, "the welcome guide", |s| {
        let changed = s.guide_step != step;
        s.guide_step = step;
        changed
    });
}

/// The user closes the guide. Once the app is set up there is nothing left to come back for.
pub fn closed(app: &AppHandle) {
    let step = app.try_state::<AppState>().and_then(|s| s.settings().guide_step);
    if matches!(step, Some(GuideStep::Try | GuideStep::Notify)) {
        set_step(app, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_show_the_copied_text_when_a_capture_succeeds() {
        let outcome = CaptureOutcome::Copied {
            preview: "བདེ་…".into(),
            chars: 9,
        };
        let shown = GuideCapture::finished(&outcome, Some("བདེ་ལེགས།".into()));
        assert_eq!(
            shown,
            GuideCapture::Copied {
                text: "བདེ་ལེགས།".into()
            }
        );
    }

    #[test]
    fn should_name_the_state_when_sent_to_the_window() {
        let json = serde_json::to_value(GuideCapture::NoText).unwrap();
        assert_eq!(json, serde_json::json!({"state": "no_text"}));
    }
}
