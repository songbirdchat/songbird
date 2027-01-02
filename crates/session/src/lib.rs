//! The client core: one per process, started by the app at launch, with or without
//! a screen. SwiftUI and Compose reach it through `songbird-ffi`; GPUI uses it directly.
//!
//! - [`Core`] owns the tokio runtime the core's work runs on, the vault (sealed with the
//!   platform's vault key) and, once there is an account, its session;
//! - the session is app-core's one `Messenger`, run as an [`Actor`] on a thread of its own
//!   (its futures aren't `Send`), the [`Delivery`] connection, and the call controller
//!   ([`Calls`]), which joins rooms through [`CallMedia`] when the process has one;
//! - [`Http`] is the core's one HTTP client: hyper over rustls on aws-lc-rs, never OpenSSL;
//! - [`Observable`] is how the core shows state: a snapshot now and a stream of changes,
//!   which Swift sees as an `AsyncSequence`, Kotlin as a `Flow` and GPUI as itself;
//! - [`Platform`] is what the core asks of the app: only what the platform alone can do.

mod account;
mod actor;
mod answers;
mod applock;
mod applog;
mod autoload;
mod backup;
mod calls;
mod calls_log;
mod chats;
mod codes;
mod contacts;
mod conversation;
mod core;
mod crash;
mod delivery;
mod emoji_use;
mod endpoint;
pub mod gif_shelf;
mod group_wakes;
mod groups;
mod help;
mod history;
mod http;
mod kv;
mod leaving;
mod link;
mod live;
mod lookup;
mod mailbox_keys;
mod maps;
mod media;
mod net;
mod notify;
mod observable;
mod onboarding;
mod outbox;
mod pack_making;
mod pass;
mod plans;
mod platform;
mod prefs;
mod presence;
mod preview;
mod profile;
mod push;
mod records;
mod reports;
mod scenes;
mod security;
mod services;
mod settings;
/// Personal sounds on this installation.
pub mod sounds;
mod sticker_making;
mod sticker_shelf;
mod stickers;
mod storelock;
pub mod stories;
mod supervision;
mod tls;
mod tokens;
mod uploads;
mod usage;
mod vault;
mod views;
mod wire;

pub use crate::account::RegisterError;
pub use crate::actor::{Actor, Stopped};
pub use crate::applock::{FREE_TRIES, LockStatus, PASSCODE_DIGITS, Unlock};
pub use crate::applog::{install_app_log, support_log};
pub use crate::backup::{
    BackupConfig, BackupDestination, BackupDone, BackupFrequency, BackupProblemKind,
    BackupProgress, BackupStatus, NextcloudAccount, RestoreSummary, S3Account, TransferState,
};
pub use crate::calls::{
    CallError, CallMedia, CallPhase, CallState, Calls, EndReason, KeySource, LinkCall,
    LiveElsewhere, LobbyGuest, MediaError, MediaOptions, Participant, Room, RoomEvent,
};
pub use crate::calls_log::{CallDirection, CallLinkInfo, CallRecord, MAX_HISTORY, MAX_LINK_NAME};
pub use crate::chats::MAX_LIST_CHARS;
pub use crate::chats::{
    CHAT_THEMES, ChatItem, ChatKind, ChatState, MAX_PINNED, MUTED_ALWAYS, SearchHit,
};
pub use crate::codes::{Scanned as ScannedCode, parse as parse_code, safety_code, safety_matches};
pub use crate::contacts::{DEFAULT_GROUPS, Safety, SavedContact};
pub use crate::contacts::{MAX_NAME_CHARS as MAX_CONTACT_NAME_CHARS, MAX_NOTES_CHARS};
pub use crate::conversation::{
    AlbumPlace, Conversation, InlinePicture, LinkCard, LiveState, LocationAnswer, LocationReply,
    MessageBody, MessageItem, PollOption, QuoteItem, ReactionItem, Rsvp, preview,
};
pub use crate::conversation::{MAX_OPTIONS, MAX_PAGE, MAX_QUESTION_CHARS, MAX_TEXT_CHARS};
pub use crate::core::{
    Account, Config, Core, CoreError, CoreEvent, Failure, Lifecycle, Runs, StartError,
};
pub use crate::delivery::{Delivery, Link, PROXY_WEB_DOMAINS, proxy_address};
pub use crate::endpoint::{Endpoint, EndpointError};
pub use crate::group_wakes::next_look;
pub use crate::groups::{Change, GroupInfo, GroupKeyReview, GroupPolicy, Member, WayBack};
pub use crate::groups::{
    MAX_ABOUT_CHARS as MAX_GROUP_ABOUT_CHARS, MAX_START_MEMBERS,
    MAX_TITLE_CHARS as MAX_GROUP_TITLE_CHARS,
};
pub use crate::help::{Article, help_article, search_help};
pub use crate::history::HistoryState;
#[cfg(feature = "benchmark-meter")]
pub use crate::http::Request as MeterRequest;
pub use crate::http::{Http, HttpError};
pub use crate::leaving::{Factors, PasskeyRegistration};
pub use crate::link::{
    DeviceInfo, LINK_SCHEME, LinkStep, MAX_DEVICE_NAME_CHARS, PasskeyAssertion, PasskeyChallenge,
    link_code, parse_link_code,
};
pub use crate::live::{HEARTBEAT_MS, LiveShare, MIN_GAP_MS, MIN_MOVE_M};
pub use crate::maps::{MAP_MAX_ZOOM, MAX_NEARBY, MapClass, MapShape, Place, distance_m};
pub use crate::media::{MAX_ALBUM, MAX_FILE, OutgoingFile, blurhash_of_pixels, blurhash_pixels};
pub use crate::notify::{Notice, NoticeKind, PRIVATE_TITLE};
pub use crate::observable::{Changes, Observable};
pub use crate::onboarding::{Found, InviteAllowance, check_username};
pub use crate::pack_making::{Emoticon, MAX_EMOTICON_MATCHES, reaction_picture_id};
pub use crate::pass::{Pass, PassError, PassNotice};
pub use crate::plans::{
    Entitlement, FamilySeat, Interval, InviteCode, MAX_SEATS, PlanChoice, PlanLevel, Standing,
    StoreProof, Subscription, Ticket, TicketKind, TicketMessage,
};
pub use crate::platform::{Platform, PlatformError, VaultKey};
pub use crate::prefs::ServerSettings;
pub use crate::presence::{PresenceChoice, Seen};
pub use crate::profile::{Known, MyProfile, NO_NAME, StatusLine, first_word};
pub use crate::profile::{MAX_ABOUT_CHARS, MAX_NAME_CHARS, MAX_STATUS_CHARS};
pub use crate::reports::{Reportable, ReportableMessage};
pub use crate::scenes::{
    DEFAULT_PACK_STRENGTH, MAX_LIVE_SCENE_BYTES, MAX_LIVE_SCENE_SECS, MAX_SCENE_BYTES,
    MAX_TITLE_CHARS as MAX_SCENE_TITLE_CHARS, SceneChoice, SceneFrame, SceneImage, is_live,
};
pub use crate::security::{ChatNotice, ChatNoticeKind, SecurityAlert};
pub use crate::settings::{
    Audience, Broadcast, Disappear, LockAfter, MESSAGE_TONES, RINGTONES, Settings, ThemeChoice,
    valid_link,
};
pub use crate::sticker_making::{
    Frame as StickerFrame, MadeSticker, Motion as StickerMotion, Playback as StickerPlayback,
    StickerAnimation, StickerSound, sticker_animation, sticker_frames,
};
pub use crate::sticker_shelf::{
    DEFAULT_EMOJI, DraftInfo, DraftSticker, MessageSticker, PackCard, PackPreview, SavedSticker,
    StickerOrigin, StickerShelf,
};
pub use crate::stickers::{
    BUILTIN_PACK_NAME, BUILTIN_STICKERS, Gif, GifPage, MAX_GIF_QUERY, PackInfo, PackItem, PackKind,
};
pub use crate::storelock::LockError;
pub use crate::supervision::{
    APPROVAL_TRIES, CHILD_AGES, ChildCode, ChildContact, ContactApproval, FirstPolicy,
    MAX_CHILD_NAME_CHARS, MyRules, NEEDS_APPROVAL, ParentalRules, PendingContact, RevealedRules,
    RulesInForce, SupervisedChild, supervision_date_label,
};
pub use crate::uploads::Upload;
pub use crate::usage::{NetworkUsage, StoredFile, StoredKind, Traffic};
pub use crate::vault::VaultError;
/// What app-core gives the app, as the core passes it on.
pub use songbird_app_core::Error as MessengerError;
pub use songbird_app_core::calls::HELLO_TOPIC;
/// A picture inside a text, to send.
pub use songbird_app_core::inline::Picture as OutgoingPicture;
pub use songbird_app_core::messenger::Received;
pub use songbird_app_core::send_target::SendTarget;
pub use songbird_app_core::stickers::StickerKey;
pub use songbird_app_core::store::SentAs;
pub use songbird_app_core::store::{ChatRow, MessageRow, ReceiptTimes, Status};
/// Emoji the apps draw alike: one emoji's animation, and messages of only emoji.
pub use songbird_emoji as emoji;
/// A member's role in a group.
pub use songbird_groups::roles::Role;
