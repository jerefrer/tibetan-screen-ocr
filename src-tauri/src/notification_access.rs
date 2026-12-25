//! macOS's permission to show notifications: what the user answered, and the question itself. The first
//! notification would make macOS ask by itself, but without telling the app the answer.

use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_foundation::{NSBundle, NSError};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSettings, UNUserNotificationCenter,
};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationAccess {
    Unasked,
    Allowed,
    Denied,
}

impl From<UNAuthorizationStatus> for NotificationAccess {
    fn from(status: UNAuthorizationStatus) -> Self {
        match status {
            UNAuthorizationStatus::NotDetermined => NotificationAccess::Unasked,
            UNAuthorizationStatus::Denied => NotificationAccess::Denied,
            _ => NotificationAccess::Allowed,
        }
    }
}

/// The system aborts a process that asks for the centre outside an app bundle, as `cargo run` is.
fn center() -> Option<objc2::rc::Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

/// What the user has answered so far. Waits for the system: not for the main thread.
pub fn status() -> NotificationAccess {
    let Some(center) = center() else {
        return NotificationAccess::Unasked;
    };
    let (tx, rx) = mpsc::channel();
    let answer = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the system passes live settings for the length of the call.
        let status = unsafe { settings.as_ref() }.authorizationStatus();
        let _ = tx.send(status.into());
    });
    center.getNotificationSettingsWithCompletionHandler(&answer);
    rx.recv_timeout(Duration::from_secs(2))
        .unwrap_or(NotificationAccess::Unasked)
}

/// Have macOS ask. It does so once; [`status`] then tells the answer.
pub fn request() {
    let Some(center) = center() else {
        return;
    };
    let done = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
    let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
    center.requestAuthorizationWithOptions_completionHandler(options, &done);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_only_count_an_explicit_refusal_as_denied() {
        assert_eq!(
            NotificationAccess::from(UNAuthorizationStatus::NotDetermined),
            NotificationAccess::Unasked
        );
        assert_eq!(
            NotificationAccess::from(UNAuthorizationStatus::Denied),
            NotificationAccess::Denied
        );
        assert_eq!(
            NotificationAccess::from(UNAuthorizationStatus::Provisional),
            NotificationAccess::Allowed
        );
    }
}
