//! Encrypt outgoing messages for the target devices and persist incoming messages.
//!
//! [`Net`] abstracts the HTTP and delivery clients so integration tests can
//! run the same pipeline against an in-process server.
//! Persist state before acknowledging an envelope to the server.
//!
//! # Sending (PROTOCOL §3.1, §5.3, §5.10)
//!
//! 1. The content is sealed (`crates/content`: padding, a franking key for visible messages),
//!    stored as `Sending` with its idempotency key in the outbox.
//! 2. The recipient account's devices come from its **signed device list**, verified under its
//!    account identity key (pinned on first sight; a changed key is refused until the user
//!    accepts it), never rolled back. Devices without a session get one from a fetched bundle.
//! 3. One envelope per device; hints: the franking commitment, and the recipient's access key
//!    when their profile key is known, else a message request.
//! 4. A device mismatch refreshes the list (forgetting stale sessions) and retries with the same
//!    idempotency key; a retryable rejection leaves the message in the outbox; anything else
//!    marks it failed.
//! 5. This account's other devices get a `SentTranscript` (sync), so every device shows the chat.
//!
//! # Receiving
//!
//! A franking stamp is split off; system frames are verified with the pinned system key; the
//! sealed layer names the sender, whose device identity comes from their verified list; the
//! ratchet decrypts; `crates/content` opens and validates; a franked message whose commitment
//! does not open is dropped (§5.3); then the message is stored once and a delivery receipt goes
//! back (silent, unfranked).

use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};
use prost::Message as _;
use songbird_content::schema::{
    self, ChatRef, Content, DataMessage, ReceiptMessage, SentTranscript, SyncMessage, Text,
    call_message, content::Body, data_message, receipt_message, sync_message,
};
use songbird_proto::control::DeviceMismatch;
use songbird_proto::envelope::Stamp;
use songbird_proto::frame::{RejectReason, SendHints, SendStatus};
use zeroize::Zeroizing;

use crate::crypto::pqxdh::Bundle;
use crate::crypto::{Reader, random};
use crate::session::{Local, Prekeys, Sessions};
use crate::store::{MessageRow, SentAs, Status, Store};
use crate::{Error, Result};

mod edits;

/// What a sealed send came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Sealed {
    /// The server answered it.
    Sent(SendStatus),
    /// The server takes no sealed sends.
    Off,
    /// The server refused the access key.
    Refused,
}

/// How many times a send is retried after device mismatches.
const MISMATCH_RETRIES: usize = 3;
/// The most member devices a group may have for this device to send it "typing".
pub const GROUP_TYPING_DEVICES: usize = 64;
/// One-time prekeys kept on the server (refilled below [`REFILL_BELOW`]).
pub const ONE_TIME_TARGET: usize = 100;
/// Refill when fewer than this many one-time keys of a kind are left.
pub const REFILL_BELOW: usize = 10;
const LIST_CONTEXT: &[u8] = b"songbird.v1/device-list\0";

/// Told how many bytes of an upload have gone, as they go.
pub type Progress = std::sync::Arc<dyn Fn(u64) + Send + Sync>;

/// The network, as the pipeline needs it. Except public directory proofs, `api` requests use
/// this device's authentication key (`services/api/src/auth.rs`).
#[allow(
    async_fn_in_trait,
    reason = "used through generics, never as a trait object"
)]
pub trait Net {
    /// Give a lagging delivery replica a chance to poll the registry before
    /// retrying an interactive acceptance. In-process hosts need no timer.
    async fn wait_for_directory(&self) {}

    /// A v1 request must use a separate anonymous connection. Never fall back to signed HTTP.
    async fn private_log(&self, _body: Vec<u8>) -> Result<(u16, Vec<u8>)> {
        Err(Error::Network)
    }

    /// A host with a delayed directory worker supplies a wakeup for queued proofs.
    fn defers_proofs(&self) -> bool {
        false
    }
    /// Notify the host after the queue is durable.
    fn wake_proofs(&self) {}

    /// A native host batches outgoing message transcripts for linked devices.
    fn delay_transcripts(&self) -> bool {
        false
    }
    /// Wake the transcript worker once the message reference is durable.
    fn wake_transcripts(&self) {}

    /// An API request. Native clients isolate public directory proofs from signed reads.
    async fn api(&self, method: &str, path: &str, body: Vec<u8>) -> Result<(u16, Vec<u8>)>;
    /// Opt in to a bounded binary read. Existing hosts keep their JSON transport.
    async fn compact_read(
        &self,
        read: songbird_proto::compact::Read,
        body: Vec<u8>,
    ) -> Result<(u16, crate::compact::ReadBody)> {
        let (method, path) = read.route();
        let (status, bytes) = self.api(method, path, body).await?;
        Ok((status, crate::compact::ReadBody::Json(bytes)))
    }
    /// A signed `api` request whose body is not covered by the signature (attachment uploads:
    /// the client's own ciphertext, held only to its length, PROTOCOL §7.2).
    async fn upload(&self, method: &str, path: &str, body: Vec<u8>) -> Result<(u16, Vec<u8>)>;
    /// [`Self::upload`], telling `progress` how many of the body's bytes have gone, as they go.
    /// A host that can't tell uploads without telling.
    async fn upload_progress(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
        progress: Progress,
    ) -> Result<(u16, Vec<u8>)> {
        let _ = progress;
        self.upload(method, path, body).await
    }
    /// An unsigned `GET` of an `api` path or a URL the api gave (downloads carry no account,
    /// §7.3): the status, body and any `Location`.
    async fn fetch(&self, path_or_url: &str) -> Result<(u16, Vec<u8>, Option<String>)>;
    /// An unsigned `POST` with no body (a download's confirmation).
    async fn fetch_post(&self, path: &str) -> Result<u16>;
    /// An ephemeral event to one device (typing): never stored, dropped first under pressure.
    async fn ephemeral(&self, device: DeviceIdBytes, payload: Vec<u8>) -> Result<()>;
    /// An attention event (a nudge) to one device, in the server's attention class (§10.5).
    async fn attention(&self, device: DeviceIdBytes, payload: Vec<u8>) -> Result<()>;
    /// A `Send` over the delivery connection (or `PUT /v1/messages`).
    async fn send(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        recipients: Vec<(DeviceIdBytes, Vec<u8>)>,
    ) -> Result<SendStatus>;
    /// A sealed send (`PUT /v1/messages/sealed`): no device signature, the
    /// recipients' combined `access` key in its header, and nothing shared with this device's
    /// own requests (its own connection, no TLS resumption), so the server learns who receives,
    /// not who sends. `hints` carry no access key and are never a request.
    ///
    /// [`Sealed::Off`] when the server takes no sealed send (and from a host that can't send
    /// unlinked), [`Sealed::Refused`] when it refused the access key (stale: the recipient
    /// changed their profile key, or the server lies). A server error is `Err`: the send waits
    /// and goes sealed again, never identified for a moment's trouble.
    async fn send_sealed(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        recipients: Vec<(DeviceIdBytes, Vec<u8>)>,
        access: [u8; 16],
    ) -> Result<Sealed> {
        let _ = (idempotency_key, hints, recipients, access);
        Ok(Sealed::Off)
    }
    /// A sealed batch of ephemeral events (`PUT /v1/ephemeral/sealed`): typing, under
    /// one contact's access key.
    /// `Ok(true)` when the server takes sealed batches (it answers the same whether or not the
    /// key was right); `Ok(false)` when it takes none (sealed sender off there, or a
    /// host without it), so the caller may send them identified.
    async fn ephemeral_sealed(&self, batch: Vec<u8>, access: [u8; 16]) -> Result<bool> {
        let _ = (batch, access);
        Ok(false)
    }
}

/// A device ID's 16 bytes.
pub type DeviceIdBytes = [u8; 16];

/// Where the history for a device just linked is, and what opens it. `Debug` prints
/// neither: the pointer holds the archive's key.
#[derive(Clone, PartialEq)]
pub struct HistoryArchive {
    /// The archive, encrypted as an attachment.
    pub pointer: schema::AttachmentPointer,
    /// The one-time recovery key's secret that opens it.
    pub secret: Zeroizing<[u8; 32]>,
    /// How many messages it holds.
    pub messages: u32,
}

impl Eq for HistoryArchive {}

impl std::fmt::Debug for HistoryArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HistoryArchive { .. }")
    }
}

/// A scene set for both that a notification pass kept for the app: the chat, who set
/// it, and the scene (`None`: taken away).
pub type DeferredScene = ([u8; 16], [u8; 16], Option<SharedScene>);

/// A 1:1 chat's scene, set for both people: picture `object` of a Scene pack, framed.
#[derive(Clone, PartialEq, Eq)]
pub struct SharedScene {
    pub pack: [u8; 16],
    /// The pack's key, which installs it.
    pub key: Zeroizing<[u8; 32]>,
    pub object: u32,
    /// The point kept in view, 0 to 1000 across and down.
    pub x: u16,
    pub y: u16,
    /// Percent past filling the screen, 100 to 500.
    pub zoom: u16,
    /// Percent, 5 to 100; 0 the app's default.
    pub strength: u8,
}

impl std::fmt::Debug for SharedScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedScene { .. }")
    }
}

impl SharedScene {
    fn of(c: &schema::SceneChange) -> Option<Self> {
        if c.pack_id.is_empty() {
            return None;
        }
        Some(Self {
            pack: c.pack_id.as_slice().try_into().ok()?,
            key: Zeroizing::new(c.pack_key.as_slice().try_into().ok()?),
            object: c.object,
            x: u16::try_from(c.focus_x).ok()?,
            y: u16::try_from(c.focus_y).ok()?,
            zoom: u16::try_from(c.zoom).ok()?,
            strength: u8::try_from(c.strength).ok()?,
        })
    }

    fn change(scene: Option<&Self>) -> schema::SceneChange {
        scene.map_or_else(schema::SceneChange::default, |s| schema::SceneChange {
            pack_id: s.pack.to_vec(),
            pack_key: s.key.to_vec(),
            object: s.object,
            focus_x: u32::from(s.x),
            focus_y: u32::from(s.y),
            zoom: u32::from(s.zoom),
            strength: u32::from(s.strength),
        })
    }
}

/// What a received envelope produced, for the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received {
    /// An incoming or linked-device post was added or removed. Read the local feed.
    StoriesChanged,
    /// A new message in a chat (1:1: the chat is the other account).
    Message(MessageRow),
    /// Another device on this account read incoming messages. Refresh badges
    /// without emitting a recipient receipt, a notification or another read sync.
    ReadSynced,
    /// A status change of one of our messages.
    Status {
        /// The message.
        id: [u8; 16],
        /// Its new status.
        status: Status,
    },
    /// Someone reacted to a message (empty `emoji`: removed).
    Reaction {
        /// The message's author.
        author: [u8; 16],
        /// The message.
        id: [u8; 16],
        /// Who reacted.
        reactor: [u8; 16],
        /// The emoji, empty when removed.
        emoji: String,
    },
    /// A message's author edited it.
    Edited {
        /// The author.
        author: [u8; 16],
        /// The message.
        id: [u8; 16],
        /// Its new text.
        text: String,
    },
    /// A live location moved or ended.
    LiveLocation {
        /// Its chat.
        chat: [u8; 16],
        /// The sharer.
        author: [u8; 16],
        /// The message that started it.
        id: [u8; 16],
    },
    /// A message was deleted for everyone.
    Deleted {
        /// The author.
        author: [u8; 16],
        /// The message.
        id: [u8; 16],
    },
    /// A call signal (§8.5): from `account`, in a group when `group` is set.
    Call {
        /// Who.
        account: [u8; 16],
        /// The group, for a group call's signal.
        group: Option<[u8; 16]>,
        /// The call.
        call: [u8; 16],
        /// What.
        signal: crate::calls::Signal,
    },
    /// A call going on (or ended) on another of this account's devices: kept in
    /// memory only.
    CallLive {
        /// The device it goes on on.
        device: [u8; 16],
        /// The note.
        live: crate::calls::CallNote,
    },
    /// Calls that ended on another of this account's devices, or calls it took out of its
    /// history: merged into this device's history by the session.
    CallHistory {
        /// The device that sent it.
        device: [u8; 16],
        /// What it sent.
        sync: crate::calls::HistorySync,
    },
    /// What another of this account's devices calls itself.
    DeviceName {
        /// The device.
        device: [u8; 16],
        /// Its name, 1 to 64 bytes.
        name: String,
    },
    /// The account's device list changed (a device was linked or removed): this device
    /// tells the others its name again.
    OwnDevicesChanged,
    /// The chats and messages this device, just linked, starts with: an archive
    /// another of this account's devices uploaded for this device alone.
    History(HistoryArchive),
    /// Someone started or stopped typing (an ephemeral event, never stored).
    Typing {
        /// Who.
        account: [u8; 16],
        /// Started (else stopped).
        started: bool,
    },
    /// A group's member started or stopped typing in it (ephemeral, never stored).
    GroupTyping {
        /// Who.
        account: [u8; 16],
        /// Started (else stopped).
        started: bool,
        /// The group.
        group: [u8; 16],
    },
    /// A contact's profile changed (PROTOCOL §10.4): fetch it again.
    ProfileChanged {
        /// Whose.
        account: [u8; 16],
        /// Its new version (0: unknown, fetch anyway).
        version: u64,
    },
    /// This device joined a group (a Welcome).
    Joined {
        /// The group.
        group: [u8; 16],
    },
    /// This device was removed from a group (or its leaving went through).
    RemovedFromGroup {
        /// The group.
        group: [u8; 16],
    },
    /// A group's title or membership changed.
    GroupUpdated {
        /// The group.
        group: [u8; 16],
        /// Its title, when it changed.
        title: String,
    },
    /// A chat's disappearing timer changed (`secs` 0: off), by `by`.
    TimerChanged {
        chat: [u8; 16],
        by: [u8; 16],
        secs: u32,
    },
    /// The other person of a 1:1 chat set its scene for both (`None`: took it away).
    /// Only from someone this account accepted: a message request sets nothing.
    SceneChanged {
        chat: [u8; 16],
        by: [u8; 16],
        scene: Option<SharedScene>,
    },
    /// A message was pinned (until `until_ms`) or unpinned (`until_ms` 0) in a chat.
    Pinned {
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        until_ms: u64,
    },
    /// A poll's votes changed, or it was closed: read its tally again ([`Messenger::poll_tally`]).
    PollChanged { author: [u8; 16], id: [u8; 16] },
    /// Someone answered an event (an RSVP) in `chat`.
    RsvpChanged {
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
    },
    /// Someone declined a location request (`author`'s message `id`) in `chat`. An
    /// answer with a location arrives as its own message.
    LocationDeclined {
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
    },
    /// A commit in a group broke the group's rules (a change the committer's role does not
    /// allow): this device did not follow it, and stops following the group.
    GroupRulesBroken { group: [u8; 16] },
    /// A contact's presence (online, away, busy, or offline with last seen; §10.5).
    Presence {
        account: [u8; 16],
        presence: songbird_content::presence::Presence,
    },
    /// A contact nudged this account (only from the attention class, [`Messenger::receive_attention`]).
    Nudge { account: [u8; 16] },
    /// Another of this account's devices answered a message request from `account`: accepted
    /// it, or deleted the chat (gone from this device's store too).
    RequestAnswered {
        /// The requester.
        account: [u8; 16],
        /// Accepted (else deleted).
        accepted: bool,
    },
    /// A system notice was handled (prekeys refilled, the device list refreshed).
    System,
    /// Nothing to show (a duplicate, a dropped or unreadable envelope).
    Nothing,
}

/// One file of a pending photo or file message, encrypted and ready to upload without the
/// `Messenger`: from [`Messenger::next_upload`], recorded by [`Messenger::uploaded`].
#[derive(Debug)]
pub struct UploadJob {
    id: [u8; 16],
    index: usize,
    files: usize,
    pointer: schema::AttachmentPointer,
    ciphertext: Vec<u8>,
    fetches: usize,
}

impl UploadJob {
    /// The message it belongs to.
    #[must_use]
    pub fn message(&self) -> [u8; 16] {
        self.id
    }

    /// Which of the message's files it is (from 0).
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// How many files the message has.
    #[must_use]
    pub const fn files(&self) -> usize {
        self.files
    }

    /// The bytes to upload.
    #[must_use]
    pub fn size(&self) -> u64 {
        u64::try_from(self.ciphertext.len()).unwrap_or(u64::MAX)
    }

    /// Uploads it through `net`: the stored object's id.
    pub async fn upload<N: Net>(&self, net: &N) -> Result<[u8; 32]> {
        crate::attachments::upload(net, &self.ciphertext, self.fetches).await
    }

    /// [`Self::upload`], telling `progress` how many of [`Self::size`] have gone, as they go.
    pub async fn upload_with<N: Net>(&self, net: &N, progress: Progress) -> Result<[u8; 32]> {
        crate::attachments::upload_with(net, &self.ciphertext, self.fetches, Some(progress)).await
    }
}

/// Where a message's file is ([`Messenger::file_here`]).
#[derive(Debug)]
pub enum FileAt {
    /// On this device.
    Here(Zeroizing<Vec<u8>>),
    /// To download with this pointer.
    Fetch(schema::AttachmentPointer),
}

/// A single snapshot for both counts and the inline voter portraits.
#[derive(Debug, Default)]
pub struct PollResults {
    /// Number of choices cast per option.
    pub counts: Vec<u32>,
    /// Up to three accounts per option in stable account order, not a time ranking.
    pub faces: Vec<Vec<[u8; 16]>>,
    /// This account's choices.
    pub mine: Vec<u32>,
    /// The author finalized the poll.
    pub closed: bool,
}

impl Received {
    fn story_update(changed: bool) -> Self {
        if changed {
            Self::StoriesChanged
        } else {
            Self::Nothing
        }
    }
}

/// The client core: identity, keys, sessions and the store, over a network.
#[derive(Debug)]
pub struct Messenger<N> {
    /// The store.
    pub store: Store,
    pub(crate) local: Local,
    pub(crate) prekeys: Prekeys,
    pub(crate) sessions: Sessions,
    pub(crate) net: N,
    /// The server's system-notice key (PROTOCOL §3.9), when pinned.
    system_key: Option<[u8; 32]>,
    /// Groups: OpenMLS state and this device's group signing key.
    pub(crate) mls: crate::mls::DeviceProvider,
    pub(crate) mls_signer: crate::mls::crypto::DeviceSigner,
    /// Told when a send leaves a message waiting in an outbox.
    pub(crate) waiting: OutboxWaiting,
    private_events: PrivateEvents,
    /// How many times the server refused the access key a waiting message was sent with, by
    /// its idempotency key: kept in memory, a restart only gives it its tries again.
    access_refused: std::collections::HashMap<[u8; 16], u32>,
    /// Accounts whose messages brought a profile key this device didn't hold, until the host
    /// takes them ([`Self::take_new_profile_keys`]).
    new_profile_keys: Vec<[u8; 16]>,
    /// "Only send sealed": nothing that would name this account to a recipient goes
    /// identified. Set by the host from the synced setting.
    pub sealed_only: bool,
    /// Linked clients receive the account profile key from synced records.
    /// They cannot bootstrap a different key while the first sync is in flight.
    pub linked_device: bool,
    /// The reciprocal read/play preference, applied on this actor before publishing it.
    pub(crate) read_receipts: bool,
}

#[derive(Default)]
struct PrivateEvents(Option<Box<dyn Fn(Received) + Send>>);

impl std::fmt::Debug for PrivateEvents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PrivateEvents(..)")
    }
}

impl<N: Net> Messenger<N> {
    /// Observe private log effects after their local transaction commits.
    pub fn on_private_event(&mut self, notify: impl Fn(Received) + Send + 'static) {
        self.private_events.0 = Some(Box::new(notify));
    }

    pub(crate) fn private_event(&self, event: Received) {
        if let Some(notify) = &self.private_events.0
            && !matches!(event, Received::Nothing)
        {
            notify(event);
        }
    }
}

/// What a host is told when a send leaves a message waiting in an outbox while it may still be
/// connected (the server busy or rate limiting, or one request lost): the wait in milliseconds
/// before trying the outbox again. Without it, the message would wait for the next connect,
/// which may never come.
#[derive(Default)]
pub struct OutboxWaiting(Option<Box<dyn Fn(u32) + Send>>);

impl std::fmt::Debug for OutboxWaiting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "OutboxWaiting(set)"
        } else {
            "OutboxWaiting(none)"
        })
    }
}

/// The wait before trying the outbox again after a network failure (the server gives its own
/// for a refusal).
pub const NETWORK_RETRY_MS: u32 = 2_000;

/// How many times a contact's access key may be refused before a message goes as a request
/// instead, and the first wait before trying it again. The server checks the key
/// against its copy of the directory, which follows the registry about every second: a key the
/// contact published (or rotated) moments ago is refused until it shows there.
const ACCESS_TRIES: u32 = 3;
const ACCESS_RETRY_MS: u32 = 1_000;

/// The first wait (ms) before a send that met a device with no keys yet (linked moments ago)
/// is tried again: a linked device publishes its keys first thing, within a second or
/// two. The outbox doubles it while the send still waits, up to two minutes.
const KEYS_RETRY_MS: u32 = 1_000;

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub(crate) fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter()
        .fold(String::with_capacity(b.len() * 2), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
}

/// Lowercase hex of any length, strictly.
pub(crate) fn unhex_vec(s: &str) -> Result<Vec<u8>> {
    unhex_bounded(s, 2048)
}

pub(crate) fn unhex_bounded(s: &str, max_bytes: usize) -> Result<Vec<u8>> {
    if !s.len().is_multiple_of(2)
        || s.len() / 2 > max_bytes
        || !s.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(Error::Malformed);
    }
    (0..s.len())
        .step_by(2)
        .map(|i| {
            s.get(i..i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or(Error::Malformed)
        })
        .collect()
}

/// A failure that may pass if tried again: the network, rate limiting, a server error. An
/// account that is gone (404, 410) or a list that doesn't verify will not change.
fn passing(e: &Error) -> bool {
    matches!(e, Error::Network)
        || matches!(e, Error::Server(s) if *s == 408 || *s == 429 || *s >= 500)
}

pub(crate) fn unhex<const N: usize>(s: &str) -> Result<[u8; N]> {
    if s.len() != N * 2 {
        return Err(Error::Malformed);
    }
    unhex_vec(s)?.try_into().map_err(|_| Error::Malformed)
}

pub(crate) fn json(body: &[u8]) -> Result<serde_json::Value> {
    serde_json::from_slice(body).map_err(|_| Error::Malformed)
}

/// A verified signed device list (PROTOCOL §4.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceList {
    /// Its version.
    pub version: u64,
    /// The devices, in the list's order.
    pub devices: Vec<ListedDevice>,
}

/// One device of a list: (device, auth key, device identity key `u`, primary).
pub type ListedDevice = ([u8; 16], [u8; 32], [u8; 32], bool);

impl DeviceList {
    /// Parses and verifies a list under the account identity key.
    pub fn verify(bytes: &[u8], account: &[u8; 16], identity: &[u8; 32]) -> Result<Self> {
        let Some(signed_len) = bytes.len().checked_sub(64) else {
            return Err(Error::Malformed);
        };
        let (signed, sig) = bytes.split_at(signed_len);
        let mut msg = LIST_CONTEXT.to_vec();
        msg.extend_from_slice(signed);
        UnparsedPublicKey::new(&ED25519, identity)
            .verify(&msg, sig)
            .map_err(|_| Error::Verify)?;
        let mut r = Reader::new(signed);
        if r.u8()? != 1 || r.array::<16>()? != *account {
            return Err(Error::Verify);
        }
        let version = r.u64()?;
        let _issued = r.u64()?;
        let n = r.u8()?;
        if n == 0 || n > 16 {
            return Err(Error::Malformed);
        }
        let mut devices: Vec<ListedDevice> = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            let d = r.array()?;
            let auth = r.array()?;
            let ik = crate::crypto::parse_x25519(r.take(33)?)?;
            let flags = r.u8()?;
            if flags > 1 || devices.iter().any(|(x, ..)| *x == d) {
                return Err(Error::Malformed);
            }
            devices.push((d, auth, ik, flags == 1));
        }
        r.finish()?;
        if devices.iter().filter(|x| x.3).count() != 1 {
            return Err(Error::Malformed);
        }
        Ok(Self { version, devices })
    }

    /// Encodes and signs a list with the account identity key (the primary only).
    pub fn sign(&self, account: &[u8; 16], key: &Ed25519KeyPair) -> Result<Vec<u8>> {
        let mut o = vec![1];
        o.extend_from_slice(account);
        o.extend_from_slice(&self.version.to_be_bytes());
        o.extend_from_slice(&now_ms().to_be_bytes());
        o.push(u8::try_from(self.devices.len()).map_err(|_| Error::Malformed)?);
        for (d, auth, ik, primary) in &self.devices {
            o.extend_from_slice(d);
            o.extend_from_slice(auth);
            o.extend_from_slice(&crate::crypto::serialize_x25519(ik));
            o.push(u8::from(*primary));
        }
        let mut msg = LIST_CONTEXT.to_vec();
        msg.extend_from_slice(&o);
        o.extend_from_slice(key.sign(&msg).as_ref());
        Ok(o)
    }
}

fn same_recipients(before: &[([u8; 16], [u8; 32])], fresh: &[([u8; 16], [u8; 32])]) -> bool {
    // The store sorts by device ID. Signed lists preserve the signer's order.
    // Both have unique IDs and at most sixteen devices.
    before.len() == fresh.len() && before.iter().all(|pair| fresh.contains(pair))
}

#[test]
fn recipient_order_can_change_but_identity_keys_must_match() {
    let a = ([1; 16], [2; 32]);
    let b = ([3; 16], [4; 32]);
    assert!(same_recipients(&[a, b], &[b, a]));
    assert!(!same_recipients(&[a, b], &[a, (b.0, [5; 32])]));
    assert!(!same_recipients(&[a, b], &[b]));
    assert!(!same_recipients(&[a], &[a, b]));
}

impl<N: Net> Messenger<N> {
    /// Opens the messenger over a store that holds this device's identity.
    pub fn open(store: Store, net: N, system_key: Option<[u8; 32]>) -> Result<Self> {
        let local = store.local()?.ok_or(Error::NoSession)?;
        let prekeys = store.prekeys()?;
        let sessions = store.sessions()?;
        let mls = match store.secret("mls_state")? {
            Some(b) => crate::mls::DeviceProvider::restore(&b)?,
            None => crate::mls::DeviceProvider::default(),
        };
        let mls_signer = if let Some(seed) = store.secret("mls_signer")? {
            crate::mls::crypto::DeviceSigner::from_seed(&seed).map_err(|_| Error::Storage)?
        } else {
            let s = crate::mls::crypto::DeviceSigner::generate().map_err(|_| Error::Random)?;
            store.put_secret("mls_signer", s.seed())?;
            s
        };
        Ok(Self {
            store,
            local,
            prekeys,
            sessions,
            net,
            system_key,
            mls,
            mls_signer,
            waiting: OutboxWaiting::default(),
            private_events: PrivateEvents::default(),
            access_refused: std::collections::HashMap::new(),
            new_profile_keys: Vec::new(),
            sealed_only: false,
            linked_device: false,
            read_receipts: true,
        })
    }

    /// A new device's messenger: stores its identity first.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "the identity moves into the store and the messenger"
    )]
    pub fn create(
        store: Store,
        net: N,
        local: Local,
        system_key: Option<[u8; 32]>,
    ) -> Result<Self> {
        store.save_local(&local)?;
        Self::open(store, net, system_key)
    }

    /// This device.
    #[must_use]
    pub fn local(&self) -> &Local {
        &self.local
    }

    /// The network.
    pub fn net(&self) -> &N {
        &self.net
    }

    /// Uploads prekeys (`PUT /v1/keys`): the identity, signed and last-resort keys the first
    /// time or when `rotate`, and one-time keys up to [`ONE_TIME_TARGET`].
    pub async fn publish_keys(&mut self, rotate: bool) -> Result<()> {
        let (ec, kem) = self.prekeys.counts();
        let body = self.prekeys.upload(
            &self.local,
            rotate,
            ONE_TIME_TARGET.saturating_sub(ec),
            ONE_TIME_TARGET.saturating_sub(kem),
        )?;
        // The new private keys are stored before the server can hand out their public halves.
        self.store.save_prekeys(&self.prekeys)?;
        let (status, _) = self.net.api("PUT", "/v1/keys", body).await?;
        if status != 204 {
            return Err(Error::Server(status));
        }
        self.prekeys.uploaded();
        self.store.save_prekeys(&self.prekeys)
    }

    /// Refills one-time keys when the server holds fewer than [`REFILL_BELOW`] of a kind.
    pub async fn refill_keys(&mut self) -> Result<()> {
        let (status, body) = self.net.api("GET", "/v1/keys", Vec::new()).await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        let v = json(&body)?;
        let low = |k: &str| {
            v.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0)
                < u64::try_from(REFILL_BELOW).unwrap_or(u64::MAX)
        };
        if low("ec") || low("kem") {
            self.publish_keys(false).await?;
        }
        Ok(())
    }

    /// The main device creates the initial profile key. A linked device must
    /// wait for the account record before doing anything that requires this key.
    pub fn profile_key(&self) -> Result<Zeroizing<[u8; 32]>> {
        self.outgoing_profile_key()?.ok_or(Error::KeysPending)
    }

    /// The profile field on a chat message is optional. Until initial sync,
    /// omit it so contacts keep their working key for replies and group updates.
    fn outgoing_profile_key(&self) -> Result<Option<Zeroizing<[u8; 32]>>> {
        if let Some(bytes) = self.store.secret("profile_key")? {
            let key = bytes.as_slice().try_into().map_err(|_| Error::Storage)?;
            return Ok(Some(Zeroizing::new(key)));
        }
        if self.linked_device {
            return Ok(None);
        }
        let k = random::<32>()?;
        self.store.put_secret("profile_key", k.as_ref())?;
        Ok(Some(k))
    }

    /// Publishes the encrypted profile with this account's access key (`PUT /v1/profile`,
    /// PROTOCOL §4.8; every app publishes one at registration, §5.10). `open`: anyone may send.
    pub async fn publish_profile(
        &mut self,
        profile: &songbird_content::profile::ProfilePlain,
        open: bool,
    ) -> Result<()> {
        let key = self.profile_key()?;
        let version = self
            .store
            .secret("profile_version")?
            .and_then(|v| <[u8; 8]>::try_from(v.as_slice()).ok())
            .map_or(0, u64::from_be_bytes)
            + 1;
        let blob = songbird_content::profile::seal(&key, version, profile)
            .map_err(|_| Error::Malformed)?;
        let mut body = vec![1];
        body.extend_from_slice(&version.to_be_bytes());
        body.extend_from_slice(&songbird_keys::sealed::access_key(&key));
        body.push(u8::from(open));
        body.extend_from_slice(
            &u16::try_from(blob.len())
                .map_err(|_| Error::Malformed)?
                .to_be_bytes(),
        );
        body.extend_from_slice(&blob);
        let (status, _) = self.net.api("PUT", "/v1/profile", body).await?;
        if status != 204 && status != 200 {
            return Err(Error::Server(status));
        }
        self.store
            .put_secret("profile_version", &version.to_be_bytes())
    }

    /// Accepts a message request: shares this account's profile key with the requester, who
    /// then sends as a contact (PROTOCOL §5.10). Replying to a request accepts it too.
    ///
    /// Accepted here at once (the requester is told best effort: a failure leaves them sending
    /// as a request until this account writes, which shares the key too); this account's other
    /// devices are told, so the request is answered everywhere.
    pub async fn accept_request(&mut self, from: &[u8; 16]) -> Result<()> {
        self.require_unblocked(from)?;
        self.store.set_accepted(from)?;
        self.sync_request_answer(from, schema::request_response::Action::Accept)
            .await;
        let rr = schema::RequestResponse {
            action: schema::request_response::Action::Accept.into(),
            chat: Some(ChatRef {
                account: self.local.account.to_vec(),
                group_id: Vec::new(),
            }),
        };
        let devices = self.devices_of(from, false).await?;
        self.send_silent_with(from, &devices, Body::RequestResponse(rr), true)
            .await
    }

    /// Sends the read receipts a message request held back (see [`Self::mark_read`]): once
    /// accepted, the sender learns what was read.
    pub async fn send_held_reads(&mut self, from: &[u8; 16]) -> Result<()> {
        let ids = self.store.read_of(from, from)?;
        self.send_receipt(from, &ids, receipt_message::Kind::Read)
            .await
    }

    /// Deletes a message request: the chat goes from this device and this account's other
    /// devices; nothing reaches the requester (PROTOCOL §5.10).
    pub async fn delete_request(&mut self, from: &[u8; 16]) -> Result<()> {
        self.store.delete_chat(from)?;
        self.sync_request_answer(from, schema::request_response::Action::Delete)
            .await;
        Ok(())
    }

    /// Whether `account`'s 1:1 chat is a message request: someone this account never wrote to
    /// and whose request it has not accepted (PROTOCOL §5.10). Never this account itself.
    pub fn is_request(&self, account: &[u8; 16]) -> Result<bool> {
        Ok(*account != self.local.account
            && !self.store.is_accepted(account)?
            && !self.store.is_blocked(account)?)
    }

    /// The accounts that shared a new profile key since the last call: their profile can be
    /// fetched and opened now. Any content brings a key, so no [`Received`] names it.
    pub fn take_new_profile_keys(&mut self) -> Vec<[u8; 16]> {
        std::mem::take(&mut self.new_profile_keys)
    }

    /// Deletes one message from this device only (a failed send before it is sent again, or
    /// "delete for me"); nobody else is told.
    pub fn delete_for_me(&mut self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        self.store.delete_message(author, id)
    }

    /// Clears a chat on this device only: its messages go, the chat stays.
    pub fn clear_chat(&mut self, chat: &[u8; 16]) -> Result<()> {
        self.store.clear_chat(chat)
    }

    /// Deletes a chat from this device only (its messages, files and everything kept of them).
    pub fn delete_chat(&mut self, chat: &[u8; 16]) -> Result<()> {
        self.store.delete_chat(chat)
    }

    /// Tells this account's other devices how a request was answered (best effort).
    async fn sync_request_answer(
        &mut self,
        from: &[u8; 16],
        action: schema::request_response::Action,
    ) {
        let sync = SyncMessage {
            kind: Some(sync_message::Kind::RequestResponse(
                schema::RequestResponse {
                    action: action.into(),
                    chat: Some(ChatRef {
                        account: from.to_vec(),
                        group_id: Vec::new(),
                    }),
                },
            )),
        };
        let _ = self.send_own(Body::Sync(sync)).await;
    }

    /// Signs and uploads this account's device list from the server's view (the primary, with
    /// the account identity key): every enabled device whose confirmation `confirm_ok` accepts
    /// (linked devices are checked by the caller against the link's confirmation key).
    pub async fn publish_device_list(
        &mut self,
        account_key: &Ed25519KeyPair,
        confirm_ok: impl Fn(&[u8; 16], &str) -> bool,
    ) -> Result<()> {
        let (status, body) = self
            .net
            .compact_read(songbird_proto::compact::Read::Devices, Vec::new())
            .await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        let current = body.devices()?;
        let version = current
            .list_version
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::Malformed)?;
        let mut devices = Vec::new();
        for d in current.devices {
            let id: [u8; 16] = d.device.try_into().map_err(|_| Error::Malformed)?;
            if !d.primary && !confirm_ok(&id, &d.confirm.as_deref().map(hex).unwrap_or_default()) {
                continue;
            }
            let Some(ik) = d.identity_key else {
                continue;
            };
            devices.push((
                id,
                d.auth_key.try_into().map_err(|_| Error::Malformed)?,
                crate::crypto::parse_x25519(&ik)?,
                d.primary,
            ));
        }
        let list = DeviceList { version, devices };
        let body = list.sign(&self.local.account, account_key)?;
        let (status, _) = self
            .net
            .api("PUT", "/v1/devices/list", body.clone())
            .await?;
        if status != 204 {
            return Err(Error::Server(status));
        }
        // Our own account's list, kept like anyone's.
        let key: [u8; 32] = account_key
            .public_key()
            .as_ref()
            .try_into()
            .map_err(|_| Error::Malformed)?;
        self.store.pin_account(&self.local.account, &key)?;
        let pairs: Vec<_> = list.devices.iter().map(|(d, _, ik, _)| (*d, *ik)).collect();
        self.store.put_secret("pg1-own-list", &body)?;
        let removed = self
            .store
            .set_devices(&self.local.account, list.version, &pairs)?;
        for d in removed {
            let addr = (self.local.account, d);
            self.sessions.remove(&addr);
            self.store.save_sessions(&self.sessions, &addr)?;
        }
        Ok(())
    }

    /// An account's identity key as the server has it now (checked to be a valid key).
    async fn fetch_account_key(&mut self, account: &[u8; 16]) -> Result<[u8; 32]> {
        let body = serde_json::json!({ "account": hex(account) })
            .to_string()
            .into_bytes();
        let (status, b) = self.net.api("POST", "/v1/devices/identity", body).await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        let v = json(&b)?;
        let k: [u8; 32] = unhex(
            v.get("identity_key")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default(),
        )?;
        if !songbird_keys::ed25519_public_key_ok(&k) {
            return Err(Error::Verify);
        }
        Ok(k)
    }

    /// The safety number with `account` (PROTOCOL §4.9) and whether the user marked
    /// it verified. Their key is fetched and pinned on first sight.
    pub async fn safety(
        &mut self,
        account: &[u8; 16],
    ) -> Result<(crate::crypto::safety::SafetyNumber, bool)> {
        let me = self.local.account;
        let ours = self.store.account_key(&me)?.ok_or(Error::NoSession)?;
        if self.store.account_key(account)?.is_none() {
            self.devices_of(account, false).await?;
        }
        let theirs = self.store.account_key(account)?.ok_or(Error::NoSession)?;
        let number = crate::crypto::safety::safety_number((&me, &ours), (account, &theirs));
        Ok((number, self.store.is_verified(account)?))
    }

    /// Marks `account` verified (safety numbers compared) or not.
    pub fn set_verified(&self, account: &[u8; 16], verified: bool) -> Result<()> {
        self.store.set_verified(account, verified)
    }

    /// Accepts `account`'s new identity key after it changed (they reinstalled, or someone sits
    /// in between: the user decides, having seen the new safety number). Unverifies them and
    /// fetches the device list the new key signed.
    pub async fn accept_identity_change(&mut self, account: &[u8; 16]) -> Result<()> {
        let key = self.fetch_account_key(account).await?;
        self.store.accept_identity(account, &key)?;
        self.devices_of(account, true).await.map(|_| ())
    }

    /// Whether `account`'s identity key on the server differs from the one pinned here.
    pub async fn identity_changed(&mut self, account: &[u8; 16]) -> Result<bool> {
        let Some(pinned) = self.store.account_key(account)? else {
            return Ok(false);
        };
        let now = self.fetch_account_key(account).await?;
        Ok(!crate::crypto::ct_eq(&pinned, &now))
    }

    /// An account's devices from its verified list (fetched when `force` or unknown).
    pub async fn devices_of(
        &mut self,
        account: &[u8; 16],
        force: bool,
    ) -> Result<Vec<([u8; 16], [u8; 32])>> {
        if !force {
            let known = self.store.devices(account)?;
            if !known.is_empty() {
                return Ok(known);
            }
        }
        let body = serde_json::json!({ "account": hex(account) })
            .to_string()
            .into_bytes();
        let identity = if let Some(k) = self.store.account_key(account)? {
            k
        } else {
            let k = self.fetch_account_key(account).await?;
            if !self.store.pin_account(account, &k)? {
                return Err(Error::IdentityChanged);
            }
            k
        };
        let (status, list) = self.net.api("POST", "/v1/devices/list/fetch", body).await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        let raw = list;
        let list = DeviceList::verify(&raw, account, &identity)?;
        let pairs: Vec<_> = list.devices.iter().map(|(d, _, ik, _)| (*d, *ik)).collect();
        let before: Vec<[u8; 16]> = self
            .store
            .devices(account)?
            .into_iter()
            .map(|(d, _)| d)
            .collect();
        let removed = self.store.set_devices(account, list.version, &pairs)?;
        if account == &self.local.account {
            self.store.put_secret("pg1-own-list", &raw)?;
        }
        // New devices on an account this device already knew: a security notice.
        let added = pairs.iter().filter(|(d, _)| !before.contains(d)).count();
        if !before.is_empty() && added > 0 {
            self.notice(crate::kt::Notice::NewDevices {
                account: *account,
                count: u32::try_from(added).unwrap_or(u32::MAX),
            })?;
        }
        // Verify signatures synchronously. The independent log check is advisory (§4.9).
        if self.net.defers_proofs() {
            self.store
                .queue_proof(account, &crate::kt::list_digest(&raw)?)?;
            self.net.wake_proofs();
        } else {
            let _ = self.kt_check_list(account, &raw).await;
        }
        for d in removed {
            self.sessions.remove(&(*account, d));
            self.store.save_sessions(&self.sessions, &(*account, d))?;
        }
        // A device whose identity differs from our session's (relinked): forget the session.
        for (d, ik) in &pairs {
            if self
                .sessions
                .identity(&(*account, *d))
                .is_some_and(|k| k != *ik)
            {
                self.sessions.remove(&(*account, *d));
                self.store.save_sessions(&self.sessions, &(*account, *d))?;
            }
        }
        Ok(pairs)
    }

    pub(crate) async fn ensure_sessions(
        &mut self,
        account: &[u8; 16],
        devices: &[([u8; 16], [u8; 32])],
    ) -> Result<()> {
        let missing: Vec<_> = devices
            .iter()
            .filter(|(d, _)| !self.sessions.has(&(*account, *d)))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let body = serde_json::json!({ "account": hex(account) })
            .to_string()
            .into_bytes();
        let (status, b) = self.net.api("POST", "/v1/keys/fetch", body).await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        for bundle in Bundle::parse_all(&b)? {
            // Only devices the verified list names, with exactly the identity it names.
            let Some((_, ik)) = missing.iter().find(|(d, _)| *d == bundle.device) else {
                continue;
            };
            if bundle.identity != *ik {
                return Err(Error::Verify);
            }
            self.sessions.start(&self.local, *account, &bundle)?;
        }
        // A listed device the server holds no bundle for: linked moments ago, its keys not
        // published yet. Told apart from a session that can't send.
        if missing
            .iter()
            .any(|(d, _)| !self.sessions.has(&(*account, *d)))
        {
            return Err(Error::KeysPending);
        }
        Ok(())
    }

    /// Sends a text to a 1:1 chat. Answers the message ID.
    pub async fn send_text(&mut self, to: &[u8; 16], text: &str) -> Result<[u8; 16]> {
        let message = schema::Message {
            text: Some(Text {
                body: text.into(),
                spans: Vec::new(),
            }),
            ..Default::default()
        };
        let data = DataMessage {
            kind: Some(data_message::Kind::Message(message)),
            ..Default::default()
        };
        self.send_data(to, data, text).await
    }

    /// Sends a text replying to a message, in a 1:1 chat or a group: the reply names the quoted
    /// message (its author account and ID) and carries the quoted words, so the other side
    /// shows the quote even when it no longer has the message. Answers the message ID.
    pub async fn send_reply(
        &mut self,
        chat: &[u8; 16],
        text: &str,
        quoted: ([u8; 16], [u8; 16]),
        quoted_text: &str,
    ) -> Result<[u8; 16]> {
        let message = schema::Message {
            text: Some(Text {
                body: text.into(),
                spans: Vec::new(),
            }),
            quote: Some(schema::Quote::from_preview(
                quoted.0,
                quoted.1,
                quoted_text.into(),
            )),
            ..Default::default()
        };
        self.send_message(chat, message, text).await
    }

    /// Sends files (photos, documents, voice notes) to a 1:1 chat: each encrypted on this device,
    /// uploaded for every recipient device and this account's other devices, and named by
    /// pointers inside the encrypted message. Answers the message ID.
    pub async fn send_files(
        &mut self,
        to: &[u8; 16],
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
        text: &str,
    ) -> Result<[u8; 16]> {
        self.send_files_in(to, files, text, None).await
    }

    /// [`Self::send_files_in`]'s first half, with no network: see
    /// `store_files_with`.
    pub fn prepare_files_in(
        &mut self,
        target: impl Into<crate::send_target::SendTarget>,
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
        text: &str,
        album: Option<crate::attachments::AlbumRef>,
    ) -> Result<[u8; 16]> {
        let target = target.into();
        let to = &target.chat();
        let timer = self.store.timer(to)?;
        self.store_files_with(target, false, timer, files, text, album)
    }

    /// [`Self::send_files`], as one item of an album.
    pub async fn send_files_in(
        &mut self,
        to: &[u8; 16],
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
        text: &str,
        album: Option<crate::attachments::AlbumRef>,
    ) -> Result<[u8; 16]> {
        let timer = self.store.timer(to)?;
        self.send_files_with(to, false, timer, files, text, album)
            .await
    }

    /// Writes a photo or file message before any network: its id, its content with
    /// the pointers still to upload, this device's copy of each file, and a pending record. Then
    /// [`Self::finish_media`] uploads and sends it. Without a connection it waits, stored as
    /// Sending, and goes on the next [`Self::flush_outbox`] with the same id: nothing is lost on
    /// a restart and a retry never makes a second message.
    pub(crate) async fn send_files_with(
        &mut self,
        chat: &[u8; 16],
        is_group: bool,
        timer: u32,
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
        text: &str,
        album: Option<crate::attachments::AlbumRef>,
    ) -> Result<[u8; 16]> {
        let id = self.store_files_with(chat, is_group, timer, files, text, album)?;
        match self.finish_media(&id).await {
            // Offline: it waits (Sending) and goes on the next flush, with this id.
            Ok(()) | Err(Error::Network) => Ok(id),
            Err(e) => {
                self.abandon_media(&id)?;
                Err(e)
            }
        }
    }

    /// The first half of [`Self::send_files_with`], with no network: the message, its files and
    /// its pending record are stored and its id answered. A host that must not hold this
    /// `Messenger` while files upload (its other work would wait) then uploads them
    /// itself ([`Self::next_upload`], [`UploadJob::upload`], [`Self::uploaded`]) and sends with
    /// [`Self::finish_media`].
    pub(crate) fn store_files_with(
        &mut self,
        target: impl Into<crate::send_target::SendTarget>,
        is_group: bool,
        timer: u32,
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
        text: &str,
        album: Option<crate::attachments::AlbumRef>,
    ) -> Result<[u8; 16]> {
        let target = target.into();
        let chat = &target.chat();
        let id = *random::<16>()?;
        let sent_at = now_ms();
        // Where and when a photo was taken stays on this device: it is cleaned before
        // it is stored or sent, so even this device's copy and every resend are clean.
        let files: Vec<(Vec<u8>, crate::attachments::FileMeta)> = files
            .into_iter()
            .map(|(b, meta)| (crate::metadata::strip(&b), meta))
            .collect();
        let mut pointers = Vec::with_capacity(files.len());
        let mut preview = String::new();
        for (bytes, meta) in &files {
            // What the file is (its key and object come at upload).
            let (mut p, _) = crate::attachments::encrypt(bytes, meta)?;
            p.key.clear();
            p.digest.clear();
            if preview.is_empty() {
                preview = attachment_label(&p);
            }
            pointers.push(p);
        }
        let mut message = schema::Message {
            text: (!text.is_empty()).then(|| Text {
                body: text.into(),
                spans: Vec::new(),
            }),
            attachments: pointers,
            album: crate::attachments::album_field(album),
            ..Default::default()
        };
        let shown = if text.is_empty() {
            preview
        } else {
            text.to_owned()
        };
        let files: Vec<Vec<u8>> = files.into_iter().map(|(b, _)| b).collect();
        target.apply(self, &mut message)?;
        self.store_pending(chat, is_group, timer, id, sent_at, message, &files, &shown)
    }

    /// Stores a message whose files are still to upload, with `id`: its content (each
    /// file's pointer without its key or object yet, [`files_of`]'s numbering), this device's
    /// copy of each file, and a pending record that [`Self::finish_media`] or the host's own
    /// uploads complete.
    #[allow(
        clippy::too_many_arguments,
        reason = "the message's place, time and parts"
    )]
    pub(crate) fn store_pending(
        &mut self,
        chat: &[u8; 16],
        is_group: bool,
        timer: u32,
        id: [u8; 16],
        sent_at: u64,
        message: schema::Message,
        files: &[Vec<u8>],
        shown: &str,
    ) -> Result<[u8; 16]> {
        if !is_group {
            self.require_unblocked(chat)?;
        }
        let me = self.local.account;
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: id.to_vec(),
            sent_at_ms: sent_at,
            body: Some(Body::Data(DataMessage {
                group_id: if is_group { chat.to_vec() } else { Vec::new() },
                expire_timer_s: timer,
                kind: Some(data_message::Kind::Message(message)),
            })),
        };
        let bytes = content.encode_to_vec();
        // A restart must never leave a sendable upload without its original audience.
        let tx = self
            .store
            .db_ref()
            .unchecked_transaction()
            .map_err(|_| Error::Storage)?;
        if !Store::write_message(
            &tx,
            &MessageRow {
                chat: *chat,
                author: me,
                id,
                sent_ms: sent_at,
                stored_ms: sent_at,
                text: shown.to_owned(),
                content: bytes.clone(),
                status: Status::Sending,
                edit_revision: 0,
            },
            false,
        )? {
            return Err(Error::Verify);
        }
        // The sender keeps its own files (encrypted at rest, in the store), from the start.
        for (i, b) in files.iter().enumerate() {
            self.store
                .put_file(&me, &id, u32::try_from(i).unwrap_or(u32::MAX), b)?;
        }
        self.store
            .pending_media_put(&id, chat, is_group, &bytes, shown, sent_at)?;
        if is_group && self.has_private_group(*chat)? {
            self.bind_private_upload(*chat, id)?;
        }
        tx.commit().map_err(|_| Error::Storage)?;
        Ok(id)
    }

    /// Stores a text with pictures inside it to go like a photo message: `message` is
    /// the text ([`crate::inline::compose`]) with its quote and preview, `files` its distinct
    /// pictures. [`Self::finish_media`] or the host's uploads send it.
    pub fn prepare_inline_text(
        &mut self,
        target: impl Into<crate::send_target::SendTarget>,
        mut message: schema::Message,
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
    ) -> Result<[u8; 16]> {
        let target = target.into();
        let chat = &target.chat();
        target.apply(self, &mut message)?;
        let is_group = self.is_group(chat);
        let timer = self.store.timer(chat)?;
        let files: Vec<(Vec<u8>, crate::attachments::FileMeta)> = files
            .into_iter()
            .map(|(b, meta)| (crate::metadata::strip(&b), meta))
            .collect();
        message.inline_files = files
            .iter()
            .map(|(b, meta)| {
                let (mut p, _) = crate::attachments::encrypt(b, meta)?;
                p.key.clear();
                p.digest.clear();
                Ok(p)
            })
            .collect::<Result<_>>()?;
        let shown = message
            .text
            .as_ref()
            .map(|t| t.body.clone())
            .unwrap_or_default();
        let id = *random::<16>()?;
        let files: Vec<Vec<u8>> = files.into_iter().map(|(b, _)| b).collect();
        self.store_pending(chat, is_group, timer, id, now_ms(), message, &files, &shown)
    }

    /// Stores a sticker made on this device (a keyboard's sticker from a photo, a
    /// Genmoji alone) to go like a photo message: of no pack ([`crate::inline::OWN_PACK_ID`]),
    /// its artwork attached and its description kept for screen readers.
    ///
    /// # Errors
    /// [`Error::Malformed`] for anything but a PNG or WebP up to
    /// [`crate::inline::MAX_OWN_STICKER`] bytes.
    pub fn prepare_own_sticker(
        &mut self,
        target: impl Into<crate::send_target::SendTarget>,
        bytes: &[u8],
        description: &str,
        emoji: &str,
        sound: Option<&[u8]>,
    ) -> Result<[u8; 16]> {
        let target = target.into();
        let chat = &target.chat();
        let content_type = crate::inline::image_type(bytes).ok_or(Error::Malformed)?;
        if bytes.len() > crate::inline::MAX_OWN_STICKER {
            return Err(Error::Malformed);
        }
        let is_group = self.is_group(chat);
        let timer = self.store.timer(chat)?;
        let bytes = crate::metadata::strip(bytes);
        let (width, height) = crate::inline::dimensions(&bytes);
        let meta = crate::attachments::FileMeta {
            content_type: content_type.to_owned(),
            file_name: "sticker".into(),
            width,
            height,
            flags: 2, // FLAG_BORDERLESS
            ..Default::default()
        };
        let (mut p, _) = crate::attachments::encrypt(&bytes, &meta)?;
        p.key.clear();
        p.digest.clear();
        // A sound sticker's sound: checked and blanked, file 1 beside the artwork.
        let sound = sound.map(crate::sticker_sound::clean).transpose()?;
        let sound_pointer = match &sound {
            None => None,
            Some(s) => {
                let meta = crate::attachments::FileMeta {
                    content_type: crate::sticker_sound::CONTENT_TYPE.to_owned(),
                    file_name: "sound".into(),
                    duration_ms: s.duration_ms,
                    ..Default::default()
                };
                let (mut p, _) = crate::attachments::encrypt(&s.m4a, &meta)?;
                p.key.clear();
                p.digest.clear();
                Some(p)
            }
        };
        let words = description.trim();
        let mut message = schema::Message {
            sticker: Some(schema::StickerRef {
                pack_id: crate::inline::OWN_PACK_ID.to_vec(),
                pack_key: crate::packs::BUILTIN_PACK_KEY.to_vec(),
                sticker_id: 0,
                emoji: crate::inline::first_emoji(emoji),
                data: Some(p),
                description: if words.is_empty() {
                    String::new()
                } else {
                    crate::inline::description(words)
                },
                sound: sound_pointer,
            }),
            ..Default::default()
        };
        let id = *random::<16>()?;
        target.apply(self, &mut message)?;
        self.store_pending(
            chat,
            is_group,
            timer,
            id,
            now_ms(),
            message,
            &std::iter::once(bytes)
                .chain(sound.map(|s| s.m4a))
                .collect::<Vec<_>>(),
            "Sticker",
        )
    }

    /// Gives up on a pending photo or file message (an error other than the network): it is
    /// Failed and waits no more.
    pub fn abandon_media(&mut self, id: &[u8; 16]) -> Result<()> {
        self.store.pending_media_done(id)?;
        self.store
            .advance(&self.local.account, id, Status::Failed)
            .map(|_| ())
    }

    /// Reserve a download for each recipient of the pointer, including sent copies.
    /// A newly linked sender may have no own list yet. Refresh both signed lists before
    /// upload: by the time delivery detects stale membership the grant is already fixed.
    pub(crate) async fn attachment_fetches(
        &mut self,
        chat: &[u8; 16],
        is_group: bool,
    ) -> Result<usize> {
        if is_group {
            return Ok(self.group_devices(chat)?.len().saturating_sub(1).max(1));
        }
        let me = self.local.account;
        let this = self.local.device;
        let siblings = self
            .devices_of(&me, true)
            .await?
            .iter()
            .filter(|(d, _)| *d != this)
            .count();
        let peers = if chat == &me {
            0
        } else {
            self.devices_of(chat, true).await?.len()
        };
        Ok((siblings + peers).max(1))
    }

    /// The next file of pending message `id` still to upload, encrypted and ready to go
    /// without this `Messenger`; `None` once every file is uploaded or nothing is
    /// pending. The only network here is learning, once, how many devices will fetch it.
    pub async fn next_upload(&mut self, id: &[u8; 16]) -> Result<Option<UploadJob>> {
        if self
            .store
            .message_expired(&self.local.account, id, now_ms())?
        {
            self.store.pending_media_done(id)?;
            return Ok(None);
        }
        let Some((chat, is_group, bytes, _)) = self.store.pending_media_get(id)? else {
            return Ok(None);
        };
        if !is_group && self.store.is_blocked(&chat)? {
            self.abandon_media(id)?;
            return Ok(None);
        }
        let me = self.local.account;
        let content = Content::decode(bytes.as_slice()).map_err(|_| Error::Malformed)?;
        let Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(m)),
            ..
        })) = content.body.as_ref()
        else {
            return Err(Error::Malformed);
        };
        let all = files_of(m);
        let Some((index, p)) = all.iter().enumerate().find(|(_, p)| p.object_id.is_empty()) else {
            return Ok(None);
        };
        let fetches = self.attachment_fetches(&chat, is_group).await?;
        let idx = u32::try_from(index).map_err(|_| Error::Malformed)?;
        let plain = self.store.file(&me, id, idx)?.ok_or(Error::Malformed)?;
        let meta = crate::attachments::FileMeta {
            content_type: p.content_type.clone(),
            file_name: p.file_name.clone(),
            width: p.width,
            height: p.height,
            duration_ms: p.duration_ms,
            flags: p.flags,
            waveform: p.waveform.clone(),
            caption: p.caption.clone(),
            blurhash: p.blurhash.clone(),
        };
        let (pointer, ciphertext) = crate::attachments::encrypt(&plain, &meta)?;
        Ok(Some(UploadJob {
            id: *id,
            index,
            files: all.len(),
            pointer,
            ciphertext,
            fetches,
        }))
    }

    /// Records an upload done by [`UploadJob::upload`]: the file's pointer, with its object, in
    /// the pending message (kept, so it is never uploaded twice). Nothing happens if the message
    /// was deleted or sent meanwhile.
    pub fn uploaded(&mut self, job: UploadJob, object: [u8; 32]) -> Result<()> {
        if self
            .store
            .message_expired(&self.local.account, &job.id, now_ms())?
        {
            return self.store.pending_media_done(&job.id);
        }
        let Some((_, _, bytes, _)) = self.store.pending_media_get(&job.id)? else {
            return Ok(());
        };
        let mut content = Content::decode(bytes.as_slice()).map_err(|_| Error::Malformed)?;
        let Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(m)),
            ..
        })) = content.body.as_mut()
        else {
            return Err(Error::Malformed);
        };
        let Some(p) = file_of_mut(m, job.index) else {
            return Err(Error::Malformed);
        };
        let mut fresh = job.pointer;
        fresh.object_id = object.to_vec();
        fresh.uploaded_at_ms = now_ms();
        *p = fresh;
        self.store
            .pending_media_update(&job.id, &content.encode_to_vec())
    }

    /// Uploads what a pending photo or file message still needs (each upload kept as it is done,
    /// so none is done twice) and sends it with its own id: 1:1 through the outbox, to a group
    /// as one MLS message. Ends the pending record once the message is on its way.
    pub async fn finish_media(&mut self, id: &[u8; 16]) -> Result<()> {
        while let Some(job) = self.next_upload(id).await? {
            let object = job.upload(&self.net).await?;
            self.uploaded(job, object)?;
        }
        let Some((chat, is_group, bytes, preview)) = self.store.pending_media_get(id)? else {
            return Ok(());
        };
        let me = self.local.account;
        let content = Content::decode(bytes.as_slice()).map_err(|_| Error::Malformed)?;
        let bytes = content.encode_to_vec();
        self.store.set_content(&me, id, &bytes)?;
        if is_group {
            self.send_group_content(&chat, content, &preview).await?;
            self.store.pending_media_done(id)?;
        } else {
            let idem = *random::<16>()?;
            self.store.outbox_put(&idem, &chat, id, &bytes, now_ms())?;
            // From here the outbox keeps it, with its own key for any resend.
            self.store.pending_media_done(id)?;
            match self.deliver(idem, &chat, id, &content).await {
                Ok(()) => {}
                Err(Error::Network) => {
                    log::info!("a file message waits in the outbox: the network failed");
                    self.left_waiting(NETWORK_RETRY_MS);
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// The `idx`-th file of a stored message: from the store, or downloaded, verified and kept.
    pub async fn file(
        &mut self,
        author: &[u8; 16],
        id: &[u8; 16],
        idx: u32,
    ) -> Result<Zeroizing<Vec<u8>>> {
        match self.file_here(author, id, idx)? {
            FileAt::Here(b) => Ok(b),
            FileAt::Fetch(pointer) => {
                let bytes = crate::attachments::download(&self.net, &pointer).await?;
                self.keep_file(author, id, idx, &bytes)?;
                Ok(bytes)
            }
        }
    }

    /// The first half of [`Self::file`], with no network: the file if this device has
    /// it, else the pointer to download it with, without this `Messenger`
    /// ([`crate::attachments::download`]), and keep with [`Self::keep_file`].
    pub fn file_here(&mut self, author: &[u8; 16], id: &[u8; 16], idx: u32) -> Result<FileAt> {
        // Enforce expiry on access, including between scheduled cleanup runs.
        if self.store.viewed(author, id)? || self.store.message_expired(author, id, now_ms())? {
            return Err(Error::Malformed);
        }
        if let Some(b) = self.store.file(author, id, idx)? {
            return Ok(FileAt::Here(b));
        }
        let row = self.store.message(author, id)?.ok_or(Error::Malformed)?;
        attachments_of(&row.content)
            .into_iter()
            .nth(usize::try_from(idx).map_err(|_| Error::Malformed)?)
            .map(FileAt::Fetch)
            .ok_or(Error::Malformed)
    }

    /// How many of a message's files this device has.
    pub fn files_kept(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<u32> {
        self.store.files_kept(author, id)
    }

    /// Keeps a downloaded file (verified and decrypted by [`crate::attachments::download`]).
    pub fn keep_file(
        &mut self,
        author: &[u8; 16],
        id: &[u8; 16],
        idx: u32,
        bytes: &[u8],
    ) -> Result<()> {
        // Downloads run off the actor. A pending fetch may complete after a
        // deletion, expiry or another viewer committing the single open.
        if self.store.viewed(author, id)?
            || self.store.message_expired(author, id, now_ms())?
            || self
                .store
                .message(author, id)?
                .is_none_or(|row| row.content.is_empty())
        {
            return Err(Error::Malformed);
        }
        self.store.put_file(author, id, idx, bytes)
    }

    /// Sends an event about an earlier message (a reaction, an edit, a delete): franked like any
    /// visible message, kept in the outbox until accepted, but not a message of its own.
    async fn send_event(&mut self, to: &[u8; 16], kind: data_message::Kind) -> Result<()> {
        if self.is_group(to) {
            let data = DataMessage {
                group_id: to.to_vec(),
                expire_timer_s: self.store.timer(to)?,
                kind: Some(kind),
            };
            return self.send_group_data(to, data, "").await.map(|_| ());
        }
        self.require_unblocked(to)?;
        let id = *random::<16>()?;
        let sent_at = now_ms();
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: id.to_vec(),
            sent_at_ms: sent_at,
            body: Some(Body::Data(DataMessage {
                expire_timer_s: self.store.timer(to)?,
                kind: Some(kind),
                ..Default::default()
            })),
        };
        let idem = *random::<16>()?;
        self.store
            .outbox_put(&idem, to, &id, &content.encode_to_vec(), sent_at)?;
        match self.deliver(idem, to, &id, &content).await {
            // A direct edit already in the durable outbox will be retried. Keep
            // the local caption consistent with that queue while offline.
            Err(Error::Network) if edits::in_content(&content).is_some() => {
                self.left_waiting(NETWORK_RETRY_MS);
                Ok(())
            }
            result => result,
        }
    }

    fn next_counter(&self, key: &str) -> Result<u64> {
        let n = self
            .store
            .secret(key)?
            .and_then(|v| <[u8; 8]>::try_from(v.as_slice()).ok())
            .map_or(0, u64::from_be_bytes)
            .max(now_ms())
            + 1;
        self.store.put_secret(key, &n.to_be_bytes())?;
        Ok(n)
    }

    /// Reacts to a message in a 1:1 chat (empty `emoji` removes this account's reaction).
    pub async fn react(
        &mut self,
        chat: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
        emoji: &str,
    ) -> Result<()> {
        let counter = self.next_counter("reaction_counter")?;
        let me = self.local.account;
        self.store.react(author, id, &me, emoji, counter)?;
        let r = schema::Reaction {
            target: Some(schema::MessageRef {
                author: author.to_vec(),
                message_id: id.to_vec(),
            }),
            emoji: emoji.into(),
            remove: emoji.is_empty(),
            counter,
            ..Default::default()
        };
        self.send_event(chat, data_message::Kind::Reaction(r)).await
    }

    /// Reacts with an emoticon: `art` (a PNG or WebP of at most 64 KiB and 512 x 512)
    /// goes with the reaction, encrypted as any file, so whoever reads it needs no pack. Its
    /// shortcode stands in wherever the picture can't show.
    pub async fn react_emoticon(
        &mut self,
        chat: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
        shortcode: &str,
        art: &[u8],
    ) -> Result<()> {
        let content_type = crate::inline::image_type(art).ok_or(Error::Malformed)?;
        let size = u64::try_from(art.len()).map_err(|_| Error::Malformed)?;
        if !(1..=songbird_content::validate::MAX_REACTION_PICTURE).contains(&size) {
            return Err(Error::Malformed);
        }
        let (width, height) = crate::pack_art::picture_size(art).ok_or(Error::Malformed)?;
        if width > 512 || height > 512 {
            return Err(Error::Malformed);
        }
        let meta = crate::attachments::FileMeta {
            content_type: content_type.to_owned(),
            file_name: "emoticon".to_owned(),
            width,
            height,
            ..Default::default()
        };
        let fetches = self.attachment_fetches(chat, self.is_group(chat)).await?;
        let (mut pointer, ct) = crate::attachments::encrypt(art, &meta)?;
        let object = crate::attachments::upload(&self.net, &ct, fetches).await?;
        pointer.object_id = object.to_vec();
        pointer.uploaded_at_ms = now_ms();
        let sha = crate::crypto::sha256(&[art]);
        let counter = self.next_counter("reaction_counter")?;
        let me = self.local.account;
        self.store.keep_reaction_picture(&sha, art)?;
        self.store.react_with(
            author,
            id,
            &me,
            shortcode,
            counter,
            Some((&pointer.encode_to_vec(), &sha)),
        )?;
        let r = schema::Reaction {
            target: Some(schema::MessageRef {
                author: author.to_vec(),
                message_id: id.to_vec(),
            }),
            emoji: shortcode.into(),
            remove: false,
            counter,
            picture: Some(pointer),
            picture_sha256: sha.to_vec(),
        };
        self.send_event(chat, data_message::Kind::Reaction(r)).await
    }

    /// Replaces text or the caption of one ordinary photo, GIF or video.
    pub async fn edit(&mut self, chat: &[u8; 16], id: &[u8; 16], text: &str) -> Result<()> {
        let me = self.local.account;
        let row = self.store.message(&me, id)?.ok_or(Error::Malformed)?;
        let now = now_ms();
        if !edits::allows_edit(&row, chat, text, now, true)
            || self.store.message_expired(&me, id, now)?
        {
            return Err(Error::Malformed);
        }
        let revision = row.edit_revision.checked_add(1).ok_or(Error::Malformed)?;
        let e = schema::Edit {
            target_message_id: id.to_vec(),
            text: Some(Text {
                body: text.into(),
                spans: Vec::new(),
            }),
            revision,
        };
        self.send_event(chat, data_message::Kind::Edit(e)).await?;
        self.store.apply_edit(&row, text, revision)
    }

    /// This device's live locations still running: the ones it started (another device of the
    /// account sees them too, but only the one that started a share sends its moves).
    pub fn live_here(&self) -> Result<Vec<crate::store::LiveRow>> {
        let me = self.local.account;
        let here = self
            .store
            .secret("live_here")?
            .map(|v| v.to_vec())
            .unwrap_or_default();
        let ids: Vec<[u8; 16]> = here.as_chunks::<16>().0.to_vec();
        Ok(self
            .store
            .live_locations_by(&me, now_ms())?
            .into_iter()
            .filter(|r| ids.contains(&r.id))
            .collect())
    }

    /// Notes that this device started live location `id` (it sends its moves).
    pub fn mark_live_here(&self, id: &[u8; 16]) -> Result<()> {
        let mut keep: Vec<u8> = self.live_here()?.iter().flat_map(|r| r.id).collect();
        keep.extend_from_slice(id);
        self.store.put_secret("live_here", &keep)
    }

    /// Moves (or, with `stop`, ends) one of this account's live locations and tells the chat.
    /// `Ok(false)` when the share has already ended: nothing is sent.
    pub async fn update_live_location(
        &mut self,
        id: &[u8; 16],
        lat: f64,
        lon: f64,
        accuracy_m: u32,
        stop: bool,
    ) -> Result<bool> {
        let me = self.local.account;
        let Some(row) = self.store.live_location(&me, id)? else {
            return Ok(false);
        };
        let now = now_ms();
        if row.ends_ms <= now {
            return Ok(false);
        }
        let counter = row.counter.saturating_add(1);
        let (lat_e7, lon_e7) = (crate::maps::e7(lat, 90.0), crate::maps::e7(lon, 180.0));
        let accuracy_m = accuracy_m.min(songbird_content::validate::MAX_ACCURACY_M);
        self.store
            .update_live_location(&me, id, lat_e7, lon_e7, accuracy_m, counter, stop, now)?;
        let l = schema::LiveLocation {
            target_message_id: id.to_vec(),
            latitude_e7: lat_e7,
            longitude_e7: lon_e7,
            accuracy_m,
            counter,
            stop,
        };
        self.send_event(&row.chat, data_message::Kind::LiveLocation(l))
            .await?;
        Ok(true)
    }

    /// Deletes one of this account's messages for everyone.
    pub async fn delete_for_everyone(&mut self, chat: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        let me = self.local.account;
        // Only this account's own messages (the recipient checks it too).
        if self
            .store
            .message(&me, id)?
            .is_none_or(|row| row.chat != *chat)
        {
            return Err(Error::Malformed);
        }
        self.store.mark_deleted(&me, id)?;
        let d = schema::Delete {
            target: Some(schema::MessageRef {
                author: me.to_vec(),
                message_id: id.to_vec(),
            }),
        };
        self.send_event(chat, data_message::Kind::Delete(d)).await
    }

    /// Whether this account may delete other people's messages in group `gid` for everyone:
    /// moderators and above (§6; every member checks it as the delete arrives).
    pub fn may_delete_others(&self, gid: &[u8; 16]) -> Result<bool> {
        let roles = self.group_roles(gid)?;
        Ok(roles.may_delete_others(&songbird_types::AccountId::from_bytes(self.local.account)))
    }

    /// A received `Delete`: the author deletes their own; in a group, a moderator or above may
    /// delete anyone's message of that group too (§6, checked here as on the sender).
    fn apply_delete(
        &self,
        chat: &[u8; 16],
        account: &[u8; 16],
        d: &schema::Delete,
    ) -> Result<Option<Received>> {
        let nothing = Ok(Some(Received::Nothing));
        let Some((author, id)) = d.target.as_ref().and_then(|t| {
            Some((
                <[u8; 16]>::try_from(t.author.as_slice()).ok()?,
                <[u8; 16]>::try_from(t.message_id.as_slice()).ok()?,
            ))
        }) else {
            return nothing;
        };
        let Some(row) = self.store.message(&author, &id)? else {
            return nothing;
        };
        if row.chat != *chat || (author != *account && !self.moderates(chat, account)) {
            return nothing;
        }
        self.store.mark_deleted(&author, &id)?;
        Ok(Some(Received::Deleted { author, id }))
    }

    /// Whether `account` may delete others' messages in group `gid`, by the roles this device
    /// holds (false for a chat that isn't a group).
    fn moderates(&self, gid: &[u8; 16], account: &[u8; 16]) -> bool {
        self.group_roles(gid)
            .is_ok_and(|r| r.may_delete_others(&songbird_types::AccountId::from_bytes(*account)))
    }

    /// Deletes another member's message `id` in group `gid` for everyone. Only moderators and
    /// above ([`Self::may_delete_others`]); the message must be one of this group's.
    pub async fn delete_member_message(
        &mut self,
        gid: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
    ) -> Result<()> {
        let me = self.local.account;
        if !self.moderates(gid, &me) {
            return Err(Error::Malformed);
        }
        if self
            .store
            .message(author, id)?
            .is_none_or(|m| m.chat != *gid)
        {
            return Err(Error::Malformed);
        }
        self.store.mark_deleted(author, id)?;
        let d = schema::Delete {
            target: Some(schema::MessageRef {
                author: author.to_vec(),
                message_id: id.to_vec(),
            }),
        };
        self.send_event(gid, data_message::Kind::Delete(d)).await
    }

    /// A locally blocked peer must not receive a new profile key or direct contact.
    pub(crate) fn require_unblocked(&self, account: &[u8; 16]) -> Result<()> {
        if self.store.is_blocked(account)? {
            return Err(Error::Blocked);
        }
        Ok(())
    }

    /// Blocks an account (PROTOCOL §5.11): the server drops its requests and sends to an open
    /// account; this device drops what it still sends; and the profile key is rotated, the new
    /// one shared with every remaining contact, so the old access key stops working. `new_key` is
    /// the rotated profile key, already published with the profile.
    pub async fn block(&mut self, account: &[u8; 16], new_key: &[u8; 32]) -> Result<()> {
        let body = serde_json::json!({ "account": hex(account) })
            .to_string()
            .into_bytes();
        let (status, _) = self.net.api("PUT", "/v1/blocks", body).await?;
        if status != 204 && status != 200 {
            return Err(Error::Server(status));
        }
        self.store.set_blocked(account, true)?;
        self.store.put_secret("profile_key", new_key)?;
        self.announce_profile(0).await
    }

    /// Tells every contact this account's profile changed (PROTOCOL §10.4): sealed, stored and
    /// silent, with this account's profile key (a rotated one reaches them so), so they fetch
    /// the profile again. Blocked accounts are not told. Best effort per contact.
    pub async fn announce_profile(&mut self, version: u64) -> Result<()> {
        // `contacts` leaves blocked accounts out.
        for contact in self.store.contacts()? {
            if contact == self.local.account {
                continue;
            }
            let Ok(devices) = self.devices_of(&contact, false).await else {
                continue;
            };
            let changed = songbird_content::profile::ProfileChanged { version };
            let _ = self
                .send_silent_with(&contact, &devices, Body::ProfileChanged(changed), true)
                .await;
        }
        Ok(())
    }

    /// Unblocks an account (`DELETE /v1/blocks`, the primary only).
    pub async fn unblock(&mut self, account: &[u8; 16]) -> Result<()> {
        let body = serde_json::json!({ "account": hex(account) })
            .to_string()
            .into_bytes();
        let (status, _) = self.net.api("DELETE", "/v1/blocks", body).await?;
        if status != 204 && status != 200 {
            return Err(Error::Server(status));
        }
        self.store.set_blocked(account, false)
    }

    /// Reports the newest `n` messages from `author` (PROTOCOL §5.14), each with its proof: the
    /// server learns those messages and who sent them, nothing else. Answers how many it took.
    pub async fn report(&mut self, author: &[u8; 16], reason: u8, n: u32) -> Result<usize> {
        let franks = self.store.franks(author, n)?;
        self.send_reports(franks.into_iter().map(|f| (*author, f)), reason)
            .await
    }

    /// Reports a group or channel: the newest `n` franked messages other members sent in it,
    /// each against its own sender (PROTOCOL §5.14: a group's shared body may be reported by any
    /// member). Answers how many were accepted.
    pub async fn report_group(&mut self, gid: &[u8; 16], reason: u8, n: u32) -> Result<usize> {
        let me = self.local.account;
        let franks = self.store.franks_in(gid, &me, n)?;
        self.send_reports(franks, reason).await
    }

    async fn send_reports(
        &mut self,
        franks: impl IntoIterator<Item = ([u8; 16], crate::store::Frank)>,
        reason: u8,
    ) -> Result<usize> {
        let mut sent = 0;
        for (author, (stamp, fk, content)) in franks {
            let author = &author;
            let mut body = vec![1, reason];
            body.extend_from_slice(&stamp);
            body.extend_from_slice(author);
            body.extend_from_slice(&fk);
            body.extend_from_slice(
                &u32::try_from(content.len())
                    .map_err(|_| Error::Malformed)?
                    .to_be_bytes(),
            );
            body.extend_from_slice(&content);
            let (status, _) = self.net.api("POST", "/v1/reports", body).await?;
            match status {
                204 | 409 => sent += 1,
                s => return Err(Error::Server(s)),
            }
        }
        Ok(sent)
    }

    /// Tells a 1:1 chat's devices this account started or stopped typing (ephemeral, §5.7).
    /// Only devices with a session hear it: typing never starts a session.
    pub async fn typing(&mut self, to: &[u8; 16], started: bool) -> Result<()> {
        if self.store.is_blocked(to)? {
            return Ok(());
        }
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: random::<16>()?.to_vec(),
            sent_at_ms: now_ms(),
            body: Some(Body::Typing(schema::TypingMessage {
                started,
                group_id: Vec::new(),
            })),
        };
        let (padded, _) = songbird_content::seal(&content, None).map_err(|_| Error::Malformed)?;
        let mut events = Vec::new();
        for (d, _) in self.store.devices(to)? {
            let addr = (*to, d);
            if !self.sessions.has(&addr) {
                continue;
            }
            let env = self.sessions.encrypt(&self.local, &addr, &padded)?;
            self.store.save_sessions(&self.sessions, &addr)?;
            events.push((d, env));
        }
        // Sealed under the contact's access key: the server isn't told who types to
        // whom. A chat with no key (a request), or a server without sealed batches, types
        // identified, unless only sealed sends are allowed.
        let access = if *to == self.local.account {
            None
        } else {
            self.store
                .profile_key(to)?
                .map(|k| songbird_keys::sealed::access_key(&k))
        };
        self.send_typing(access, events).await
    }

    /// Direct typing may go identified unless [`Self::sealed_only`] is set.
    async fn send_typing(
        &self,
        access: Option<[u8; 16]>,
        events: Vec<([u8; 16], Vec<u8>)>,
    ) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        if let Some(access) = access {
            let batch = songbird_proto::ephemeral::SealedBatch {
                events: events
                    .iter()
                    .map(|(d, e)| (songbird_types::DeviceId::from_bytes(*d), e.clone()))
                    .collect(),
            };
            if let Ok(bytes) = batch.encode()
                && self
                    .net
                    .ephemeral_sealed(bytes, access)
                    .await
                    .unwrap_or(true)
            {
                // Taken, or lost on the way: never sent again identified.
                return Ok(());
            }
        }
        if self.sealed_only {
            return Ok(());
        }
        for (d, env) in events {
            let _ = self.net.ephemeral(d, env).await;
        }
        Ok(())
    }

    /// Tells group `gid`'s other members this account started or stopped typing (PROTOCOL §5.7):
    /// the same ephemeral message with the group named, sent pairwise to each member
    /// device of the group's own MLS state that already has a session with this one. Groups of
    /// more than [`GROUP_TYPING_DEVICES`] devices get none: the fan-out would cost more than
    /// "typing" is worth.
    pub async fn group_typing(&mut self, gid: &[u8; 16], started: bool) -> Result<()> {
        let accounts = self.account_cache(gid)?;
        if accounts.len() > GROUP_TYPING_DEVICES {
            return Ok(());
        }
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: random::<16>()?.to_vec(),
            sent_at_ms: now_ms(),
            body: Some(Body::Typing(schema::TypingMessage {
                started,
                group_id: gid.to_vec(),
            })),
        };
        let (padded, _) = songbird_content::seal(&content, None).map_err(|_| Error::Malformed)?;
        // Only the encrypted payload names the group. One sealed batch per
        // contact, with no identified fallback and no ratchet advance for
        // devices we cannot reach privately.
        let mut contacts = std::collections::BTreeMap::new();
        for (device, account) in accounts {
            if account != self.local.account && self.sessions.has(&(account, device)) {
                contacts
                    .entry(account)
                    .or_insert_with(Vec::new)
                    .push(device);
            }
        }
        for (account, devices) in contacts {
            if self.store.is_blocked(&account)? {
                continue;
            }
            let Some(key) = self.store.profile_key(&account)? else {
                continue;
            };
            let mut events = Vec::with_capacity(devices.len());
            for device in devices {
                let addr = (account, device);
                let env = self.sessions.encrypt(&self.local, &addr, &padded)?;
                self.store.save_sessions(&self.sessions, &addr)?;
                events.push((songbird_types::DeviceId::from_bytes(device), env));
            }
            let batch = songbird_proto::ephemeral::SealedBatch { events };
            if let Ok(bytes) = batch.encode() {
                let _ = self
                    .net
                    .ephemeral_sealed(bytes, songbird_keys::sealed::access_key(&key))
                    .await;
            }
        }
        Ok(())
    }

    /// Whether `device` of `account` is a member of group `gid` as this device knows it: in the
    /// group's MLS state, and named for that account.
    fn device_in_group(&self, gid: &[u8; 16], account: &[u8; 16], device: &[u8; 16]) -> bool {
        self.group_devices(gid).is_ok_and(|v| v.contains(device))
            && self
                .account_cache(gid)
                .is_ok_and(|c| c.get(device) == Some(account))
    }

    /// Sends a location the user picked on the map (PROTOCOL §5.4 `LocationPin`).
    pub async fn send_location(
        &mut self,
        to: &[u8; 16],
        lat: f64,
        lon: f64,
        name: &str,
    ) -> Result<[u8; 16]> {
        let message = schema::Message {
            location: Some(schema::LocationPin {
                latitude_e7: crate::maps::e7(lat, 90.0),
                longitude_e7: crate::maps::e7(lon, 180.0),
                name: name.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let data = DataMessage {
            kind: Some(data_message::Kind::Message(message)),
            ..Default::default()
        };
        self.send_data(to, data, "Location").await
    }

    /// Sends a visible message (franked) to a 1:1 chat.
    pub async fn send_data(
        &mut self,
        to: &[u8; 16],
        mut data: DataMessage,
        preview: &str,
    ) -> Result<[u8; 16]> {
        self.require_unblocked(to)?;
        if matches!(data.kind, Some(data_message::Kind::Message(_))) {
            data.expire_timer_s = self.store.timer(to)?;
        }
        let id = *random::<16>()?;
        let sent_at = now_ms();
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: id.to_vec(),
            sent_at_ms: sent_at,
            body: Some(Body::Data(data)),
        };
        let bytes = content.encode_to_vec();
        self.store.insert_message(
            &MessageRow {
                chat: *to,
                author: self.local.account,
                id,
                sent_ms: sent_at,
                stored_ms: sent_at,
                text: preview.into(),
                content: bytes.clone(),
                status: Status::Sending,
                edit_revision: 0,
            },
            false,
        )?;
        let idem = *random::<16>()?;
        self.store.outbox_put(&idem, to, &id, &bytes, sent_at)?;
        match self.deliver(idem, to, &id, &content).await {
            Ok(()) => Ok(id),
            // Offline: it waits in the outbox (status Sending) and goes on the next flush.
            Err(Error::Network) => {
                log::info!("a message waits in the outbox: the network failed");
                self.left_waiting(NETWORK_RETRY_MS);
                Ok(id)
            }
            Err(e) => Err(e),
        }
    }

    /// Retries everything in the outbox (after a reconnect): photo and file messages still to
    /// upload first, in the order they were written, then the messages waiting to be sent.
    pub async fn flush_outbox(&mut self) -> Result<()> {
        for id in self.store.pending_media()? {
            match self.finish_media(&id).await {
                Ok(()) => {}
                // Still no connection: the rest waits too.
                Err(Error::Network) => return Err(Error::Network),
                Err(_) => self.abandon_media(&id)?,
            }
        }
        self.flush_queued().await
    }

    /// Calls `tell` with the wait (ms) each time a send leaves a message waiting in an outbox:
    /// the host tries [`Self::flush_queued`] again after it while connected.
    pub fn on_outbox_waiting(&mut self, tell: impl Fn(u32) + Send + 'static) {
        self.waiting = OutboxWaiting(Some(Box::new(tell)));
    }

    /// Whether a message still waits in the 1:1 or the group outbox.
    ///
    /// # Errors
    /// The store's.
    pub fn outbox_waits(&self) -> Result<bool> {
        if !self.private_work()?.is_empty() || self.late_soon()? || self.invited_lately()? {
            return Ok(true);
        }
        Ok(!self.store.outbox()?.is_empty())
    }

    /// Tells the host that a message waits in an outbox, to try again after `ms`.
    pub(crate) fn left_waiting(&self, ms: u32) {
        if let Some(tell) = &self.waiting.0 {
            tell(ms);
        }
    }

    /// [`Self::flush_outbox`] without the photos still to upload (a host uploads those itself,
    /// without holding this `Messenger`): the 1:1 outbox, then the group outbox. A message that
    /// can't go (its recipient's device list is gone or doesn't verify) stays in the outbox and
    /// holds up nobody else's; without a network nothing goes, so the rest isn't tried.
    pub async fn flush_queued(&mut self) -> Result<()> {
        let mut failed = None;
        for (idem, chat, id, bytes) in self.store.outbox()? {
            let content = Content::decode(bytes.as_slice()).map_err(|_| Error::Malformed)?;
            // Recover an edit interrupted between queuing it and updating its
            // local target. A replay or a superseded revision is a no-op.
            if let Some(edit) = edits::in_content(&content) {
                edits::receive(
                    &self.store,
                    &chat,
                    &self.local.account,
                    edit,
                    content.sent_at_ms,
                )?;
            }
            match self.deliver(idem, &chat, &id, &content).await {
                Ok(()) => {}
                Err(Error::Network) => return Err(Error::Network),
                Err(e) => {
                    log::info!("a queued message can't go now: {e}");
                    failed.get_or_insert(e);
                }
            }
        }
        self.flush_private().await?;
        failed.map_or(Ok(()), Err)
    }

    /// [`Self::ensure_sessions`] for a message: `false` when a device of `to` linked moments ago
    /// hasn't published its keys, the message then waiting in the outbox (still Sending) to be
    /// tried again shortly, the outbox's waits doubling while it still waits.
    async fn sessions_or_wait(
        &mut self,
        to: &[u8; 16],
        devices: &[([u8; 16], [u8; 32])],
    ) -> Result<bool> {
        match self.ensure_sessions(to, devices).await {
            Ok(()) => Ok(true),
            Err(Error::KeysPending) => {
                log::info!(
                    "a message waits in the outbox: a device of its recipient has no keys yet"
                );
                self.left_waiting(KEYS_RETRY_MS);
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// The sending node follows the registry asynchronously. If the signed list
    /// still names each "extra" device with the same key, keep its session for
    /// in-flight replies. Back off through the existing outbox timer.
    async fn refresh_recipients(
        &mut self,
        to: &[u8; 16],
        mismatch: &DeviceMismatch,
        devices: &mut Vec<([u8; 16], [u8; 32])>,
    ) -> Result<bool> {
        let fresh = self.devices_of(to, true).await?;
        if !mismatch.extra.is_empty()
            && mismatch.stale.is_empty()
            && mismatch.missing.is_empty()
            && same_recipients(devices, &fresh)
            && mismatch
                .extra
                .iter()
                .all(|d| fresh.iter().any(|(id, _)| id == d.as_slice()))
        {
            self.left_waiting(KEYS_RETRY_MS);
            return Ok(false);
        }
        self.on_mismatch(to, mismatch)?;
        *devices = fresh;
        Ok(true)
    }

    async fn deliver(
        &mut self,
        idem: [u8; 16],
        to: &[u8; 16],
        id: &[u8; 16],
        content: &Content,
    ) -> Result<()> {
        // An older installation can still have work queued for a blocked peer.
        if self.store.is_blocked(to)? {
            return self.fail_delivery(idem, id);
        }
        let franking = *random::<32>()?;
        // Writing to someone shares this account's profile key with them (a request is an
        // invitation to talk; a reply accepts theirs): their messages are no longer a request.
        if *to != self.local.account {
            self.store.set_accepted(to)?;
        }
        let profile_key = self.outgoing_profile_key()?.map(|k| *k);
        let (padded, commitment) =
            songbird_content::seal_with_profile_key(content, Some(franking), profile_key)
                .map_err(|_| Error::Malformed)?;
        let padded = Zeroizing::new(padded);
        // A key the server kept refusing is stale (rotated, its notice missed): the message
        // goes as a request, which reaches a contact who accepts requests.
        let refused = self.access_refused.get(&idem).copied().unwrap_or(0);
        let access = if refused >= ACCESS_TRIES {
            None
        } else {
            self.store
                .profile_key(to)?
                .map(|k| songbird_keys::sealed::access_key(&k))
        };
        let hints = SendHints {
            access,
            request: access.is_none(),
            commitment,
            silent: matches!(&content.body, Some(Body::Data(DataMessage {
                kind: Some(data_message::Kind::Message(msg)), ..
            })) if !msg.story_id.is_empty()),
            ..SendHints::default()
        };
        let mut devices = self.devices_of(to, false).await?;
        for _ in 0..=MISMATCH_RETRIES {
            // A device of theirs with no keys yet: the message waits in the outbox.
            if !self.sessions_or_wait(to, &devices).await? {
                return Ok(());
            }
            let mut recipients = Vec::with_capacity(devices.len());
            for (d, _) in &devices {
                recipients.push((*d, self.sessions.encrypt(&self.local, &(*to, *d), &padded)?));
            }
            self.save_sessions_of(to, &devices)?;
            let (status, how) = match self.submit(to, idem, hints, recipients).await {
                Ok(sent) => sent,
                // Only sealed sends are allowed, and this one couldn't go sealed: it
                // fails, with why, for the user to see and retry.
                Err(Error::NotSealed(why)) => {
                    log::info!("a message wasn't sent: it couldn't go sealed ({why:?})");
                    self.store.set_sent_as(&self.local.account, id, why)?;
                    break;
                }
                Err(e) => return Err(e),
            };
            match status {
                SendStatus::Accepted => {
                    self.access_refused.remove(&idem);
                    self.store.set_sent_as(&self.local.account, id, how)?;
                    self.store.advance(&self.local.account, id, Status::Sent)?;
                    self.store.outbox_done(&idem)?;
                    if self.net.delay_transcripts() && !mirrored_event(content) {
                        self.schedule_transcript(to, id, content, &franking);
                    } else {
                        self.mirror_accepted(to, content, &franking).await;
                    }
                    return Ok(());
                }
                SendStatus::DeviceMismatch(m) => {
                    if !self.refresh_recipients(to, &m, &mut devices).await? {
                        return Ok(());
                    }
                }
                SendStatus::Rejected {
                    reason: reason @ (RejectReason::RateLimited | RejectReason::Unavailable),
                    retry_after_ms,
                } => {
                    // Stays in the outbox for the next flush.
                    log::info!(
                        "a message waits in the outbox: the server answered {reason:?}, \
                         try again in {retry_after_ms} ms"
                    );
                    self.left_waiting(retry_after_ms);
                    return Ok(());
                }
                // The contact's access key, not shown yet in the server's copy of the directory
                // (published moments ago) or stale: it stays in the outbox and is tried again
                // shortly, then as a request. Marking it failed lost it for good.
                SendStatus::Rejected {
                    reason: RejectReason::AccessRequired,
                    ..
                } if access.is_some() => {
                    let n = refused.saturating_add(1);
                    self.access_refused.insert(idem, n);
                    log::info!(
                        "a message waits in the outbox: the server refused the contact's access \
                         key ({n} of {ACCESS_TRIES})"
                    );
                    self.left_waiting(ACCESS_RETRY_MS);
                    return Ok(());
                }
                SendStatus::Rejected { reason, .. } => {
                    log::warn!("a message wasn't sent: the server refused it ({reason:?})");
                    break;
                }
            }
        }
        self.fail_delivery(idem, id)
    }

    fn fail_delivery(&mut self, idem: [u8; 16], id: &[u8; 16]) -> Result<()> {
        self.access_refused.remove(&idem);
        self.store
            .advance(&self.local.account, id, Status::Failed)?;
        self.store.outbox_done(&idem)
    }

    /// Sends a 1:1 envelope set to `to`'s devices: sealed when `to` is another account whose
    /// access key `hints` carry, so the server isn't told who sent it; identified when
    /// it's this account (the server knows its own devices), a message request (identified by
    /// design), or the server takes no sealed send now. With [`Self::sealed_only`]
    /// anything but the first two fails with [`Error::NotSealed`] instead, and so does a
    /// request. A retry makes the same choice with the same key: a sealed send stored but
    /// unanswered is answered from its idempotency record the next time.
    pub(crate) async fn submit(
        &mut self,
        to: &[u8; 16],
        idempotency_key: [u8; 16],
        hints: SendHints,
        recipients: Vec<(DeviceIdBytes, Vec<u8>)>,
    ) -> Result<(SendStatus, SentAs)> {
        self.require_unblocked(to)?;
        let how = if *to == self.local.account {
            SentAs::Own
        } else if hints.request {
            SentAs::Request
        } else if let Some(access) = hints.access {
            let sealed = SendHints {
                access: None,
                ..hints
            };
            match self
                .net
                .send_sealed(idempotency_key, sealed, recipients.clone(), access)
                .await?
            {
                Sealed::Sent(status) => {
                    if status == SendStatus::Accepted {
                        self.store.clear_sealed_refusals(to)?;
                    }
                    return Ok((status, SentAs::Sealed));
                }
                Sealed::Off => SentAs::ServerOff,
                Sealed::Refused => {
                    // Only outside strict mode: the check is an identified request, and its
                    // timing would tell the server whose sealed send it refused.
                    if !self.sealed_only {
                        self.check_refusal(to).await;
                    }
                    SentAs::Refused
                }
            }
        } else {
            SentAs::Request
        };
        if self.sealed_only && how != SentAs::Own {
            return Err(Error::NotSealed(how));
        }
        Ok((
            self.net.send(idempotency_key, hints, recipients).await?,
            how,
        ))
    }

    /// After the server refused `to`'s access key: if the profile key they shared
    /// still opens their current profile, the key was right and the server contradicted
    /// itself, which counts toward telling the user. A key that no longer opens it was stale
    /// (they changed it): nothing is wrong. Best effort.
    async fn check_refusal(&mut self, to: &[u8; 16]) {
        let Ok(Some(key)) = self.store.profile_key(to) else {
            return;
        };
        let body = serde_json::json!({ "account": hex(to) })
            .to_string()
            .into_bytes();
        let Ok((200, answer)) = self.net.api("POST", "/v1/profile/fetch", body).await else {
            return;
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&answer) else {
            return;
        };
        let (Some(version), Some(blob)) = (
            v.get("version").and_then(serde_json::Value::as_u64),
            v.get("profile")
                .and_then(serde_json::Value::as_str)
                .and_then(|h| unhex_vec(h).ok()),
        ) else {
            return;
        };
        if songbird_content::profile::open(&key, version, &blob).is_ok() {
            log::warn!("the server refused a sealed send with an access key it should take");
            self.unexplained_refusal(to);
        }
    }

    /// Counts a refusal the server couldn't explain in `chat`, and leaves the notice in it when
    /// they keep coming.
    pub(crate) fn unexplained_refusal(&self, chat: &[u8; 16]) {
        let now = now_ms();
        if self.store.note_sealed_refusal(chat, now).unwrap_or(false) {
            let _ = self
                .store
                .add_chat_notice(chat, now, crate::store::NOTICE_SEALED_REFUSED, 0);
        }
    }

    /// Forgets the sessions with the devices the server named as changed or unknown.
    ///
    /// A server that reads the directory a moment late calls a device linked just now unknown
    /// too. Only the signed list says that a device is gone, and reading it forgets the session
    /// ([`Self::devices_of`]). Until then the session stays: what that device sends on it could
    /// never be opened without.
    pub(crate) fn on_mismatch(&mut self, to: &[u8; 16], m: &DeviceMismatch) -> Result<()> {
        let listed = self.store.devices(to)?;
        let gone = m
            .extra
            .iter()
            .filter(|d| !listed.iter().any(|(id, _)| id == d.as_slice()));
        for d in m.stale.iter().chain(gone) {
            if let Ok(d) = <[u8; 16]>::try_from(d.as_slice()) {
                self.sessions.remove(&(*to, d));
                self.store.save_sessions(&self.sessions, &(*to, d))?;
            }
        }
        Ok(())
    }

    pub(crate) fn save_sessions_of(
        &mut self,
        account: &[u8; 16],
        devices: &[([u8; 16], [u8; 32])],
    ) -> Result<()> {
        for (d, _) in devices {
            self.store.save_sessions(&self.sessions, &(*account, *d))?;
        }
        Ok(())
    }

    async fn mirror_accepted(&mut self, to: &[u8; 16], content: &Content, franking: &[u8; 32]) {
        // Events have no row for the deferred worker. Flush the message
        // created in this same burst before its events.
        if self.net.delay_transcripts() && Box::pin(self.flush_transcripts()).await.is_err() {
            log::warn!("could not flush prior linked-device messages");
        }
        let _ = self.sync_sent(to, content, franking).await;
    }

    fn schedule_transcript(
        &mut self,
        to: &[u8; 16],
        id: &[u8; 16],
        content: &Content,
        franking: &[u8; 32],
    ) {
        // This reference queue only accepts messages. Mirrored events travel directly.
        if !matches!(
            &content.body,
            Some(Body::Data(DataMessage {
                kind: Some(data_message::Kind::Message(_)),
                ..
            }))
        ) {
            return;
        }
        // Avoid writing a queue entry for the common single-device case. An unknown
        // roster still needs send_own's fetch.
        if self
            .store
            .devices(&self.local.account)
            .is_ok_and(|d| matches!(d.as_slice(), [(only, _)] if *only == self.local.device))
        {
            return;
        }
        // As before, transcript failures cannot turn an accepted send into a failed one.
        if self
            .store
            .queue_transcript(to, id, franking, now_ms(), &content.encode_to_vec())
            .is_ok()
        {
            self.net.wake_transcripts();
        } else {
            log::warn!("could not queue a linked-device transcript");
        }
    }

    /// Send this burst's best-effort transcripts in order. Never sync a deleted row.
    pub async fn flush_transcripts(&mut self) -> Result<()> {
        while let Some((row, key)) = self.store.next_transcript(&self.local.account, now_ms())? {
            if let Ok(content) = Content::decode(row.content.as_slice()) {
                // A reconnect or the next burst will revalidate and retry. A permanent
                // failure must not hold up the remaining copies.
                if let Err(
                    e @ (Error::Network | Error::KeysPending | Error::Server(429 | 500..=599)),
                ) = self.sync_sent(&row.chat, &content, &key).await
                {
                    return Err(e);
                }
            }
            self.store.finish_transcript(&row.id)?;
        }
        Ok(())
    }

    /// Tells this account's other devices what was sent (best effort: a failure here never
    /// fails the send; they also learn of it from the chat's later traffic).
    async fn sync_sent(
        &mut self,
        to: &[u8; 16],
        content: &Content,
        franking: &[u8; 32],
    ) -> Result<()> {
        let sync = SyncMessage {
            kind: Some(sync_message::Kind::Sent(SentTranscript {
                chat: Some(ChatRef {
                    account: to.to_vec(),
                    group_id: Vec::new(),
                }),
                broadcast_to: Vec::new(),
                content: content.encode_to_vec(),
                franking_key: franking.to_vec(),
                stored_at_ms: now_ms(),
            })),
        };
        self.send_own(Body::Sync(sync)).await
    }

    /// Sends `body` to this account's other devices. The list is fetched when none is kept (a
    /// device just linked), and fetched again once when the server says it changed (another
    /// device was linked or removed since): the device then knows, and notices, its new devices.
    pub(crate) async fn send_own(&mut self, body: Body) -> Result<()> {
        let me = self.local.account;
        let this = self.local.device;
        let mut force = false;
        loop {
            let mine: Vec<_> = self
                .devices_of(&me, force)
                .await?
                .into_iter()
                .filter(|(d, _)| *d != this)
                .collect();
            if mine.is_empty() {
                return Ok(());
            }
            match self.send_silent(&me, &mine, body.clone()).await {
                Err(Error::Server(409)) if !force => force = true,
                other => return other,
            }
        }
    }

    /// Tells this account's other devices where the history for `device`, just linked, is:
    /// only that device acts on it.
    ///
    /// # Errors
    /// The server's or the network's.
    pub async fn send_history(
        &mut self,
        device: [u8; 16],
        archive: schema::AttachmentPointer,
        secret: &[u8; 32],
        messages: u32,
    ) -> Result<()> {
        use songbird_content::schema::HistoryTransfer;
        self.send_own(Body::Sync(SyncMessage {
            kind: Some(sync_message::Kind::History(HistoryTransfer {
                device: device.to_vec(),
                archive: Some(archive),
                secret: secret.to_vec(),
                messages,
            })),
        }))
        .await
    }

    /// Sends `body` to this account's other devices, silent, kept by the server at most
    /// `expire_s` undelivered.
    pub(crate) async fn send_own_expiring(&mut self, body: Body, expire_s: u32) -> Result<()> {
        let me = self.local.account;
        let this = self.local.device;
        let mut force = false;
        loop {
            let mine: Vec<_> = self
                .devices_of(&me, force)
                .await?
                .into_iter()
                // Every other device: a send to this account must reach all its devices, and
                // the server isn't told which one a note is for (the sealed note names it).
                .filter(|(d, _)| *d != this)
                .collect();
            if mine.is_empty() {
                return Ok(());
            }
            let content = Content {
                version: songbird_content::VERSION,
                required_version: 1,
                message_id: random::<16>()?.to_vec(),
                sent_at_ms: now_ms(),
                body: Some(body.clone()),
            };
            let (padded, _) =
                songbird_content::seal(&content, None).map_err(|_| Error::Malformed)?;
            self.ensure_sessions(&me, &mine).await?;
            let mut recipients = Vec::with_capacity(mine.len());
            for (d, _) in &mine {
                recipients.push((*d, self.sessions.encrypt(&self.local, &(me, *d), &padded)?));
            }
            self.save_sessions_of(&me, &mine)?;
            let hints = SendHints {
                expire_after_s: Some(expire_s),
                silent: true,
                ..SendHints::default()
            };
            match self.net.send(*random::<16>()?, hints, recipients).await? {
                SendStatus::Accepted => return Ok(()),
                SendStatus::DeviceMismatch(m) if !force => {
                    self.on_mismatch(&me, &m)?;
                    force = true;
                }
                SendStatus::DeviceMismatch(m) => {
                    self.on_mismatch(&me, &m)?;
                    return Err(Error::Server(409));
                }
                SendStatus::Rejected { .. } => return Err(Error::Server(0)),
            }
        }
    }

    /// Mirror a published frame or removal silently to the account's other devices.
    /// # Errors
    /// Device directory, storage, or private delivery failure.
    pub async fn sync_own_story(&mut self, id: [u8; 16], deleted: bool) -> Result<()> {
        let now = now_ms();
        let mut update = schema::OwnStorySync {
            id: id.to_vec(),
            sent_at_ms: now,
            deleted,
            ..Default::default()
        };
        let mut ttl = 86_400;
        if !deleted {
            let Some(frame) = self
                .store
                .my_stories(self.local.account, now)?
                .into_iter()
                .find(|f| f.id == id)
            else {
                return Ok(());
            };
            update.audience = self.store.story_recipients(&id, now)?;
            update.repliers = self.store.story_repliers(&id)?;
            if update.audience.is_empty() {
                return Ok(());
            }
            update.post = Some(frame.post);
            update.sent_at_ms = frame.expires_ms.saturating_sub(86_400_000);
            ttl = u32::try_from(frame.expires_ms.saturating_sub(now).div_ceil(1000))
                .unwrap_or(86_400)
                .clamp(1, 86_400);
        }
        self.send_own_expiring(
            Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::OwnStory(update)),
            }),
            ttl,
        )
        .await
    }

    /// Deliver one private story frame to an accepted peer, without a chat entry.
    ///
    /// # Errors
    /// A closed audience, invalid frame, storage or delivery failure.
    pub async fn send_story(
        &mut self,
        to: &[u8; 16],
        id: [u8; 16],
        sent: u64,
        post: schema::Story,
    ) -> Result<()> {
        if !self.store.stories_enabled()?
            || self.local.account == *to
            || self.is_group(to)
            || !self.store.is_accepted(to)?
            || self.store.is_blocked(to)?
            || self.store.profile_key(to)?.is_none()
        {
            return Err(Error::Malformed);
        }
        songbird_content::validate::story(&post).map_err(|_| Error::Malformed)?;
        let devices = self.devices_of(to, false).await?;
        if devices.is_empty() {
            return Err(Error::Malformed);
        }
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: id.to_vec(),
            sent_at_ms: sent,
            body: Some(Body::Story(post)),
        };
        self.submit_silent(to, &devices, content, false).await
    }

    /// Report a real, visible frame to its author, at most once per device.
    /// # Errors
    /// Storage or delivery failure.
    pub async fn view_story(&mut self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        if !self.read_receipts || !self.store.needs_story_view(author, id, now_ms())? {
            return Ok(());
        }
        self.send_story_control(author, Body::StoryView(id.to_vec()))
            .await?;
        self.store.mark_story_seen(author, id)
    }

    /// Respond privately to a live, visible frame with its author's explicit grant.
    /// # Errors
    /// Unavailable post, disallowed response, storage or delivery failure.
    pub async fn respond_story(
        &mut self,
        author: &[u8; 16],
        id: &[u8; 16],
        like: Option<bool>,
        text: String,
    ) -> Result<()> {
        if !self.store.stories(now_ms())?.iter().any(|f| {
            f.id == *id
                && f.author == *author
                && if like.is_some() {
                    f.post.allow_likes
                } else {
                    f.post.allow_replies
                }
        }) {
            return Err(Error::Malformed);
        }
        self.send_story_control(
            author,
            Body::StoryResponse(schema::StoryResponse {
                id: id.to_vec(),
                like,
                text,
            }),
        )
        .await?;
        if let Some(value) = like {
            self.store.set_story_like(author, id, value)?;
        }
        Ok(())
    }

    /// Retract a post for one member of its original audience.
    /// # Errors
    /// Storage or delivery failure.
    pub async fn delete_story_for(&mut self, peer: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        self.send_story_control(peer, Body::StoryDelete(id.to_vec()))
            .await
    }

    async fn send_story_control(&mut self, peer: &[u8; 16], body: Body) -> Result<()> {
        if *peer == self.local.account
            || self.is_group(peer)
            || self.store.is_blocked(peer)?
            || !self.store.is_accepted(peer)?
        {
            return Err(Error::Malformed);
        }
        let devices = self.devices_of(peer, false).await?;
        if devices.is_empty() {
            return Err(Error::Malformed);
        }
        self.send_silent(peer, &devices, body).await
    }

    async fn send_silent(
        &mut self,
        to: &[u8; 16],
        devices: &[([u8; 16], [u8; 32])],
        body: Body,
    ) -> Result<()> {
        self.send_silent_with(to, devices, body, false).await
    }

    async fn send_silent_with(
        &mut self,
        to: &[u8; 16],
        devices: &[([u8; 16], [u8; 32])],
        body: Body,
        share_profile_key: bool,
    ) -> Result<()> {
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: random::<16>()?.to_vec(),
            sent_at_ms: now_ms(),
            body: Some(body),
        };
        Box::pin(self.submit_silent(to, devices, content, share_profile_key)).await
    }

    async fn submit_silent(
        &mut self,
        to: &[u8; 16],
        devices: &[([u8; 16], [u8; 32])],
        content: Content,
        share_profile_key: bool,
    ) -> Result<()> {
        let pk = if share_profile_key {
            Some(*self.profile_key()?)
        } else {
            None
        };
        // Stories are visible even though they never wake the recipient with a chat alert.
        let frank = if matches!(content.body, Some(Body::Story(_) | Body::StoryResponse(_))) {
            Some(*random::<32>()?)
        } else {
            None
        };
        let (padded, commitment) = songbird_content::seal_with_profile_key(&content, frank, pk)
            .map_err(|_| Error::Malformed)?;
        let access = if *to == self.local.account {
            None
        } else {
            self.store
                .profile_key(to)?
                .map(|k| songbird_keys::sealed::access_key(&k))
        };
        let hints = SendHints {
            access,
            commitment,
            silent: true,
            ..SendHints::default()
        };
        let accepting = share_profile_key
            && matches!(&content.body, Some(Body::RequestResponse(r)) if r.action == i32::from(schema::request_response::Action::Accept));
        let retry_list = accepting
            || matches!(
                &content.body,
                Some(Body::Story(_) | Body::StoryDelete(_) | Body::StoryResponse(_))
            );
        let idem = *random::<16>()?;
        let mut refreshed = None;
        loop {
            let targets = refreshed.as_deref().unwrap_or(devices);
            self.ensure_sessions(to, targets).await?;
            let mut recipients = Vec::with_capacity(targets.len());
            for (d, _) in targets {
                recipients.push((*d, self.sessions.encrypt(&self.local, &(*to, *d), &padded)?));
            }
            self.save_sessions_of(to, targets)?;
            match self.submit(to, idem, hints, recipients).await?.0 {
                SendStatus::Accepted => return Ok(()),
                // A mismatch guarantees non-storage. Retry these controls once with
                // the same content and idempotency key after verifying the list.
                // Keep sessions if only the send replica lags the signed list.
                SendStatus::DeviceMismatch(m) if retry_list && refreshed.is_none() => {
                    let mut fresh = devices.to_vec();
                    if !self.refresh_recipients(to, &m, &mut fresh).await? {
                        self.net.wait_for_directory().await;
                        fresh = self.devices_of(to, true).await?;
                    }
                    refreshed = Some(fresh);
                }
                SendStatus::DeviceMismatch(m) => {
                    if !accepting {
                        self.on_mismatch(to, &m)?;
                    }
                    return Err(Error::Server(409));
                }
                // Stories have no ordinary chat outbox. Only retry explicit
                // short service refusals, never an ambiguous network error.
                SendStatus::Rejected {
                    reason: RejectReason::Unavailable,
                    retry_after_ms: 0..=1_000,
                } if matches!(
                    &content.body,
                    Some(Body::Story(_) | Body::StoryDelete(_) | Body::StoryResponse(_))
                ) =>
                {
                    return Err(Error::Server(503));
                }
                SendStatus::Rejected { .. } => return Err(Error::Server(0)),
            }
        }
    }

    /// The contacts presence may reach (§10.5): accounts that shared their profile key, with
    /// their devices and access keys. Their device lists are read from the store (fetched for an
    /// account not seen yet).
    pub async fn presence_peers(&mut self) -> Result<Vec<([u8; 16], Vec<[u8; 16]>, [u8; 16])>> {
        let mut out = Vec::new();
        for c in self.store.chats()? {
            if c.group || c.id == self.local.account {
                continue;
            }
            let Some(key) = self.store.profile_key(&c.id)? else {
                continue;
            };
            if self.store.is_blocked(&c.id)? {
                continue;
            }
            let devices: Vec<[u8; 16]> = match self.devices_of(&c.id, false).await {
                Ok(d) => d.into_iter().map(|(d, _)| d).collect(),
                Err(_) => continue,
            };
            out.push((c.id, devices, songbird_keys::sealed::access_key(&key)));
        }
        Ok(out)
    }

    /// Seals `content` for one device of `account` in a Signal session (sealed sender): what an
    /// ephemeral event (presence) or an attention event carries.
    pub async fn seal_for(
        &mut self,
        account: &[u8; 16],
        device: &[u8; 16],
        content: &Content,
    ) -> Result<Vec<u8>> {
        self.require_unblocked(account)?;
        let (padded, _) = songbird_content::seal(content, None).map_err(|_| Error::Malformed)?;
        let devices: Vec<([u8; 16], [u8; 32])> = self
            .devices_of(account, false)
            .await?
            .into_iter()
            .filter(|(d, _)| d == device)
            .collect();
        if devices.is_empty() {
            return Err(Error::Verify);
        }
        self.ensure_sessions(account, &devices).await?;
        let sealed = self
            .sessions
            .encrypt(&self.local, &(*account, *device), &padded)?;
        self.save_sessions_of(account, &devices)?;
        Ok(sealed)
    }

    /// This account's presence as a `Content` to seal.
    pub fn presence_content(p: &songbird_content::presence::Presence) -> Result<Content> {
        Ok(Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: random::<16>()?.to_vec(),
            sent_at_ms: now_ms(),
            body: Some(Body::Presence(p.clone())),
        })
    }

    /// Nudges a contact: an attention event sealed for each of their devices (§10.5). The server
    /// drops it when over a budget, blocked or offline; nothing tells whether it arrived.
    pub async fn nudge(&mut self, account: &[u8; 16]) -> Result<usize> {
        self.require_unblocked(account)?;
        // A nudge names its sender: the server keeps a budget per pair.
        if self.sealed_only {
            return Err(Error::NotSealed(SentAs::Nudge));
        }
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: random::<16>()?.to_vec(),
            sent_at_ms: now_ms(),
            body: Some(Body::Attention(songbird_content::presence::Attention {
                kind: i32::from(songbird_content::presence::AttentionKind::Nudge),
            })),
        };
        let devices: Vec<[u8; 16]> = self
            .devices_of(account, false)
            .await?
            .into_iter()
            .map(|(d, _)| d)
            .collect();
        let mut sent = 0;
        for d in devices {
            let sealed = self.seal_for(account, &d, &content).await?;
            self.net.attention(d, sealed).await?;
            sent += 1;
        }
        Ok(sent)
    }

    /// An event from the attention class (§10.5): a nudge from a contact. Anything else, and
    /// anything from a blocked account, is nothing.
    pub async fn receive_attention(&mut self, envelope: &[u8]) -> Result<Received> {
        let Ok(inner) = Sessions::open(&self.local, envelope) else {
            dropped!("a sealed envelope that doesn't open");
            return Ok(Received::Nothing);
        };
        let (account, device) = (inner.account, inner.device);
        if account == self.local.account || self.store.is_blocked(&account)? {
            return Ok(Received::Nothing);
        }
        let identity = self
            .devices_of(&account, false)
            .await
            .ok()
            .and_then(|v| v.into_iter().find(|(d, _)| *d == device).map(|(_, k)| k));
        let Ok(dec) = self
            .sessions
            .decrypt(&self.local, &mut self.prekeys, inner, identity)
        else {
            return Ok(Received::Nothing);
        };
        self.store.save_received(
            &self.sessions,
            &(account, device),
            dec.new_session.then_some(&self.prekeys),
        )?;
        let Ok(opened) = songbird_content::open(&dec.plaintext) else {
            return Ok(Received::Nothing);
        };
        match opened.content.body {
            Some(Body::Attention(a))
                if a.kind == i32::from(songbird_content::presence::AttentionKind::Nudge) =>
            {
                Ok(Received::Nudge { account })
            }
            _ => Ok(Received::Nothing),
        }
    }

    /// Status safe to show for a message this account sent (PROTOCOL §5.6).
    #[must_use]
    pub fn visible_status(&self, status: Status) -> Status {
        if self.read_receipts {
            status
        } else {
            status.min(Status::Delivered)
        }
    }

    /// Keep incoming playback local even when a receipt isn't allowed (§5.6, §5.10).
    pub async fn mark_played(&mut self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        if *author == self.local.account {
            return Ok(());
        }
        let Some(row) = self.store.message(author, id)? else {
            return Ok(());
        };
        self.store.advance(author, id, Status::Played)?;
        if !self.read_receipts || self.store.is_blocked(author)? {
            return Ok(());
        }
        if self.is_group(&row.chat) {
            self.queue_group_receipt(&row.chat, author, id, receipt_message::Kind::Played)?;
            return self.flush_group_receipts().await;
        }
        if row.chat != *author || self.is_request(author)? {
            return Ok(());
        }
        self.send_receipt(author, &[*id], receipt_message::Kind::Played)
            .await
    }

    /// Whether `id` is one of this device's groups (else a 1:1 chat's account).
    pub fn is_group(&self, id: &[u8; 16]) -> bool {
        self.known_group_chat(*id).unwrap_or(true)
            || self.has_private_group(*id).unwrap_or(true)
            || self.private_left(*id).unwrap_or(true)
    }

    /// Applies a received event (`data` in `chat`, from `account`): reactions, edits, deletes,
    /// votes, closes, pins and timer changes. `None` for a visible message (the caller stores
    /// it); `Some(Received::Nothing)` for an event refused (wrong author, unknown target).
    /// Keeps `account`'s reaction `r` to `author`'s message `id` when it is newer than the one
    /// held.
    fn apply_reaction(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        account: &[u8; 16],
        r: &schema::Reaction,
    ) -> Result<Option<Received>> {
        let emoji = if r.remove {
            String::new()
        } else {
            r.emoji.clone()
        };
        // An emoticon's picture, fetched when it is first shown.
        let picture = match (
            &r.picture,
            <[u8; 32]>::try_from(r.picture_sha256.as_slice()),
        ) {
            (Some(p), Ok(sha)) if !r.remove => Some((p.encode_to_vec(), sha)),
            _ => None,
        };
        if self.store.react_with(
            author,
            id,
            account,
            &emoji,
            r.counter,
            picture.as_ref().map(|(p, s)| (p.as_slice(), s)),
        )? {
            return Ok(Some(Received::Reaction {
                author: *author,
                id: *id,
                reactor: *account,
                emoji,
            }));
        }
        Ok(Some(Received::Nothing))
    }

    pub(crate) fn apply_event(
        &self,
        chat: &[u8; 16],
        account: &[u8; 16],
        data: &DataMessage,
        sent_ms: u64,
    ) -> Result<Option<Received>> {
        let target = |t: Option<&schema::MessageRef>| {
            t.and_then(|t| {
                Some((
                    <[u8; 16]>::try_from(t.author.as_slice()).ok()?,
                    <[u8; 16]>::try_from(t.message_id.as_slice()).ok()?,
                ))
            })
        };
        let nothing = Ok(Some(Received::Nothing));
        match &data.kind {
            Some(data_message::Kind::Reaction(r)) => {
                let Some((author, id)) = target(r.target.as_ref()) else {
                    return nothing;
                };
                // A direct peer can react before the sent copy reaches us.
                // Preserve that ordering, but never apply across known chats.
                if self
                    .store
                    .message(&author, &id)?
                    .is_some_and(|m| m.chat != *chat)
                {
                    return nothing;
                }
                self.apply_reaction(&author, &id, account, r)
            }
            Some(data_message::Kind::Edit(e)) => {
                edits::receive(&self.store, chat, account, e, sent_ms).map(Some)
            }
            Some(data_message::Kind::Delete(d)) => self.apply_delete(chat, account, d),
            Some(data_message::Kind::LiveLocation(l)) => self.apply_live(chat, account, l),
            Some(data_message::Kind::LocationDecline(d)) => {
                let Some(request) = target(d.request.as_ref()) else {
                    return nothing;
                };
                self.apply_decline(chat, account, request, sent_ms)
            }
            Some(data_message::Kind::TimerChange(t)) => {
                self.store.set_timer(chat, t.expire_timer_s)?;
                Ok(Some(Received::TimerChanged {
                    chat: *chat,
                    by: *account,
                    secs: t.expire_timer_s,
                }))
            }
            Some(data_message::Kind::SceneChange(c)) => {
                Ok(Some(self.apply_scene(chat, account, data, c)))
            }
            Some(data_message::Kind::Pin(p)) => {
                let Some((author, id)) = target(p.target.as_ref()) else {
                    return nothing;
                };
                // In a group, only those its roles let pin (§6, checked by clients).
                if self.is_group(chat)
                    && !self
                        .group_roles(chat)?
                        .may_pin(&songbird_types::AccountId::from_bytes(*account))
                {
                    return nothing;
                }
                // Only a message of this chat is pinned here.
                if self
                    .store
                    .message(&author, &id)?
                    .is_none_or(|m| m.chat != *chat)
                {
                    return nothing;
                }
                let until = if p.unpin {
                    0
                } else {
                    // Replaying a pin on another of our devices must not extend it.
                    let now = now_ms();
                    let from = if *account == self.local.account {
                        sent_ms.min(now)
                    } else {
                        now
                    };
                    from.saturating_add(u64::from(p.duration_s) * 1000)
                };
                self.store.set_pin(chat, &author, &id, until)?;
                Ok(Some(Received::Pinned {
                    chat: *chat,
                    author,
                    id,
                    until_ms: until,
                }))
            }
            Some(data_message::Kind::PollVote(_) | data_message::Kind::PollClose(_)) => {
                self.apply_poll(chat, account, data)
            }
            Some(data_message::Kind::Rsvp(r)) => self.apply_rsvp(chat, account, r),
            Some(data_message::Kind::Message(_)) | None => Ok(None),
            // Kinds with no behaviour on this device yet are not shown as messages.
            Some(_) => nothing,
        }
    }

    /// A decline of location request `request`, by `account` in `chat`, sent at
    /// `sent_ms` (see [`Self::apply_event`]).
    fn apply_decline(
        &self,
        chat: &[u8; 16],
        account: &[u8; 16],
        (author, id): ([u8; 16], [u8; 16]),
        sent_ms: u64,
    ) -> Result<Option<Received>> {
        // Only someone asked declines, and only a request of this chat (one not here yet is
        // kept against its chat; the card reads only its own chat's answers).
        if author == *account
            || self
                .store
                .message(&author, &id)?
                .is_some_and(|r| r.chat != *chat || !is_location_request(&r))
        {
            return Ok(Some(Received::Nothing));
        }
        // Its time is when it was sent, as an answer's is, so a decline that arrives late
        // doesn't hide a place sent after it.
        if self
            .store
            .decline_location(&author, &id, account, chat, sent_ms)?
        {
            return Ok(Some(Received::LocationDeclined {
                chat: *chat,
                author,
                id,
            }));
        }
        Ok(Some(Received::Nothing))
    }

    /// A live location's update (see [`Self::apply_event`]): only the sharer moves their own
    /// share, in its own chat, while it lasts; an update older than one applied changes nothing
    /// (the store checks both).
    fn apply_live(
        &self,
        chat: &[u8; 16],
        account: &[u8; 16],
        l: &schema::LiveLocation,
    ) -> Result<Option<Received>> {
        let nothing = Ok(Some(Received::Nothing));
        let Ok(id) = <[u8; 16]>::try_from(l.target_message_id.as_slice()) else {
            return nothing;
        };
        let in_chat = self
            .store
            .live_location(account, &id)?
            .is_some_and(|r| r.chat == *chat);
        if in_chat
            && self.store.update_live_location(
                account,
                &id,
                l.latitude_e7,
                l.longitude_e7,
                l.accuracy_m.min(songbird_content::validate::MAX_ACCURACY_M),
                l.counter,
                l.stop,
                now_ms(),
            )?
        {
            return Ok(Some(Received::LiveLocation {
                chat: *chat,
                author: *account,
                id,
            }));
        }
        nothing
    }

    /// A vote or a poll's closing (see [`Self::apply_event`]).
    fn apply_poll(
        &self,
        chat: &[u8; 16],
        account: &[u8; 16],
        data: &DataMessage,
    ) -> Result<Option<Received>> {
        let target = |t: Option<&schema::MessageRef>| {
            t.and_then(|t| {
                Some((
                    <[u8; 16]>::try_from(t.author.as_slice()).ok()?,
                    <[u8; 16]>::try_from(t.message_id.as_slice()).ok()?,
                ))
            })
        };
        let nothing = Ok(Some(Received::Nothing));
        match &data.kind {
            Some(data_message::Kind::PollVote(v)) => {
                let Some((author, id)) = target(v.poll.as_ref()) else {
                    return nothing;
                };
                let Some(poll) = self.poll_in_chat(chat, &author, &id)? else {
                    return nothing;
                };
                // A vote counts only for a poll still open, with options it has, at most one
                // unless it allows several (an empty vote retracts).
                let n = u32::try_from(poll.options.len()).unwrap_or(0);
                let mut seen = std::collections::HashSet::new();
                let valid = v.options.iter().all(|o| *o < n && seen.insert(*o))
                    && (poll.multiple_choice || v.options.len() <= 1);
                if !valid || self.store.poll_heads(&author, &id)?.is_some() {
                    return nothing;
                }
                if self
                    .store
                    .put_vote(&author, &id, account, v.counter, &v.options)?
                {
                    return Ok(Some(Received::PollChanged { author, id }));
                }
                nothing
            }
            Some(data_message::Kind::PollClose(c)) => {
                let Some((author, id)) = target(c.poll.as_ref()) else {
                    return nothing;
                };
                // Only the poll's author closes it.
                if author != *account || self.poll_in_chat(chat, &author, &id)?.is_none() {
                    return nothing;
                }
                let heads: Vec<([u8; 16], u64)> = c
                    .heads
                    .iter()
                    .filter_map(|h| {
                        Some((<[u8; 16]>::try_from(h.voter.as_slice()).ok()?, h.counter))
                    })
                    .collect();
                if self.store.close_poll(&author, &id, &heads)? {
                    return Ok(Some(Received::PollChanged { author, id }));
                }
                nothing
            }
            _ => nothing,
        }
    }

    /// The `PollCreate` of a stored message.
    /// A received answer to an event: kept when it names an event of this chat, a known answer
    /// and a newer counter than the one kept for that person.
    fn apply_rsvp(
        &self,
        chat: &[u8; 16],
        account: &[u8; 16],
        r: &schema::Rsvp,
    ) -> Result<Option<Received>> {
        let nothing = Ok(Some(Received::Nothing));
        let Some((author, id)) = r.event.as_ref().and_then(|t| {
            Some((
                <[u8; 16]>::try_from(t.author.as_slice()).ok()?,
                <[u8; 16]>::try_from(t.message_id.as_slice()).ok()?,
            ))
        }) else {
            return nothing;
        };
        let known = matches!(
            schema::rsvp::Answer::try_from(r.answer),
            Ok(schema::rsvp::Answer::Going
                | schema::rsvp::Answer::Maybe
                | schema::rsvp::Answer::Declined)
        );
        let Some(row) = self.store.message(&author, &id)? else {
            return nothing;
        };
        if !known || row.chat != *chat || !is_event(&row) {
            return nothing;
        }
        if self
            .store
            .rsvp(&author, &id, account, r.answer, r.counter)?
        {
            return Ok(Some(Received::RsvpChanged {
                chat: *chat,
                author,
                id,
            }));
        }
        nothing
    }

    /// Answers event `id` (by `author`) in `chat` for everyone in it: `answer` is
    /// [`schema::rsvp::Answer`]'s value (going, maybe or declined); the last answer counts.
    pub async fn rsvp(
        &mut self,
        chat: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
        answer: schema::rsvp::Answer,
    ) -> Result<()> {
        let counter = self.next_counter("rsvp_counter")?;
        let kind = data_message::Kind::Rsvp(schema::Rsvp {
            event: Some(schema::MessageRef {
                author: author.to_vec(),
                message_id: id.to_vec(),
            }),
            answer: answer.into(),
            counter,
        });
        self.own_event(chat, kind).await
    }

    /// Declines location request `id` (by `author`) in `chat` for everyone in it.
    pub async fn decline_location(
        &mut self,
        chat: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
    ) -> Result<()> {
        let kind = data_message::Kind::LocationDecline(schema::LocationDecline {
            request: Some(schema::MessageRef {
                author: author.to_vec(),
                message_id: id.to_vec(),
            }),
        });
        self.own_event(chat, kind).await
    }

    /// An event's answers: each person's last one.
    pub fn rsvps(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<Vec<([u8; 16], i32)>> {
        self.store.rsvps(author, id)
    }

    fn poll_in_chat(
        &self,
        chat: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
    ) -> Result<Option<schema::PollCreate>> {
        Ok(self
            .store
            .message(author, id)?
            .filter(|row| row.chat == *chat)
            .and_then(|row| poll_in(&row.content)))
    }

    /// A poll's tally: votes per option, the options this account chose, whether it is closed.
    /// A closed poll counts only each voter's vote with exactly the counter it was closed with.
    pub fn poll_tally(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
    ) -> Result<(Vec<u32>, Vec<u32>, bool)> {
        let result = self.poll_results(author, id)?;
        Ok((result.counts, result.mine, result.closed))
    }

    /// Count a voter's entire ballot or none of it. Counts and avatars always use the
    /// same close heads, including when a linked device replaces or retracts a vote.
    pub fn poll_results(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<PollResults> {
        let Some(poll) = self
            .store
            .message(author, id)?
            .and_then(|row| poll_in(&row.content))
        else {
            return Ok(PollResults::default());
        };
        let n = poll.options.len();
        let heads = self.store.poll_heads(author, id)?;
        let mut result = PollResults {
            counts: vec![0; n],
            faces: vec![Vec::new(); n],
            closed: heads.is_some(),
            mine: Vec::new(),
        };
        for (voter, counter, options) in self.store.votes(author, id)? {
            if heads
                .as_ref()
                .is_some_and(|h| !h.contains(&(voter, counter)))
                || (!poll.multiple_choice && options.len() > 1)
                || options
                    .iter()
                    .any(|o| !usize::try_from(*o).is_ok_and(|i| i < n))
            {
                continue;
            }
            for i in options.iter().filter_map(|o| usize::try_from(*o).ok()) {
                if let Some((count, faces)) = result.counts.get_mut(i).zip(result.faces.get_mut(i))
                {
                    *count += 1;
                    if faces.len() < 3 {
                        faces.push(voter);
                    }
                }
            }
            if voter == self.local.account {
                result.mine = options;
            }
        }
        Ok(result)
    }

    /// Sends a visible message to a chat (1:1 or group).
    pub async fn send_message(
        &mut self,
        target: impl Into<crate::send_target::SendTarget>,
        mut message: schema::Message,
        preview: &str,
    ) -> Result<[u8; 16]> {
        let target = target.into();
        let chat = &target.chat();
        target.apply(self, &mut message)?;
        let data = DataMessage {
            kind: Some(data_message::Kind::Message(message)),
            ..Default::default()
        };
        if self.is_group(chat) {
            let data = DataMessage {
                group_id: chat.to_vec(),
                expire_timer_s: self.store.timer(chat)?,
                ..data
            };
            return self.send_group_data(chat, data, preview).await;
        }
        self.send_data(chat, data, preview).await
    }

    /// Sends one photo or video to be viewed once (1:1 or group): each receiving device shows
    /// it once, then deletes it ([`Self::view_once_opened`]). Uploaded for every device that
    /// fetches it, as other files are.
    pub async fn send_view_once(
        &mut self,
        target: impl Into<crate::send_target::SendTarget>,
        bytes: &[u8],
        meta: &crate::attachments::FileMeta,
    ) -> Result<[u8; 16]> {
        let target = target.into();
        let chat = &target.chat();
        let fetches = self.attachment_fetches(chat, self.is_group(chat)).await?;
        let (mut p, ct) = crate::attachments::encrypt(bytes, meta)?;
        let id = crate::attachments::upload(&self.net, &ct, fetches).await?;
        p.object_id = id.to_vec();
        p.uploaded_at_ms = now_ms();
        let video = p.content_type.starts_with("video/");
        let message = schema::Message {
            attachments: vec![p],
            view_once: true,
            ..Default::default()
        };
        let preview = if video {
            "View once video"
        } else {
            "View once photo"
        };
        let id = self.send_message(target, message, preview).await?;
        // The sender keeps no copy to view again.
        self.store.mark_viewed(&self.local.account, &id)?;
        Ok(id)
    }

    /// Whether a view-once message was opened here already (its file is gone).
    pub fn view_once_opened(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<bool> {
        self.store.viewed(author, id)
    }

    /// Claim one opening after decoding, before presentation. Only a successful
    /// caller may show the content. The marker and file deletion commit together.
    pub fn consume_view_once(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        let tx = self
            .store
            .db_ref()
            .unchecked_transaction()
            .map_err(|_| Error::Storage)?;
        if *author == self.local.account
            || self.store.viewed(author, id)?
            || self.store.message_expired(author, id, now_ms())?
            || self
                .store
                .message(author, id)?
                .is_none_or(|row| !view_once_in(&row.content))
            || self.store.files_kept(author, id)? == 0
        {
            return Err(Error::Malformed);
        }
        self.store.drop_files(author, id)?;
        self.store.mark_viewed(author, id)?;
        tx.commit().map_err(|_| Error::Storage)
    }

    /// Sends a poll (2 to 12 options).
    pub async fn send_poll(
        &mut self,
        target: impl Into<crate::send_target::SendTarget>,
        question: &str,
        options: &[String],
        multiple: bool,
        correct_option: Option<u32>,
    ) -> Result<[u8; 16]> {
        let target = target.into();
        let message = schema::Message {
            poll: Some(schema::PollCreate {
                question: question.to_owned(),
                options: options.to_vec(),
                multiple_choice: multiple,
                correct_option,
            }),
            ..Default::default()
        };
        songbird_content::validate::content(&Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: vec![0; 16],
            sent_at_ms: 1,
            body: Some(Body::Data(DataMessage {
                kind: Some(data_message::Kind::Message(message.clone())),
                ..Default::default()
            })),
        })
        .map_err(|_| Error::Malformed)?;
        let label = if correct_option.is_some() {
            "Quiz"
        } else {
            "Poll"
        };
        self.send_message(target, message, &format!("{label}: {question}"))
            .await
    }

    /// Applies one of this account's own events here first (as anyone else will), then sends it.
    async fn own_event(&mut self, chat: &[u8; 16], kind: data_message::Kind) -> Result<()> {
        let me = self.local.account;
        let data = DataMessage {
            kind: Some(kind),
            ..Default::default()
        };
        if matches!(
            self.apply_event(chat, &me, &data, now_ms())?,
            None | Some(Received::Nothing)
        ) {
            return Err(Error::Malformed);
        }
        let Some(kind) = data.kind else {
            return Err(Error::Malformed);
        };
        self.send_event(chat, kind).await
    }

    /// Votes in a poll (replacing this account's earlier vote; no options retracts it).
    pub async fn vote(
        &mut self,
        chat: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
        options: &[u32],
    ) -> Result<()> {
        let counter = self.next_counter("vote_counter")?;
        let kind = data_message::Kind::PollVote(schema::PollVote {
            poll: Some(schema::MessageRef {
                author: author.to_vec(),
                message_id: id.to_vec(),
            }),
            options: options.to_vec(),
            counter,
        });
        self.own_event(chat, kind).await
    }

    /// Closes this account's own poll: only the votes counted now count, for everyone.
    pub async fn close_poll(&mut self, chat: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        let me = self.local.account;
        let heads: Vec<schema::VoteHead> = self
            .store
            .votes(&me, id)?
            .into_iter()
            .map(|(voter, counter, _)| schema::VoteHead {
                voter: voter.to_vec(),
                counter,
            })
            .collect();
        let kind = data_message::Kind::PollClose(schema::PollClose {
            poll: Some(schema::MessageRef {
                author: me.to_vec(),
                message_id: id.to_vec(),
            }),
            heads,
        });
        self.own_event(chat, kind).await
    }

    /// Pins a message for `duration_s` (24 hours, 7 days or 30 days), or unpins it.
    pub async fn pin(
        &mut self,
        chat: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
        duration_s: u32,
        unpin: bool,
    ) -> Result<()> {
        let kind = data_message::Kind::Pin(schema::Pin {
            target: Some(schema::MessageRef {
                author: author.to_vec(),
                message_id: id.to_vec(),
            }),
            unpin,
            duration_s: if unpin { 0 } else { duration_s },
        });
        self.own_event(chat, kind).await
    }

    /// Sets a chat's disappearing timer (0: off) for everyone in it.
    pub async fn set_timer(&mut self, chat: &[u8; 16], secs: u32) -> Result<()> {
        if secs != 0
            && !(songbird_content::validate::MIN_TIMER_S..=songbird_content::validate::MAX_TIMER_S)
                .contains(&secs)
        {
            return Err(Error::Malformed);
        }
        self.store.set_timer(chat, secs)?;
        self.send_event(
            chat,
            data_message::Kind::TimerChange(schema::TimerChange {
                expire_timer_s: secs,
            }),
        )
        .await
    }

    /// A scene the other person of a 1:1 chat set for both: only someone this account
    /// accepted, and only in their own chat; a message request sets nothing.
    fn apply_scene(
        &self,
        chat: &[u8; 16],
        account: &[u8; 16],
        data: &DataMessage,
        c: &schema::SceneChange,
    ) -> Received {
        let request = self.is_request(account).unwrap_or(true);
        if !data.group_id.is_empty() || *chat != *account || request {
            return Received::Nothing;
        }
        let scene = SharedScene::of(c);
        if !c.pack_id.is_empty() && scene.is_none() {
            return Received::Nothing;
        }
        Received::SceneChanged {
            chat: *chat,
            by: *account,
            scene,
        }
    }

    /// Sets a 1:1 chat's scene for both people (`None`: takes the shared one away).
    ///
    /// # Errors
    /// [`Error::Malformed`] for a group, or a scene out of bounds; the send's.
    pub async fn send_scene(&mut self, chat: &[u8; 16], scene: Option<&SharedScene>) -> Result<()> {
        if self.is_group(chat) {
            return Err(Error::Malformed);
        }
        if let Some(s) = scene {
            let fits = (1..=200).contains(&s.object)
                && s.x <= 1000
                && s.y <= 1000
                && (100..=500).contains(&s.zoom)
                && (s.strength == 0 || (5..=100).contains(&s.strength));
            if !fits {
                return Err(Error::Malformed);
            }
        }
        let kind = data_message::Kind::SceneChange(SharedScene::change(scene));
        self.send_event(chat, kind).await
    }

    /// An installed pack's key, which installs it elsewhere.
    pub fn pack_key(&self, id: &[u8; 16]) -> Result<Option<Zeroizing<[u8; 32]>>> {
        Ok(self
            .packs()?
            .into_iter()
            .find(|p| p.id == *id)
            .map(|p| p.key))
    }

    /// A chat's disappearing timer (0: off).
    pub fn timer(&self, chat: &[u8; 16]) -> Result<u32> {
        self.store.timer(chat)
    }

    /// Deletes every message whose time is up; answers them (chat, author, id).
    pub fn expire_messages(&mut self) -> Result<Vec<crate::store::ChatMessage>> {
        self.store.purge_expired(now_ms())
    }

    /// A chat's pinned messages now: (author, id, until).
    pub fn pins(&self, chat: &[u8; 16]) -> Result<Vec<crate::store::PinRow>> {
        self.store.pins(chat, now_ms())
    }

    /// Keeps a scene set for both in `chat` (by `by`; `None`: the scene was taken away) for the
    /// app to apply when it next runs: a notification pass installs no pack, which
    /// could be a video past its memory. The newest per chat is kept, at most
    /// 64 chats.
    ///
    /// # Errors
    /// The store's.
    pub fn defer_scene(
        &self,
        chat: &[u8; 16],
        by: &[u8; 16],
        scene: Option<&SharedScene>,
    ) -> Result<()> {
        let mut kept = deferred::decode(
            self.store
                .secret(deferred::KEY)?
                .as_ref()
                .map(|v| v.as_slice()),
        );
        kept.retain(|(c, _, _)| c != chat);
        kept.push((*chat, *by, SharedScene::change(scene).encode_to_vec()));
        if kept.len() > deferred::MAX {
            let over = kept.len() - deferred::MAX;
            kept.drain(..over);
        }
        self.store
            .put_secret(deferred::KEY, &deferred::encode(&kept))
    }

    /// Takes the scenes [`Self::defer_scene`] kept, oldest first, clearing them: a chat, who
    /// set it, and the scene (`None`: taken away).
    ///
    /// # Errors
    /// The store's.
    pub fn take_deferred_scenes(&self) -> Result<Vec<DeferredScene>> {
        let Some(bytes) = self.store.secret(deferred::KEY)? else {
            return Ok(Vec::new());
        };
        let kept = deferred::decode(Some(bytes.as_slice()));
        self.store.put_secret(deferred::KEY, &[])?;
        Ok(kept
            .into_iter()
            .filter_map(|(chat, by, change)| {
                let change = schema::SceneChange::decode(change.as_slice()).ok()?;
                Some((chat, by, SharedScene::of(&change)))
            })
            .collect())
    }

    /// Keeps a delivered receipt for `id` (by `author`) to send with [`Self::flush_receipts`]:
    /// stored with the message, so one that fails to go (offline, suspended, a stale device
    /// list) goes later instead of never.
    fn queue_delivered(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        let mut pending = receipts::decode(
            self.store
                .secret(receipts::KEY)?
                .as_ref()
                .map(|v| v.as_slice()),
        );
        receipts::push(&mut pending, *author, *id);
        self.store
            .put_secret(receipts::KEY, &receipts::encode(&pending))
    }

    /// Whether receipts or private read marks wait to go.
    pub fn receipts_waiting(&self) -> Result<bool> {
        Ok(!receipts::decode(
            self.store
                .secret(receipts::KEY)?
                .as_ref()
                .map(|v| v.as_slice()),
        )
        .is_empty()
            || self.group_receipts_waiting()?
            || self.store.reads_waiting()?)
    }

    /// Sends the receipts waiting: in groups one group message each, else one
    /// delivered receipt per author. Those that don't go stay for the next call. A 409 (the
    /// author's devices changed) fetches their list and tries once more, as a message does.
    pub async fn flush_receipts(&mut self) -> Result<()> {
        let groups = self.flush_group_receipts().await;
        let direct = self.flush_direct_receipts().await;
        let linked = self.flush_linked_reads().await;
        groups.and(direct).and(linked)
    }

    async fn flush_linked_reads(&mut self) -> Result<()> {
        while let Some((end, read)) = self.store.next_reads()? {
            let body = Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::Read(read)),
            });
            if let Err(error) = self.send_own(body).await {
                // A just-restored connection can precede directory readiness.
                // Use the outbox's bounded backoff instead of waiting a minute.
                self.left_waiting(NETWORK_RETRY_MS);
                return Err(error);
            }
            self.store.finish_reads(end)?;
        }
        Ok(())
    }

    async fn flush_direct_receipts(&mut self) -> Result<()> {
        let pending = receipts::decode(
            self.store
                .secret(receipts::KEY)?
                .as_ref()
                .map(|v| v.as_slice()),
        );
        if pending.is_empty() {
            return Ok(());
        }
        let mut kept = Vec::new();
        let mut first_error = None;
        let mut retry_soon = false;
        for (author, ids) in receipts::by_author(&pending) {
            let result = self
                .send_receipt(&author, &ids, receipt_message::Kind::Delivered)
                .await;
            match result {
                Ok(()) => {}
                // An account that is gone, or this device no longer may write to: dropped.
                Err(Error::Server(403 | 404 | 410)) => {
                    log::info!("a delivered receipt was dropped: its author is gone");
                }
                Err(e) => {
                    retry_soon |= matches!(e, Error::KeysPending | Error::Server(409));
                    kept.extend(ids.iter().map(|id| (author, *id)));
                    first_error.get_or_insert(e);
                }
            }
        }
        self.store
            .put_secret(receipts::KEY, &receipts::encode(&kept))?;
        // A newly linked device may still be publishing keys or waiting for the
        // send replica to catch up. Use the existing outbox timer.
        if retry_soon {
            self.left_waiting(KEYS_RETRY_MS);
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Sends receipts for `ids` (messages by `author`) at `kind`.
    pub async fn send_receipt(
        &mut self,
        author: &[u8; 16],
        ids: &[[u8; 16]],
        kind: receipt_message::Kind,
    ) -> Result<()> {
        if ids.is_empty()
            || *author == self.local.account
            || self.store.is_blocked(author)?
            || (kind != receipt_message::Kind::Delivered
                && (!self.read_receipts || self.is_request(author)?))
        {
            return Ok(());
        }
        let mut devices = self.devices_of(author, false).await?;
        for batch in ids.chunks(songbird_content::validate::MAX_BATCH) {
            let body = || {
                Body::Receipt(ReceiptMessage {
                    kind: kind.into(),
                    group_id: Vec::new(),
                    message_ids: batch.iter().map(|i| i.to_vec()).collect(),
                    up_to: Vec::new(),
                })
            };
            // The sender might have linked another device since the
            // message arrived. A stale list must not lose a read receipt.
            match self.send_silent(author, &devices, body()).await {
                Err(Error::Server(409)) => {
                    devices = self.devices_of(author, true).await?;
                    self.send_silent(author, &devices, body()).await?;
                }
                other => other?,
            }
        }
        Ok(())
    }

    /// Marks a chat read and tells the authors. A message request is read here only: its
    /// sender learns nothing until it is accepted, as the request's screen promises (PROTOCOL
    /// §5.10).
    pub async fn mark_read(&mut self, chat: &[u8; 16]) -> Result<()> {
        // Own-device read state is private even with external receipts disabled
        // or a pending request. Never send these marks to another account.
        let devices = self.store.devices(&self.local.account)?;
        let sync = !matches!(devices.as_slice(), [(only, _)] if *only == self.local.device);
        let unread = self
            .store
            .read_and_queue(chat, &self.local.account, sync.then(now_ms))?;
        if sync && !unread.is_empty() && self.flush_linked_reads().await.is_err() {
            // The queue is durable. Reconnect or the next receipt flush retries.
            log::info!("linked read marks are waiting");
        }
        if !self.read_receipts {
            return Ok(());
        }
        // A group's go into the group.
        if self.is_group(chat) {
            for (author, id) in &unread {
                self.queue_group_receipt(chat, author, id, receipt_message::Kind::Read)?;
            }
            return self.flush_group_receipts().await;
        }
        if self.is_request(chat)? {
            return Ok(());
        }
        let ids: Vec<_> = unread.iter().map(|(_, id)| *id).collect();
        self.send_receipt(chat, &ids, receipt_message::Kind::Read)
            .await
    }

    /// Handles one delivered envelope. Every change is stored before this returns; the caller
    /// then acknowledges its `seq`. Unreadable envelopes answer `Nothing` (they must not block
    /// the mailbox).
    #[allow(
        clippy::too_many_lines,
        reason = "one match over the content kinds, read top to bottom"
    )]
    pub async fn receive(&mut self, envelope: &[u8]) -> Result<Received> {
        if let Some(sealed) = songbird_proto::private_group::welcome(envelope) {
            return match self.receive_private_welcome(sealed).await {
                Err(
                    Error::Malformed
                    | Error::Verify
                    | Error::Duplicate
                    | Error::TooFarAhead
                    | Error::NoSession
                    | Error::UnknownPrekey
                    | Error::Server(404 | 410),
                ) => Ok(Received::Nothing),
                other => other,
            };
        }
        let (stamp, envelope) = match Stamp::split(envelope) {
            Ok((s, rest)) => (Some(s), rest),
            Err(_) if songbird_proto::envelope::is_reserved(envelope) => {
                return self.system(envelope).await;
            }
            Err(_) => (None, envelope),
        };
        let Ok(inner) = Sessions::open(&self.local, envelope) else {
            dropped!("an envelope that doesn't open");
            return Ok(Received::Nothing);
        };
        let (account, device) = (inner.account, inner.device);
        // A blocked account's messages are dropped here too (sealed senders, old access keys).
        if account != self.local.account && self.store.is_blocked(&account)? {
            dropped!("a message from a blocked account");
            return Ok(Received::Nothing);
        }
        let mut identity = self
            .store
            .devices(&account)?
            .into_iter()
            .find(|(d, _)| *d == device)
            .map(|(_, k)| k);
        // A first message from a device this one doesn't know yet needs its identity key from
        // the sender's signed device list. When that list can't be fetched just now, the
        // message isn't dropped: the error keeps it on the server, so it comes again (found on
        // two iPhones: the first of five photos to a new contact was lost for good).
        let mut unreachable = None;
        if identity.is_none() {
            match self.devices_of(&account, true).await {
                Ok(v) => identity = v.into_iter().find(|(d, _)| *d == device).map(|(_, k)| k),
                Err(e) if passing(&e) => unreachable = Some(e),
                Err(_) => {}
            }
        }
        let dec = match self
            .sessions
            .decrypt(&self.local, &mut self.prekeys, inner, identity)
        {
            Ok(dec) => dec,
            Err(reason) => {
                if let Some(e) = unreachable {
                    return Err(e);
                }
                match reason {
                    Error::Duplicate => dropped!("a previously used message counter"),
                    Error::UnknownPrekey => dropped!("a message naming an unavailable prekey"),
                    Error::NoSession => dropped!("no matching session opened the message"),
                    _ => dropped!("a message that doesn't decrypt"),
                }
                return Ok(Received::Nothing);
            }
        };
        self.store.save_received(
            &self.sessions,
            &(account, device),
            dec.new_session.then_some(&self.prekeys),
        )?;
        let Ok(opened) = songbird_content::open(&dec.plaintext) else {
            dropped!("a message whose content doesn't open");
            return Ok(Received::Nothing);
        };
        if let Some(pk) = opened.profile_key
            && account != self.local.account
            && self.store.set_profile_key(&account, &pk)?
        {
            self.new_profile_keys.push(account);
        }
        let content = opened.content.clone();
        match &content.body {
            Some(Body::Data(data)) => {
                // Visible messages from another account must be franked and the stamp must open.
                let franked_ok = stamp.is_some_and(|s| opened.franking_matches(&s.commitment));
                if account != self.local.account && !franked_ok {
                    dropped!("a message without a valid franking stamp");
                    return Ok(Received::Nothing);
                }
                if let Some(data_message::Kind::Message(msg)) = &data.kind
                    && !msg.story_id.is_empty()
                    && !self
                        .store
                        .allows_story_message(&account, &msg.story_id, now_ms())?
                {
                    return Ok(Received::Nothing);
                }
                if let Some(r) = self.apply_event(&account, &account, data, content.sent_at_ms)? {
                    return Ok(r);
                }
                let row = data_row(&content, data, account, account, Status::Delivered)?;
                if !self.store.insert_message(&row, true)? {
                    dropped!("a message this device has already");
                    return Ok(Received::Nothing);
                }
                // What reporting it needs, exactly as received (§5.14).
                if let (Some(st), Some(fk)) = (stamp, opened.franking_key) {
                    self.store.put_frank(
                        &account,
                        &row.id,
                        &stamp_bytes(&st),
                        &fk,
                        &opened.content_bytes,
                    )?;
                }
                // Sent by the host right after, with any others waiting: kept in the
                // store with the message, it goes even if this device is suspended first.
                self.queue_delivered(&account, &row.id)?;
                Ok(Received::Message(row))
            }
            Some(Body::Call(c))
                if account != self.local.account || dec.device != self.local.device =>
            {
                // A link call's sender key names the device it came from (PROTOCOL §8.4).
                if let (Some(call_message::Kind::SenderKey(k)), Ok(call)) =
                    (c.kind.as_ref(), <[u8; 16]>::try_from(c.call_id.as_slice()))
                {
                    let Ok(key) = <[u8; 32]>::try_from(k.key.as_slice()) else {
                        return Ok(Received::Nothing);
                    };
                    return Ok(Received::Call {
                        account,
                        group: None,
                        call,
                        signal: crate::calls::Signal::SenderKey {
                            device: dec.device,
                            identity: k.identity.clone(),
                            index: k.key_index,
                            key: Zeroizing::new(key),
                        },
                    });
                }
                Ok(
                    crate::calls::signal_of(c, content.sent_at_ms, now_ms()).map_or(
                        Received::Nothing,
                        |(call, signal)| Received::Call {
                            account,
                            group: None,
                            call,
                            signal,
                        },
                    ),
                )
            }
            Some(Body::Presence(p)) if account != self.local.account => Ok(Received::Presence {
                account,
                presence: p.clone(),
            }),
            Some(Body::Typing(t)) if account != self.local.account => {
                // A group's typing counts only from a member device of that group.
                if t.group_id.is_empty() {
                    return Ok(Received::Typing {
                        account,
                        started: t.started,
                    });
                }
                match <[u8; 16]>::try_from(t.group_id.as_slice()) {
                    Ok(group) if self.device_in_group(&group, &account, &dec.device) => {
                        Ok(Received::GroupTyping {
                            account,
                            started: t.started,
                            group,
                        })
                    }
                    _ => Ok(Received::Nothing),
                }
            }
            Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::OwnStory(update)),
            })) if account == self.local.account && dec.device != self.local.device => {
                let changed = self.store.receive_own_story(&account, update, now_ms())?;
                Ok(Received::story_update(changed))
            }
            Some(Body::StoryResponse(r)) if account != self.local.account => {
                if !stamp.is_some_and(|s| opened.franking_matches(&s.commitment)) {
                    return Ok(Received::Nothing);
                }
                let changed = self.store.receive_story_response(
                    &account,
                    r,
                    content
                        .message_id
                        .as_slice()
                        .try_into()
                        .map_err(|_| Error::Malformed)?,
                    content.sent_at_ms,
                    now_ms(),
                )?;
                Ok(Received::story_update(changed))
            }
            Some(Body::StoryView(id)) if account != self.local.account => {
                self.store.receive_story_view(
                    &account,
                    id.as_slice().try_into().map_err(|_| Error::Malformed)?,
                    now_ms(),
                )?;
                Ok(Received::Nothing)
            }
            Some(Body::StoryDelete(id)) if account != self.local.account => {
                let changed = self.store.retract_story(
                    &account,
                    id.as_slice().try_into().map_err(|_| Error::Malformed)?,
                    now_ms(),
                )?;
                Ok(Received::story_update(changed))
            }
            Some(Body::Story(s)) if account != self.local.account => {
                if !stamp.is_some_and(|s| opened.franking_matches(&s.commitment)) {
                    dropped!("a story without a valid franking stamp");
                    return Ok(Received::Nothing);
                }
                let changed = self.store.receive_story(
                    &account,
                    &content
                        .message_id
                        .as_slice()
                        .try_into()
                        .map_err(|_| Error::Malformed)?,
                    content.sent_at_ms,
                    now_ms(),
                    s,
                )?;
                Ok(Received::story_update(changed))
            }
            Some(Body::ProfileChanged(c)) if account != self.local.account => {
                Ok(Received::ProfileChanged {
                    account,
                    version: c.version,
                })
            }
            Some(Body::Receipt(r)) => {
                let status = match receipt_message::Kind::try_from(r.kind) {
                    Ok(receipt_message::Kind::Delivered) => Status::Delivered,
                    Ok(receipt_message::Kind::Read) => Status::Read,
                    Ok(receipt_message::Kind::Played) => Status::Played,
                    _ => return Ok(Received::Nothing),
                };
                let last = self.store.direct_receipts(
                    &self.local.account,
                    &account,
                    &r.message_ids,
                    status,
                    now_ms(),
                )?;
                Ok(
                    last.map_or(Received::Nothing, |(id, status)| Received::Status {
                        id,
                        status: self.visible_status(status),
                    }),
                )
            }
            Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::Read(read)),
            })) if account == self.local.account && dec.device != self.local.device => {
                if self.store.apply_reads(&account, read)? {
                    Ok(Received::ReadSynced)
                } else {
                    Ok(Received::Nothing)
                }
            }
            Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::Sent(t)),
            })) if account == self.local.account => {
                let Ok(c) = Content::decode(t.content.as_slice()) else {
                    return Ok(Received::Nothing);
                };
                let Some(Body::Data(data)) = &c.body else {
                    return Ok(Received::Nothing);
                };
                let Some(chat) = t
                    .chat
                    .as_ref()
                    .and_then(|c| <[u8; 16]>::try_from(c.account.as_slice()).ok())
                else {
                    return Ok(Received::Nothing);
                };
                if mirrored_event(&c) {
                    if dec.device == self.local.device
                        || !data.group_id.is_empty()
                        || t.chat.as_ref().is_none_or(|r| !r.group_id.is_empty())
                        || self.is_group(&chat)
                        || songbird_content::validate::content(&c).is_err()
                    {
                        return Ok(Received::Nothing);
                    }
                    return Ok(self
                        .apply_event(&chat, &account, data, c.sent_at_ms)?
                        .unwrap_or(Received::Nothing));
                }
                if !matches!(data.kind, Some(data_message::Kind::Message(_))) {
                    return Ok(Received::Nothing);
                }
                // Another of this account's devices wrote to them: accepted here too.
                if chat != self.local.account {
                    self.store.set_accepted(&chat)?;
                }
                let mut row = data_row(&c, data, chat, account, Status::Sent)?;
                if self.store.insert_transcript(&mut row)? {
                    row.status = self.visible_status(row.status);
                    Ok(Received::Message(row))
                } else {
                    Ok(Received::Nothing)
                }
            }
            // A call going on on another of this account's devices.
            Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::CallLive(live)),
            })) if account == self.local.account && dec.device != self.local.device => Ok(
                crate::calls::CallNote::from_proto(live).map_or(Received::Nothing, |live| {
                    Received::CallLive {
                        device: dec.device,
                        live,
                    }
                }),
            ),
            // The call history across this account's devices, and their names.
            Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::CallHistory(h)),
            })) if account == self.local.account && dec.device != self.local.device => {
                Ok(Received::CallHistory {
                    device: dec.device,
                    sync: crate::calls::HistorySync::from_proto(h),
                })
            }
            // History for a device just linked: only the device it names acts on it.
            Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::History(h)),
            })) if account == self.local.account && dec.device != self.local.device => {
                let (Some(archive), Ok(secret)) =
                    (h.archive.clone(), <[u8; 32]>::try_from(h.secret.as_slice()))
                else {
                    return Ok(Received::Nothing);
                };
                if h.device.as_slice() != self.local.device.as_slice() {
                    return Ok(Received::Nothing);
                }
                Ok(Received::History(HistoryArchive {
                    pointer: archive,
                    secret: Zeroizing::new(secret),
                    messages: h.messages,
                }))
            }
            Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::DeviceName(n)),
            })) if account == self.local.account && dec.device != self.local.device => {
                Ok(Received::DeviceName {
                    device: dec.device,
                    name: n.name.trim().to_owned(),
                })
            }
            Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::RequestResponse(rr)),
            })) if account == self.local.account && dec.device != self.local.device => {
                let Some(from) = rr
                    .chat
                    .as_ref()
                    .and_then(|c| <[u8; 16]>::try_from(c.account.as_slice()).ok())
                    .filter(|a| *a != self.local.account)
                else {
                    return Ok(Received::Nothing);
                };
                match schema::request_response::Action::try_from(rr.action) {
                    Ok(schema::request_response::Action::Accept) => {
                        self.store.set_accepted(&from)?;
                        Ok(Received::RequestAnswered {
                            account: from,
                            accepted: true,
                        })
                    }
                    Ok(schema::request_response::Action::Delete) => {
                        self.store.delete_chat(&from)?;
                        Ok(Received::RequestAnswered {
                            account: from,
                            accepted: false,
                        })
                    }
                    // Blocks arrive as the block list; a report changes nothing here.
                    _ => Ok(Received::Nothing),
                }
            }
            _ => Ok(Received::Nothing),
        }
    }

    async fn system(&mut self, envelope: &[u8]) -> Result<Received> {
        let Some(key) = self.system_key else {
            return Ok(Received::Nothing);
        };
        let Ok(u) =
            songbird_proto::system::SystemFrame::decode(&bytes::Bytes::copy_from_slice(envelope))
        else {
            return Ok(Received::Nothing);
        };
        if !songbird_keys::ed25519_verify(&key, &u.message(), &u.signature)
            || *u.frame.device.as_bytes() != self.local.device
        {
            return Ok(Received::Nothing);
        }
        match u.frame.kind {
            songbird_proto::system::Kind::PrekeysLow => {
                let _ = self.publish_keys(false).await;
            }
            songbird_proto::system::Kind::KeyPackagesLow => {
                let _ = self
                    .publish_key_packages(crate::mls::client::KEY_PACKAGES, false)
                    .await;
            }
            songbird_proto::system::Kind::DeviceListChanged => {
                let me = self.local.account;
                let _ = self.devices_of(&me, true).await;
                return Ok(Received::OwnDevicesChanged);
            }
            // A kind this version does not know: verified, then ignored.
            songbird_proto::system::Kind::Other(_) => {}
        }
        Ok(Received::System)
    }
}

/// A franking stamp as a report carries it: key ID, commitment, time, tag (§5.14).
pub(crate) fn stamp_bytes(st: &Stamp) -> Vec<u8> {
    let mut b = Vec::with_capacity(80);
    b.extend_from_slice(&st.key_id);
    b.extend_from_slice(&st.commitment);
    b.extend_from_slice(&st.stamped_at_ms.to_be_bytes());
    b.extend_from_slice(&st.tag);
    b
}

/// The files a message carries, numbered as the store and the screens number them: its
/// attachments, else its sticker's artwork, else the pictures inside its text. A valid
/// message has only one of these.
#[must_use]
pub fn files_of(m: &schema::Message) -> Vec<&schema::AttachmentPointer> {
    if !m.attachments.is_empty() {
        m.attachments.iter().collect()
    } else if let Some(s) = m.sticker.as_ref().filter(|s| s.data.is_some()) {
        // The artwork, then a sound sticker's sound.
        s.data.iter().chain(s.sound.as_ref()).collect()
    } else {
        m.inline_files.iter().collect()
    }
}

/// File `idx` of a message, in [`files_of`]'s numbering, to fill in.
fn file_of_mut(m: &mut schema::Message, idx: usize) -> Option<&mut schema::AttachmentPointer> {
    if !m.attachments.is_empty() {
        m.attachments.get_mut(idx)
    } else if m.sticker.as_ref().is_some_and(|s| s.data.is_some()) {
        let s = m.sticker.as_mut()?;
        match idx {
            0 => s.data.as_mut(),
            1 => s.sound.as_mut(),
            _ => None,
        }
    } else {
        m.inline_files.get_mut(idx)
    }
}

/// Drop every previous upload grant before sending files to an expanded
/// group. Keep the metadata used to encrypt the locally retained copies.
pub(crate) fn reset_uploads(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut content = Content::decode(bytes).map_err(|_| Error::Malformed)?;
    let Some(Body::Data(DataMessage {
        kind: Some(data_message::Kind::Message(m)),
        ..
    })) = content.body.as_mut()
    else {
        return Err(Error::Verify);
    };
    let count = files_of(m).len();
    if count == 0 {
        return Ok(None);
    }
    for i in 0..count {
        let p = file_of_mut(m, i).ok_or(Error::Malformed)?;
        p.object_id.clear();
        p.key.clear();
        p.digest.clear();
        p.uploaded_at_ms = 0;
    }
    Ok(Some(content.encode_to_vec()))
}

/// The files of a stored message's content, in [`files_of`]'s numbering.
#[must_use]
pub fn attachments_of(content: &[u8]) -> Vec<schema::AttachmentPointer> {
    let Ok(c) = Content::decode(content) else {
        return Vec::new();
    };
    match c.body {
        Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(m)),
            ..
        })) => files_of(&m).into_iter().cloned().collect(),
        _ => Vec::new(),
    }
}

/// The album a stored message belongs to, when it is one of photos sent together.
#[must_use]
pub fn album_in(content: &[u8]) -> Option<crate::attachments::AlbumRef> {
    let c = Content::decode(content).ok()?;
    match c.body {
        Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(m)),
            ..
        })) => {
            let a = m.album?;
            Some(crate::attachments::AlbumRef {
                id: a.id.as_slice().try_into().ok()?,
                index: a.index,
                count: a.count,
            })
        }
        _ => None,
    }
}

/// The message a stored message replies to, if any: the quoted message's author account and ID.
#[must_use]
pub fn quote_in(content: &[u8]) -> Option<([u8; 16], [u8; 16])> {
    let c = Content::decode(content).ok()?;
    match c.body {
        Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(m)),
            ..
        })) => {
            let target = m.quote?.target?;
            Some((
                target.author.as_slice().try_into().ok()?,
                target.message_id.as_slice().try_into().ok()?,
            ))
        }
        _ => None,
    }
}

/// The poll an encoded `Content` holds, if any.
#[must_use]
pub fn poll_in(content: &[u8]) -> Option<schema::PollCreate> {
    let c = Content::decode(content).ok()?;
    match c.body? {
        Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(m)),
            ..
        }) => m.poll,
        _ => None,
    }
}

/// Whether an encoded `Content` is a view-once message.
#[must_use]
pub fn view_once_in(content: &[u8]) -> bool {
    Content::decode(content).is_ok_and(|c| {
        matches!(c.body, Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(m)),
            ..
        })) if m.view_once)
    })
}

/// The place a stored message's content shares, if it is a location:
/// (latitude, longitude, name).
#[must_use]
pub fn location_of(content: &[u8]) -> Option<(f64, f64, String)> {
    let c = Content::decode(content).ok()?;
    let Some(Body::Data(d)) = c.body else {
        return None;
    };
    let Some(data_message::Kind::Message(m)) = d.kind else {
        return None;
    };
    let l = m.location?;
    Some((
        f64::from(l.latitude_e7) / 1e7,
        f64::from(l.longitude_e7) / 1e7,
        l.name,
    ))
}

/// How an attachment reads in a list ("Photo", "Voice message", the file's name).
#[must_use]
pub fn attachment_label(p: &schema::AttachmentPointer) -> String {
    if p.flags & 1 != 0 {
        "Voice message".into()
    } else if p.content_type.starts_with("image/") {
        if p.flags & 4 != 0 {
            "GIF".into()
        } else {
            "Photo".into()
        }
    } else if p.content_type.starts_with("video/") {
        "Video".into()
    } else if p.content_type.starts_with("audio/") {
        "Audio".into()
    } else if p.file_name.is_empty() {
        "File".into()
    } else {
        p.file_name.clone()
    }
}

pub(crate) fn data_row(
    content: &Content,
    data: &DataMessage,
    chat: [u8; 16],
    author: [u8; 16],
    status: Status,
) -> Result<MessageRow> {
    let id: [u8; 16] = content
        .message_id
        .as_slice()
        .try_into()
        .map_err(|_| Error::Malformed)?;
    let text = match &data.kind {
        Some(data_message::Kind::Message(m)) => m
            .text
            .as_ref()
            .map(|t| t.body.clone())
            .filter(|t| !t.is_empty())
            .or_else(|| m.attachments.first().map(attachment_label))
            .or_else(|| {
                m.location.as_ref().map(|l| {
                    if l.live_s > 0 {
                        "Live location"
                    } else {
                        "Location"
                    }
                    .to_owned()
                })
            })
            .or_else(|| {
                m.location_request
                    .as_ref()
                    .map(|_| "Location request".to_owned())
            })
            .or_else(|| {
                m.sticker
                    .as_ref()
                    .map(|s| format!("{} Sticker", s.emoji).trim_start().to_owned())
            })
            .or_else(|| {
                m.poll.as_ref().map(|p| {
                    format!(
                        "{}: {}",
                        if p.correct_option.is_some() {
                            "Quiz"
                        } else {
                            "Poll"
                        },
                        p.question
                    )
                })
            })
            .unwrap_or_default(),
        _ => String::new(),
    };
    Ok(MessageRow {
        chat,
        author,
        id,
        sent_ms: content.sent_at_ms,
        stored_ms: now_ms(),
        text,
        content: content.encode_to_vec(),
        status,
        edit_revision: 0,
    })
}
/// Whether `row` is an event.
/// Whether a stored message is a location request.
#[must_use]
pub fn is_location_request(row: &MessageRow) -> bool {
    matches!(
        Content::decode(row.content.as_slice()).map(|c| c.body),
        Ok(Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(schema::Message {
                location_request: Some(_),
                ..
            })),
            ..
        })))
    )
}

fn is_event(row: &MessageRow) -> bool {
    matches!(
        Content::decode(row.content.as_slice()).map(|c| c.body),
        Ok(Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(schema::Message {
                event: Some(_),
                ..
            })),
            ..
        })))
    )
}

/// Scenes set for both that a notification pass took, for the app to apply: each a
/// chat, who set it and the encoded `SceneChange`, newest last.
mod deferred {
    /// Where they're kept.
    pub(super) const KEY: &str = "core.deferred_scenes";
    /// The most chats kept.
    pub(super) const MAX: usize = 64;
    /// The largest encoded change read back (a pack id and key, a picture and its frame).
    const MAX_CHANGE: usize = 256;

    pub(super) type Kept = Vec<([u8; 16], [u8; 16], Vec<u8>)>;

    pub(super) fn encode(kept: &[([u8; 16], [u8; 16], Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (chat, by, change) in kept {
            let Ok(len) = u16::try_from(change.len()) else {
                continue;
            };
            out.extend_from_slice(chat);
            out.extend_from_slice(by);
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(change);
        }
        out
    }

    /// What [`encode`] wrote; a damaged tail is dropped, never read past.
    pub(super) fn decode(bytes: Option<&[u8]>) -> Kept {
        let mut rest = bytes.unwrap_or_default();
        let mut kept = Kept::new();
        while kept.len() < MAX {
            let Some((head, tail)) = rest.split_at_checked(34) else {
                break;
            };
            let (chat, by_len) = head.split_at(16);
            let (by, len) = by_len.split_at(16);
            let Ok(len) = <[u8; 2]>::try_from(len) else {
                break;
            };
            let len = usize::from(u16::from_le_bytes(len));
            if len > MAX_CHANGE {
                break;
            }
            let Some((change, after)) = tail.split_at_checked(len) else {
                break;
            };
            let (Ok(chat), Ok(by)) = (chat.try_into(), by.try_into()) else {
                break;
            };
            kept.push((chat, by, change.to_vec()));
            rest = after;
        }
        kept
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn deferred_scenes_round_trip_and_a_damaged_tail_is_dropped() {
            let kept: Kept = vec![
                ([1; 16], [2; 16], vec![9, 9]),
                ([3; 16], [4; 16], Vec::new()),
            ];
            let bytes = encode(&kept);
            assert_eq!(decode(Some(&bytes)), kept);
            assert_eq!(decode(Some(&bytes[..bytes.len() - 1])), kept[..1]);
            assert_eq!(decode(None), Kept::new());
            let mut huge = bytes[..34].to_vec();
            huge[32..34].copy_from_slice(&u16::MAX.to_le_bytes());
            assert_eq!(decode(Some(&huge)), Kept::new());
        }
    }
}

/// Delivered receipts waiting to go, kept in the store: each an author and a message
/// id, 32 bytes, oldest first.
mod receipts {
    use songbird_content::validate::MAX_BATCH;

    /// Where they're kept.
    pub(super) const KEY: &str = "core.pending_receipts";
    /// The most kept: past this the oldest go unsent (a device offline for weeks).
    pub(super) const MAX: usize = 4096;

    pub(super) type Pending = Vec<([u8; 16], [u8; 16])>;

    pub(super) fn decode(bytes: Option<&[u8]>) -> Pending {
        bytes
            .unwrap_or_default()
            .as_chunks::<32>()
            .0
            .iter()
            .filter_map(|c| {
                let (a, i) = c.split_at(16);
                Some((a.try_into().ok()?, i.try_into().ok()?))
            })
            .collect()
    }

    pub(super) fn encode(p: &[([u8; 16], [u8; 16])]) -> Vec<u8> {
        p.iter()
            .flat_map(|(a, i)| a.iter().chain(i))
            .copied()
            .collect()
    }

    /// Adds one, once; the oldest go past [`MAX`].
    pub(super) fn push(p: &mut Pending, author: [u8; 16], id: [u8; 16]) {
        if p.contains(&(author, id)) {
            return;
        }
        p.push((author, id));
        if p.len() > MAX {
            let over = p.len() - MAX;
            p.drain(..over);
        }
    }

    /// The ids by author, in the order first seen, at most [`MAX_BATCH`] to a receipt.
    pub(super) fn by_author(p: &[([u8; 16], [u8; 16])]) -> Vec<([u8; 16], Vec<[u8; 16]>)> {
        let mut out: Vec<([u8; 16], Vec<[u8; 16]>)> = Vec::new();
        for (a, i) in p {
            match out
                .iter_mut()
                .find(|(x, ids)| x == a && ids.len() < MAX_BATCH)
            {
                Some((_, ids)) => ids.push(*i),
                None => out.push((*a, vec![*i])),
            }
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn receipts_round_trip_once_each_and_bounded() {
            let mut p = Pending::new();
            push(&mut p, [1; 16], [9; 16]);
            push(&mut p, [1; 16], [9; 16]);
            push(&mut p, [2; 16], [8; 16]);
            assert_eq!(p.len(), 2);
            assert_eq!(decode(Some(&encode(&p))), p);
            assert_eq!(decode(None), Pending::new());
            for n in 0..(MAX + 10) {
                let id = u32::try_from(n).unwrap().to_le_bytes();
                let mut i = [0; 16];
                i[..4].copy_from_slice(&id);
                push(&mut p, [3; 16], i);
            }
            assert_eq!(p.len(), MAX);
            assert!(!p.contains(&([1; 16], [9; 16])), "the oldest went");
        }

        #[test]
        fn one_receipt_per_author_within_the_batch_bound() {
            let mut p = Pending::new();
            for n in 0..=MAX_BATCH {
                let mut i = [0; 16];
                i[..4].copy_from_slice(&u32::try_from(n).unwrap().to_le_bytes());
                push(&mut p, [1; 16], i);
            }
            push(&mut p, [2; 16], [7; 16]);
            let g = by_author(&p);
            assert_eq!(g.len(), 3);
            assert_eq!(g[0].1.len(), MAX_BATCH);
            assert_eq!((g[1].0, g[1].1.len()), ([1; 16], 1));
            assert_eq!(g[2], ([2; 16], vec![[7; 16]]));
        }
    }
}

impl<N: Net> Messenger<N> {
    /// Only reserved mailbox frames reach here. Discard the trial ratchet
    /// on failure, including when a remote Welcome cannot be fetched yet.
    async fn receive_private_welcome(&mut self, sealed: &[u8]) -> Result<Received> {
        use crate::mls::private::{Invitation, deferred};
        let inner = Sessions::open(&self.local, sealed)?;
        let address = (inner.account, inner.device);
        if self.store.is_blocked(&address.0)? {
            return Ok(Received::Nothing);
        }
        let identity = self
            .devices_of(&address.0, false)
            .await?
            .into_iter()
            .find(|(d, _)| *d == address.1)
            .ok_or(Error::Verify)?
            .1;
        let mut sessions = self.sessions.clone();
        let mut prekeys = Prekeys::decode(&self.prekeys.encode()?)?;
        let mut msg = sessions.decrypt(&self.local, &mut prekeys, inner, Some(identity))?;
        let invitation = Invitation::decode(&msg.plaintext)?;
        msg.plaintext = match &invitation {
            Invitation::Inline(_) => invitation.resolve(None)?,
            Invitation::Remote(pointer) => {
                crate::attachments::download_unconfirmed(&self.net, pointer).await?
            }
        };
        let persist = |store: &Store, tx: &rusqlite::Transaction<'_>| {
            Store::write_sessions(tx, &sessions, &address)?;
            if msg.new_session {
                store.save_prekeys(&prekeys)?;
            }
            Ok(())
        };
        // A newly linked device may not yet have cached its own account's
        // signed list. Only that account can be fetched without a key review.
        let group = if msg.plaintext.starts_with(b"PG1U") {
            crate::mls::private::admin::receive_control(
                &self.store,
                &msg,
                &identity,
                self.local.device,
                persist,
            )?;
            None
        } else {
            let me = self.local.account;
            if self.store.devices(&me)?.is_empty() {
                self.devices_of(&me, true).await?;
            }
            match self.admit_private(&msg, persist).await {
                Ok(group) => Some(group),
                Err(Error::KeysPending) => {
                    deferred::hold(&self.store, &msg, identity, persist)?;
                    None
                }
                Err(e) => return Err(e),
            }
        };
        self.sessions = sessions;
        self.prekeys = prekeys;
        if let Invitation::Remote(pointer) = &invitation {
            crate::attachments::confirm_download(&self.net, pointer).await;
        }
        let Some(group) = group else {
            return Ok(Received::Nothing);
        };
        Ok(Received::GroupUpdated {
            group,
            title: self.group_title(&group)?,
        })
    }
}

fn mirrored_event(content: &Content) -> bool {
    matches!(
        &content.body,
        Some(Body::Data(DataMessage {
            kind: Some(
                data_message::Kind::Reaction(_)
                    | data_message::Kind::Delete(_)
                    | data_message::Kind::LiveLocation(_)
                    | data_message::Kind::LocationDecline(_)
                    | data_message::Kind::TimerChange(_)
                    | data_message::Kind::Pin(_)
                    | data_message::Kind::Rsvp(_)
                    | data_message::Kind::PollVote(_)
                    | data_message::Kind::PollClose(_)
                    | data_message::Kind::Edit(_)
            ),
            ..
        }))
    )
}
