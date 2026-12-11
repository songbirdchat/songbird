//! A message's notification on macOS, posted here rather than through GPUI so it carries its
//! tone as the notification's own sound (D-0325): the system then plays it, or doesn't when a
//! Focus or Do Not Disturb is on, as it does for every app. GPUI's notifications have no
//! sound, and a tone played by the app itself can't know about Focus (the API that tells,
//! `INFocusStatusCenter`, needs an entitlement Developer ID builds can't carry).
//!
//! GPUI still owns the notification centre's delegate: a press, or the Mark as read button,
//! comes back through `on_system_notification_response` with this request's identifier as the
//! tag, and `dismiss_system_notification` takes it back.

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::Bool;
use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationRequest, UNNotificationSound, UNUserNotificationCenter,
};

/// The category of a message's notification: its Mark as read button.
const MESSAGE: &str = "songbird-message";

/// What to post.
pub struct Post {
    /// The request's identifier: a newer one with the same replaces it.
    pub tag: String,
    pub title: String,
    pub body: String,
    /// The Mark as read button's action id and label, for a message.
    pub mark_read: Option<(&'static str, &'static str)>,
    /// The sound file in the bundle's resources; `None` posts it silent.
    pub sound: Option<String>,
}

/// Whether notifications can be posted here: only from an app bundle (the framework aborts
/// outside one, so a development build falls back to GPUI's).
pub fn available() -> bool {
    static IN_BUNDLE: OnceLock<bool> = OnceLock::new();
    *IN_BUNDLE.get_or_init(|| NSBundle::mainBundle().bundleIdentifier().is_some())
}

/// Posts `post`. The notification centre can wait on its service, so a thread of its own does
/// the posting, in order. Answers whether it was handed over.
pub fn post(post: Post) -> bool {
    static WORKER: OnceLock<Option<Sender<Post>>> = OnceLock::new();
    if !available() {
        return false;
    }
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = channel::<Post>();
        std::thread::Builder::new()
            .name("message-notifications".into())
            .spawn(move || {
                let center = autoreleasepool(|_| Center::new());
                for post in rx {
                    autoreleasepool(|_| center.show(&post));
                }
            })
            .ok()
            .map(|_| tx)
    });
    worker.as_ref().is_some_and(|tx| tx.send(post).is_ok())
}

struct Center {
    center: Retained<UNUserNotificationCenter>,
}

impl Center {
    fn new() -> Self {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let completion = RcBlock::new(|granted: Bool, _error: *mut NSError| {
            if !granted.as_bool() {
                log::info!("notifications aren't allowed");
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &completion,
        );
        Self { center }
    }

    fn register(&self, (id, label): (&str, &str)) {
        let action = UNNotificationAction::actionWithIdentifier_title_options(
            &NSString::from_str(id),
            &NSString::from_str(label),
            UNNotificationActionOptions::empty(),
        );
        let category =
            UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
                &NSString::from_str(MESSAGE),
                &NSArray::from_retained_slice(&[action]),
                &NSArray::new(),
                UNNotificationCategoryOptions::empty(),
            );
        self.center
            .setNotificationCategories(&NSSet::from_retained_slice(&[category]));
    }

    #[allow(
        unsafe_code,
        reason = "reading the completion's optional NSError pointer"
    )]
    fn show(&self, post: &Post) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&post.title));
        content.setBody(&NSString::from_str(&post.body));
        if let Some(action) = post.mark_read {
            // Registering again is cheap and keeps the button whatever else set categories.
            self.register(action);
            content.setCategoryIdentifier(&NSString::from_str(MESSAGE));
        }
        if let Some(file) = &post.sound {
            content.setSound(Some(&UNNotificationSound::soundNamed(&NSString::from_str(
                file,
            ))));
        }
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&post.tag),
            &content,
            None,
        );
        let completion = RcBlock::new(|error: *mut NSError| {
            // SAFETY: when non-null, `error` is a valid NSError for the callback's duration.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            if let Some(error) = unsafe { error.as_ref() } {
                log::warn!(
                    "a notification wasn't posted: {}",
                    error.localizedDescription()
                );
            }
        });
        self.center
            .addNotificationRequest_withCompletionHandler(&request, Some(&completion));
    }
}
