//! What a run observes: one vocabulary for the website, the checks and the traces.
//!
//! Events hold run-local aliases, counts and times. They never hold message text, transport
//! bytes or key material, because the engine has none of those.

use serde::{Deserialize, Serialize};

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident = $wire:literal @ $scope:ident,)*) => {
        /// What happened.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum Kind {
            $($(#[$doc])* #[serde(rename = $wire)] $name,)*
        }

        impl Kind {
            /// Every kind.
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            /// Its name in traces.
            #[must_use]
            pub const fn wire(self) -> &'static str {
                match self { $(Self::$name => $wire,)* }
            }

            /// Where it can be observed.
            #[must_use]
            pub const fn scope(self) -> Scope {
                match self { $(Self::$name => Scope::$scope,)* }
            }
        }
    };
}

/// Where an event can be observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// On a person's own device.
    Endpoint,
    /// By the delivery service.
    Service,
    /// Between them.
    Network,
    /// The visitor's or the scenario's doing.
    Control,
}

kinds! {
    /// A command was accepted.
    Command = "command" @ Control,
    /// Everything was healed.
    Healed = "healed" @ Control,
    /// A fault was armed.
    HookArmed = "hook_armed" @ Control,
    /// A fault fired.
    HookHit = "hook_hit" @ Control,

    /// The person sent a message; it is in the device's outbox.
    Submitted = "submitted" @ Endpoint,
    /// The outbox sent a request.
    RequestSent = "request_sent" @ Endpoint,
    /// A request or its answer never arrived.
    RequestLost = "request_lost" @ Network,
    /// The device read the server's acceptance, or its own entry back from a group's log.
    Accepted = "accepted" @ Endpoint,
    /// The device read a refusal.
    SendRefused = "send_refused" @ Endpoint,
    /// The group changed before it went; it was sealed again under a new key.
    SealedAgain = "sealed_again" @ Endpoint,
    /// An envelope reached the app.
    Received = "received" @ Endpoint,
    /// The client dropped a `seq` it had already handed over.
    RepeatDropped = "repeat_dropped" @ Endpoint,
    /// The app dropped a message whose ID it already has.
    CopyDropped = "copy_dropped" @ Endpoint,
    /// The app saved an envelope's content.
    Saved = "saved" @ Endpoint,
    /// A bubble appeared.
    Shown = "shown" @ Endpoint,
    /// Something of the device's own that no longer has anyone to go to, let go.
    Discarded = "discarded" @ Endpoint,
    /// The device sent a cumulative ACK.
    AckSent = "ack_sent" @ Endpoint,
    /// The device sent a delivered or read receipt, end to end.
    ReceiptSent = "receipt_sent" @ Endpoint,
    /// The author's device applied a receipt.
    ReceiptApplied = "receipt_applied" @ Endpoint,
    /// A message's status changed on its author's device.
    Status = "status" @ Endpoint,
    /// A chat was opened and read.
    Opened = "opened" @ Endpoint,
    /// The device applied the next entry of a group's log, and moved its cursor with it.
    Applied = "applied" @ Endpoint,
    /// Someone joined after a message was written: it waits for its author to say.
    Held = "held" @ Endpoint,
    /// Its author looked at who is in the group now, and sent it.
    Approved = "approved" @ Endpoint,
    /// A device read a change of members and waits for the keys that go with it.
    AwaitsKeys = "awaits_keys" @ Endpoint,
    /// A chat says that messages of its group are gone (`certain`) or may be (`possible`).
    Missed = "missed" @ Endpoint,
    /// A change of members took its place in the log. Its author knows what it was.
    GroupChanged = "group_changed" @ Endpoint,
    /// A device learned the group changed.
    EpochSeen = "epoch_seen" @ Endpoint,

    /// Someone reacted to a message, or took it back.
    Reacted = "reacted" @ Endpoint,
    /// A message's words changed here; its author changed them.
    Edited = "edited" @ Endpoint,
    /// A voice note was played.
    Played = "played" @ Endpoint,

    /// A file started, or went on, going up.
    UploadStarted = "upload_started" @ Endpoint,
    /// The object store has one more part of it.
    PartStored = "part_stored" @ Service,
    /// The whole file is up; the message goes now.
    UploadDone = "upload_done" @ Endpoint,
    /// A device fetches a file.
    DownloadStarted = "download_started" @ Endpoint,
    /// Every piece opened and matched: the file is shown.
    FileOpened = "file_opened" @ Endpoint,
    /// What came is not what was sent: nothing of it is shown.
    FileRefused = "file_refused" @ Endpoint,
    /// A transfer stopped half way.
    TransferLost = "transfer_lost" @ Network,
    /// The object store let the file go: every device has it.
    FileDeleted = "file_deleted" @ Service,
    /// Someone altered the stored file.
    FileAltered = "file_altered" @ Control,

    /// A person's main device signed a new list of their devices.
    ListSigned = "list_signed" @ Endpoint,
    /// The sending service uses that list from here on.
    ListInForce = "list_in_force" @ Service,
    /// A send named other devices than the list does: nothing was stored.
    ListRefused = "list_refused" @ Service,
    /// A device read a person's current list.
    ListRead = "list_read" @ Endpoint,
    /// A new device published its keys: others can write to it.
    KeysPublished = "keys_published" @ Endpoint,
    /// A device was removed from its account: it is signed out.
    SignedOut = "signed_out" @ Endpoint,

    /// A device left a sealed address with a group: the log holds one more.
    AddressKept = "address_kept" @ Service,
    /// A wake-up left for a device whose app is put away. It says nothing else.
    PushSent = "push_sent" @ Service,
    /// The app woke, took in what waited, and shows a notice.
    Woken = "woken" @ Endpoint,
    /// The phone let the app that is put away look at its groups by itself.
    Looked = "looked" @ Endpoint,
    /// A computer's app went to the background. It stays connected.
    Behind = "behind" @ Endpoint,

    /// A device asked for a room and calls.
    CallStarted = "call_started" @ Endpoint,
    /// A device rings.
    CallRinging = "call_ringing" @ Endpoint,
    /// An offer came too late to ring.
    CallTooLate = "call_too_late" @ Endpoint,
    /// A device answered.
    CallAnswered = "call_answered" @ Endpoint,
    /// A call is over on a device, with why.
    CallEnded = "call_ended" @ Endpoint,
    /// The room let a device in.
    RoomJoined = "room_joined" @ Service,
    /// The room no longer has it.
    RoomLeft = "room_left" @ Service,
    /// The room is closed for good.
    RoomClosed = "room_closed" @ Service,
    /// New sound and pictures of one device play on another.
    MediaFlows = "media_flows" @ Endpoint,
    /// They stopped: the last picture stays.
    MediaStalled = "media_stalled" @ Endpoint,
    /// A device muted itself, or its camera went off (or on again).
    MediaSwitched = "media_switched" @ Endpoint,
    /// Another of the person's devices carries the call on.
    CallMoved = "call_moved" @ Endpoint,

    /// A device's route went away.
    RouteDown = "route_down" @ Network,
    /// It came back.
    RouteUp = "route_up" @ Network,
    /// A device tries to connect.
    Dialing = "dialing" @ Endpoint,
    /// Authenticated.
    Connected = "connected" @ Endpoint,
    /// A device noticed its connection is gone.
    Disconnected = "disconnected" @ Endpoint,
    /// The app was put away.
    Suspended = "suspended" @ Endpoint,
    /// The app was killed.
    Crashed = "crashed" @ Endpoint,
    /// The app started, or came back.
    Started = "started" @ Endpoint,

    /// The store committed a send: one envelope per device.
    Stored = "stored" @ Service,
    /// One device's place in it.
    Queued = "queued" @ Service,
    /// A retry was answered from the idempotency record; nothing was stored.
    Replayed = "replayed" @ Service,
    /// The service refused a send.
    Rejected = "rejected" @ Service,
    /// The acceptance left the service.
    Replied = "replied" @ Service,
    /// A stored envelope waits: its device has no session.
    Waiting = "waiting" @ Service,
    /// A router notice arrived out of turn: the session reads the mailbox instead.
    Gap = "gap" @ Service,
    /// A router notice for something already sent.
    NoticeRepeat = "notice_repeat" @ Service,
    /// The router dropped a notice for a full inbox.
    Lagged = "lagged" @ Service,
    /// The session reads the mailbox from its cursor.
    Drain = "drain" @ Service,
    /// An envelope was written to a device's connection.
    Offered = "offered" @ Service,
    /// An offer never arrived.
    OfferLost = "offer_lost" @ Network,
    /// The mailbox deleted what an ACK covers.
    AckApplied = "ack_applied" @ Service,
    /// An ACK never took effect.
    AckLost = "ack_lost" @ Network,
    /// An ACK past what was sent: the connection is closed.
    AckRefused = "ack_refused" @ Service,
    /// Envelopes older than their retention were let go.
    Expired = "expired" @ Service,
    /// A session started.
    SessionOpen = "session_open" @ Service,
    /// A session ended, with why.
    SessionClosed = "session_closed" @ Service,
    /// An older connection authenticated after a newer one: it is closed, the newer one stays.
    LateConnection = "late_connection" @ Service,
    /// The group log took an entry at its next slot.
    Appended = "appended" @ Service,
    /// Another entry already has that slot: nothing was stored.
    SlotTaken = "slot_taken" @ Service,
    /// A service stopped.
    ServiceDown = "service_down" @ Service,
    /// A service started.
    ServiceUp = "service_up" @ Service,
}

/// One observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Its number, from 1, in causal order.
    pub id: u64,
    /// The events that led to it.
    pub parents: Vec<u64>,
    /// Virtual milliseconds.
    pub t: u64,
    /// What.
    pub kind: Kind,
    /// The device, person or service it happened at.
    pub actor: String,
    /// The device it concerns, when another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// The logical item: `m1`, `m1:receipt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// The mailbox `seq`, how far an ACK reaches, or a log's slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// The attempt, a count, or an epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<u64>,
    /// A short outcome from a fixed set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_one_name() {
        let names: std::collections::BTreeSet<_> = Kind::ALL.iter().map(|k| k.wire()).collect();
        assert_eq!(names.len(), Kind::ALL.len());
        for k in Kind::ALL {
            assert_eq!(
                serde_json::to_string(k).unwrap(),
                format!("\"{}\"", k.wire())
            );
        }
    }
}
