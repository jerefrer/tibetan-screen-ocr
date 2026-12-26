//! macOS's notifications: the permission to show them, and sending them.
//!
//! Both go through `UNUserNotificationCenter`. Tauri's plugin sends through the older `NSUserNotification`,
//! and macOS drops everything an app sends that way, without an error, once the app has used the newer one.

use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationSettings, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use serde::Serialize;

use crate::applog;

/// What the app asks for. The sounds are its own (`feedback.rs`), but the switch belongs in System Settings.
const OPTIONS: UNAuthorizationOptions = UNAuthorizationOptions::Alert.union(UNAuthorizationOptions::Sound);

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
fn center() -> Option<Retained<UNUserNotificationCenter>> {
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
    center.requestAuthorizationWithOptions_completionHandler(OPTIONS, &done);
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the class does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "TSONotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Without this macOS shows nothing while the app is in front, as it is with Settings open.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            present: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            present.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }
    }
);

/// Let notifications show while the app is in front too. Call it once, when the app starts.
pub fn start() {
    let Some(center) = center() else {
        return;
    };
    // SAFETY: a plain `init` on a class without instance variables.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The centre keeps a weak reference: the delegate has to live as long as the app.
    std::mem::forget(delegate);
}

/// Show a notification. If the user was never asked, macOS asks now, and it shows once they accept.
/// Returns at once; a refusal or a failure goes to the app log.
pub fn send(title: &str, body: &str) {
    let Some(center) = center() else {
        return;
    };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    // A new identifier each time: the same one would replace the previous notification.
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let id = format!("{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let request =
        UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&id), &content, None);
    let sender = center.clone();
    let answered = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
        if !granted.as_bool() {
            applog::log("notification: not shown, macOS says they are off for this app");
            return;
        }
        let added = RcBlock::new(|error: *mut NSError| {
            // SAFETY: null, or a live error for the length of the call.
            if let Some(error) = unsafe { error.as_ref() } {
                applog::log(&format!("notification: not shown: {}", error.localizedDescription()));
            }
        });
        sender.addNotificationRequest_withCompletionHandler(&request, Some(&added));
    });
    center.requestAuthorizationWithOptions_completionHandler(OPTIONS, &answered);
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
