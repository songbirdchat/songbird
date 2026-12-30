//! The state screens show, kept by the core as [`Observable`]s ("a snapshot plus a
//! stream of changes"): the chat list, the settings, this account's profile and the saved
//! contacts. They exist before there is an account (empty, the defaults), so a screen can
//! subscribe at launch.
//!
//! The chat list is rebuilt from the store on the actor after anything that may change it,
//! coalesced: a burst of arriving messages rebuilds it once.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;

use crate::chats::ChatItem;
use crate::contacts::SavedContact;
use crate::conversation::Conversation;
use crate::observable::Observable;
use crate::profile::MyProfile;
use crate::settings::Settings;

/// How long a rebuild waits for more changes to come with it.
const COALESCE: Duration = Duration::from_millis(40);

/// The screens' state.
#[derive(Debug)]
pub(crate) struct Views {
    /// The chats, pinned first then most recent, requests and archived included (the screen
    /// filters by its view).
    pub(crate) chats: Observable<Vec<ChatItem>>,
    /// Every setting.
    pub(crate) settings: Observable<Settings>,
    /// This account's profile.
    pub(crate) profile: Observable<MyProfile>,
    /// The saved contacts, A–Z.
    pub(crate) contacts: Observable<Vec<SavedContact>>,
    /// The last sync problem, in words (`None` once a sync passes).
    pub(crate) sync_problem: Observable<Option<String>>,
    /// The conversation a screen has open.
    pub(crate) conversation: Observable<Conversation>,
    /// The call history, newest first.
    pub(crate) calls: Observable<Vec<crate::calls_log::CallRecord>>,
    /// Whether the app is in front (a chat open in front isn't notified).
    pub(crate) focus: crate::notify::Focus,
    /// Whether the link in use is mobile or metered (auto-download).
    pub(crate) metered: crate::autoload::Metered,
    /// The key log contradicted itself this session (security notices).
    pub(crate) key_log_forked: Observable<bool>,
    /// File messages on their way.
    pub(crate) uploads: crate::uploads::Uploads,
    /// Backups (`backup.rs`).
    pub(crate) backup: Observable<crate::backup::BackupStatus>,
    /// The transfer to a new phone.
    pub(crate) transfer: Observable<crate::backup::TransferState>,
    /// The history coming from the main phone to this device, just linked.
    pub(crate) history: Observable<crate::history::HistoryState>,
    /// The plan as last read (`plans.rs`).
    pub(crate) plan: Observable<crate::plans::Entitlement>,
    /// The user's presence and their contacts' (`presence.rs`).
    pub(crate) presence: Arc<crate::presence::Presence>,
    /// What the sticker tray shows.
    pub(crate) stickers: Observable<crate::sticker_shelf::StickerShelf>,
    /// The app lock's guesses and when the app went away (`applock.rs`).
    pub(crate) app_lock: crate::applock::AppLock,
    /// The profiles being asked for (`lookup.rs`).
    pub(crate) lookups: crate::lookup::Lookups,
    /// What asks for private groups' notifications to be looked at (`group_wakes.rs`).
    pub(crate) wakes: crate::group_wakes::Wakes,
    dirty: Notify,
}

impl Views {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            chats: Observable::new(Vec::new()),
            settings: Observable::new(Settings::default()),
            profile: Observable::new(MyProfile::default()),
            contacts: Observable::new(Vec::new()),
            stickers: Observable::new(crate::sticker_shelf::StickerShelf::default()),
            sync_problem: Observable::new(None),
            conversation: Observable::new(Conversation::default()),
            calls: Observable::new(Vec::new()),
            focus: crate::notify::Focus::default(),
            metered: crate::autoload::Metered::default(),
            key_log_forked: Observable::new(false),
            uploads: crate::uploads::Uploads::default(),
            backup: Observable::new(crate::backup::BackupStatus::default()),
            transfer: Observable::new(crate::backup::TransferState::default()),
            history: Observable::new(crate::history::HistoryState::default()),
            plan: Observable::new(crate::plans::Entitlement::default()),
            presence: Arc::new(crate::presence::Presence::new()),
            app_lock: crate::applock::AppLock::default(),
            lookups: crate::lookup::Lookups::default(),
            wakes: crate::group_wakes::Wakes::default(),
            dirty: Notify::new(),
        })
    }

    /// Asks for the chat list to be rebuilt soon.
    pub(crate) fn touch(&self) {
        self.dirty.notify_one();
    }

    /// Waits until the chat list should be rebuilt (coalescing a burst).
    pub(crate) async fn wait_dirty(&self) {
        self.dirty.notified().await;
        tokio::time::sleep(COALESCE).await;
    }

    /// Back to the state of a device with no account.
    pub(crate) fn reset(&self) {
        self.chats.set(Vec::new());
        self.settings.set(Settings::default());
        self.profile.set(MyProfile::default());
        self.contacts.set(Vec::new());
        self.stickers
            .set(crate::sticker_shelf::StickerShelf::default());
        self.sync_problem.set(None);
        self.conversation.set(Conversation::default());
        self.calls.set(Vec::new());
        self.key_log_forked.set(false);
        self.uploads.reset();
        self.backup.set(crate::backup::BackupStatus::default());
        self.history.set(crate::history::HistoryState::default());
        self.plan.set(crate::plans::Entitlement::default());
        self.presence.stop();
        self.app_lock.reset();
        self.lookups.reset();
    }
}
