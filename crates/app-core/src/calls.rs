//! Calls: tickets, encrypted signalling and the key schedule (PROTOCOL §8). Media
//! runs on LiveKit through the app's media crate; this module decides who rings whom, and with
//! which keys, and never hands a key to any server.
//!
//! - **Tickets** (§8.6): `POST /v1/calls` (1:1, presenting the callee's access key so the server
//!   may wake them), `/v1/calls/group`, `/v1/calls/join`.
//! - **Signalling** (§8.5): `Content.call` sealed per device like any message (1:1, with
//!   `EXPIRES` 60 s so a missed offer never lingers) or as an MLS message (groups).
//! - **Keys** (§8.2): a 1:1 call's epoch secret from the offer's `call_secret`; a group call's from
//!   the MLS exporter at the current epoch; each participant's sender key from it and its
//!   participant identity (`songbird_content::call`).

use openmls::prelude::*;
use songbird_content::call::EpochSecret;
use songbird_content::schema::{
    CallAnswer, CallBusy, CallDecline, CallHangup, CallMessage, CallOffer, Content, call_event,
    call_hangup, call_message, content::Body,
};
use songbird_proto::frame::{SendHints, SendStatus};
use zeroize::Zeroizing;

use crate::crypto::random;
use crate::messenger::{Messenger, Net, hex, json, now_ms, unhex};
use crate::{Error, Result};

/// How long an offer rings (the protocol's maximum, two minutes).
pub const RING_MS: u64 = 120_000;

/// What a device needs to join a call's room.
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    /// Local restriction derived from the verified group role.
    pub listen_only: bool,
    /// The call.
    pub call: [u8; 16],
    /// LiveKit's URL.
    pub url: String,
    /// LiveKit's token (two minutes to connect).
    pub token: String,
    /// This device's participant identity in the room.
    pub identity: String,
}

impl std::fmt::Debug for Ticket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ticket")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// A call signal that arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    /// Someone calls: ring until `ring_until_ms`.
    Offer {
        /// Video (else audio).
        video: bool,
        /// A 1:1 call's secret (empty for a group call).
        secret: Vec<u8>,
        /// A group call's group.
        group: Option<[u8; 16]>,
        /// Ring until (this device's clock).
        ring_until_ms: u64,
    },
    /// Answered (by the callee, or on another of this account's devices: stop ringing). From
    /// one of this account's devices, `device_name` is what that device calls itself;
    /// empty otherwise.
    Answer {
        /// The answering device's own name, or empty.
        device_name: String,
    },
    /// Declined.
    Decline,
    /// Busy.
    Busy,
    /// Hung up.
    Hangup,
    /// A link call participant's sender key, from one of its devices over a Signal session.
    SenderKey {
        /// The device it came from.
        device: [u8; 16],
        /// The participant identity it is for.
        identity: String,
        /// Its key index.
        index: u32,
        /// The key.
        key: Zeroizing<[u8; 32]>,
    },
}

/// Which call a [`CallNote`] is about, and what carrying it on needs.
#[derive(Clone, PartialEq, Eq)]
pub enum NoteCall {
    /// A 1:1 call with `peer`, keyed by its secret (§8.2).
    OneToOne {
        /// The other person.
        peer: [u8; 16],
        /// The call's secret.
        secret: Zeroizing<[u8; 32]>,
    },
    /// A group's call (keys from MLS).
    Group([u8; 16]),
    /// A call link's call.
    Link {
        /// The link's root.
        root: Zeroizing<[u8; 32]>,
        /// Its admin token, when the device in the call made the link.
        admin: Option<Zeroizing<[u8; 32]>>,
        /// Its name.
        name: String,
        /// New people wait in its lobby.
        lobby: bool,
        /// When the server forgets it.
        expires_ms: u64,
    },
}

impl std::fmt::Debug for NoteCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::OneToOne { .. } => "NoteCall::OneToOne",
            Self::Group(_) => "NoteCall::Group",
            Self::Link { .. } => "NoteCall::Link",
        })
    }
}

/// How a call went, as one history across this account's devices carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryOutcome {
    /// It connected.
    Accepted,
    /// It rang and nobody answered.
    Missed,
    /// Turned down.
    Declined,
    /// It never connected (the server refused it, or the connection failed).
    Failed,
}

/// A call that ended on one of this account's devices (`CallEvent` in a `CallHistorySync`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryCall {
    pub call: [u8; 16],
    pub video: bool,
    pub outcome: HistoryOutcome,
    /// This account placed (or joined) it.
    pub outgoing: bool,
    /// When it started ringing or connecting (the sending device's clock).
    pub started_at_ms: u64,
    /// How long it was connected.
    pub secs: u32,
    /// The other person of a 1:1 call, else the group.
    pub peer: Option<[u8; 16]>,
    pub group: Option<[u8; 16]>,
}

/// One history across this account's devices: calls that ended on the sending
/// device, and calls it took out of its history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistorySync {
    pub calls: Vec<HistoryCall>,
    pub removed: Vec<[u8; 16]>,
    /// The whole history up to then was cleared (0: not).
    pub cleared_before_ms: u64,
}

impl HistorySync {
    /// What a validated `CallHistorySync` says; calls it can't read are left out.
    #[must_use]
    pub fn from_proto(h: &songbird_content::schema::CallHistorySync) -> Self {
        use songbird_content::schema::call_event::{Kind, Outcome};
        let id = |b: &[u8]| <[u8; 16]>::try_from(b).ok();
        let calls = h
            .calls
            .iter()
            .filter_map(|c| {
                Some(HistoryCall {
                    call: id(&c.call_id)?,
                    video: Kind::try_from(c.kind).ok()? == Kind::Video,
                    outcome: match Outcome::try_from(c.outcome).ok()? {
                        Outcome::Accepted => HistoryOutcome::Accepted,
                        Outcome::Missed => HistoryOutcome::Missed,
                        Outcome::Declined => HistoryOutcome::Declined,
                        Outcome::Cancelled => HistoryOutcome::Failed,
                        Outcome::Unspecified => return None,
                    },
                    outgoing: c.outgoing,
                    started_at_ms: c.started_at_ms,
                    secs: c.duration_s,
                    peer: id(&c.peer),
                    group: id(&c.group_id),
                })
            })
            .collect();
        Self {
            calls,
            removed: h.removed.iter().filter_map(|r| id(r)).collect(),
            cleared_before_ms: h.cleared_before_ms,
        }
    }

    /// The `CallHistorySync` this is.
    #[must_use]
    pub fn to_proto(&self) -> songbird_content::schema::CallHistorySync {
        use songbird_content::schema::{
            CallEvent, CallHistorySync,
            call_event::{Kind, Outcome},
        };
        CallHistorySync {
            calls: self
                .calls
                .iter()
                .map(|c| CallEvent {
                    call_id: c.call.to_vec(),
                    kind: if c.video { Kind::Video } else { Kind::Audio }.into(),
                    outcome: match c.outcome {
                        HistoryOutcome::Accepted => Outcome::Accepted,
                        HistoryOutcome::Missed => Outcome::Missed,
                        HistoryOutcome::Declined => Outcome::Declined,
                        HistoryOutcome::Failed => Outcome::Cancelled,
                    }
                    .into(),
                    outgoing: c.outgoing,
                    started_at_ms: c.started_at_ms,
                    duration_s: c.secs,
                    peer: c.peer.map(|p| p.to_vec()).unwrap_or_default(),
                    group_id: c.group.map(|g| g.to_vec()).unwrap_or_default(),
                })
                .collect(),
            removed: self.removed.iter().map(|r| r.to_vec()).collect(),
            cleared_before_ms: self.cleared_before_ms,
        }
    }
}

/// A call going on on one of this account's devices, or its end there (the
/// `CallLive` sync message): only ever between this account's own devices.
#[derive(Clone, PartialEq, Eq)]
pub struct CallNote {
    /// The call.
    pub call: [u8; 16],
    /// Video (else audio).
    pub video: bool,
    /// The call and what joining it needs; `None` in an end's note.
    pub kind: Option<NoteCall>,
    /// What the sending device calls itself.
    pub device_name: String,
    /// It ended (or moved away) on the sending device.
    pub ended: bool,
    /// "Move to…": the device asked to pick it up.
    pub move_to: Option<[u8; 16]>,
    /// When it connected on the sending device (its clock).
    pub since_ms: u64,
    /// This account placed (or joined) the call.
    pub outgoing: bool,
}

impl std::fmt::Debug for CallNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallNote")
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl CallNote {
    /// The note a validated `CallLive` is; `None` when it names no call it can be.
    #[must_use]
    pub fn from_proto(l: &songbird_content::schema::CallLive) -> Option<Self> {
        let id16 = |b: &[u8]| <[u8; 16]>::try_from(b).ok();
        let key = |b: &[u8]| <[u8; 32]>::try_from(b).ok().map(Zeroizing::new);
        let kind = if l.ended {
            None
        } else if let Some(g) = &l.link {
            Some(NoteCall::Link {
                root: key(&g.root)?,
                admin: key(&g.admin),
                name: g.name.clone(),
                lobby: g.lobby,
                expires_ms: g.expires_ms,
            })
        } else if let Some(gid) = id16(&l.group_id) {
            Some(NoteCall::Group(gid))
        } else {
            Some(NoteCall::OneToOne {
                peer: id16(&l.peer)?,
                secret: key(&l.call_secret)?,
            })
        };
        Some(Self {
            call: id16(&l.call_id)?,
            video: l.media == i32::from(call_event::Kind::Video),
            kind,
            device_name: l.device_name.clone(),
            ended: l.ended,
            move_to: id16(&l.move_to),
            since_ms: l.since_ms,
            outgoing: l.outgoing,
        })
    }

    /// The `CallLive` this note is.
    #[must_use]
    pub fn to_proto(&self) -> songbird_content::schema::CallLive {
        let mut l = songbird_content::schema::CallLive {
            call_id: self.call.to_vec(),
            device_name: bounded_name(&self.device_name),
            ended: self.ended,
            since_ms: self.since_ms,
            outgoing: self.outgoing,
            move_to: self.move_to.map(|d| d.to_vec()).unwrap_or_default(),
            ..Default::default()
        };
        if self.ended {
            l.move_to.clear();
            return l;
        }
        l.media = if self.video {
            call_event::Kind::Video
        } else {
            call_event::Kind::Audio
        }
        .into();
        match &self.kind {
            Some(NoteCall::OneToOne { peer, secret }) => {
                l.peer = peer.to_vec();
                l.call_secret = secret.to_vec();
            }
            Some(NoteCall::Group(gid)) => l.group_id = gid.to_vec(),
            Some(NoteCall::Link {
                root,
                admin,
                name,
                lobby,
                expires_ms,
            }) => {
                l.link = Some(songbird_content::schema::CallLinkGrant {
                    root: root.to_vec(),
                    admin: admin.as_ref().map(|a| a.to_vec()).unwrap_or_default(),
                    name: cut(name, songbird_content::call::MAX_NAME),
                    lobby: *lobby,
                    expires_ms: *expires_ms,
                });
            }
            None => {}
        }
        l
    }
}

pub(crate) fn ticket(v: &serde_json::Value) -> Result<Ticket> {
    let s = |k: &str| {
        v.get(k)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or(Error::Malformed)
    };
    Ok(Ticket {
        listen_only: false,
        call: unhex(&s("call")?)?,
        url: s("url")?,
        token: s("token")?,
        identity: s("identity")?,
    })
}

impl<N: Net> Messenger<N> {
    async fn call_api(&mut self, path: &str, body: serde_json::Value) -> Result<Ticket> {
        let (status, answer) = self
            .net
            .api("POST", path, body.to_string().into_bytes())
            .await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        ticket(&json(&answer)?)
    }

    /// Calls a contact: a ticket for the room (and wake-ups for their devices), then the
    /// encrypted offer. Answers the ticket and the call's secret (for the key schedule).
    pub async fn start_call(
        &mut self,
        callee: &[u8; 16],
        video: bool,
    ) -> Result<(Ticket, Zeroizing<[u8; 32]>)> {
        let access = self
            .store
            .profile_key(callee)?
            .map(|k| hex(&songbird_keys::sealed::access_key(&k)));
        let mut body = serde_json::json!({
            "callee": hex(callee),
            "media": if video { "video" } else { "audio" },
            "ring": access.is_some(),
        });
        if let (Some(a), Some(o)) = (access, body.as_object_mut()) {
            o.insert("access_key".into(), serde_json::Value::String(a));
        }
        let t = self.call_api("/v1/calls", body).await?;
        let secret = random::<32>()?;
        let offer = CallOffer {
            media: if video {
                call_event::Kind::Video
            } else {
                call_event::Kind::Audio
            }
            .into(),
            call_secret: secret.to_vec(),
            group_id: Vec::new(),
            ring_until_ms: now_ms() + RING_MS,
        };
        self.signal(callee, &t.call, call_message::Kind::Offer(offer))
            .await?;
        Ok((t, secret))
    }

    /// Starts (or joins) a group's call and rings the group.
    pub async fn start_group_call(&mut self, gid: &[u8; 16], video: bool) -> Result<Ticket> {
        #[cfg(feature = "private-groups")]
        let t = self.private_call_ticket(*gid, None, video).await?;
        #[cfg(not(feature="private-groups"))]
        let t = self
            .call_api(
                "/v1/calls/group",
                serde_json::json!({ "group": hex(gid), "media": if video { "video" } else { "audio" }, "ring": true }),
            )
            .await?;
        let offer = CallOffer {
            media: if video {
                call_event::Kind::Video
            } else {
                call_event::Kind::Audio
            }
            .into(),
            call_secret: Vec::new(),
            group_id: gid.to_vec(),
            ring_until_ms: now_ms() + RING_MS,
        };
        let content = call_content(&t.call, call_message::Kind::Offer(offer))?;
        self.send_group_body(gid, content).await?;
        Ok(t)
    }

    /// Answers a call: a ticket for its room, and the answer to the caller and this account's
    /// other devices (which stop ringing, and say it was answered on `device_name`, the
    /// name goes to this account's own devices only, never to the caller).
    pub async fn answer_call(
        &mut self,
        caller: &[u8; 16],
        call: &[u8; 16],
        group: Option<&[u8; 16]>,
        device_name: &str,
    ) -> Result<Ticket> {
        let t = self.call_ticket(call, group).await?;
        if group.is_none() {
            self.signal(
                caller,
                call,
                call_message::Kind::Answer(CallAnswer::default()),
            )
            .await?;
            let me = self.local.account;
            let own = CallAnswer {
                device_name: bounded_name(device_name),
            };
            let _ = self
                .signal(&me, call, call_message::Kind::Answer(own))
                .await;
        }
        Ok(t)
    }

    /// A ticket for a call's room and nothing else (no signal to anyone): how another of this
    /// account's devices carries on a call that goes on. The server admits this device
    /// as it would have the one in the call (`/v1/calls/join`: the two accounts' devices of a
    /// 1:1 call, a group call's roster).
    pub async fn call_ticket(
        &mut self,
        call: &[u8; 16],
        group: Option<&[u8; 16]>,
    ) -> Result<Ticket> {
        #[cfg(feature = "private-groups")]
        if let Some(g) = group {
            return self.private_call_ticket(*g, Some(*call), false).await;
        }
        let mut body = serde_json::json!({ "call": hex(call) });
        if let (Some(g), Some(o)) = (group, body.as_object_mut()) {
            o.insert("group".into(), serde_json::Value::String(hex(g)));
        }
        self.call_api("/v1/calls/join", body).await
    }

    /// Tells this account's other devices about a call going on here, that it ended here, or
    /// asks one to pick it up ("Move to…", `note.move_to`): sealed to each like any
    /// sync message, to all of them, silent, kept by the server at most 60 s undelivered. Every
    /// note looks the same to the server, so it can't tell an ask from the rest, nor which
    /// device is asked. It wakes nobody: a push to an iPhone shows as a message there (its
    /// extension can't read what a push is for), so the asked device rings when Songbird runs
    /// there, or when it next connects within the minute.
    pub async fn send_call_live(&mut self, note: &CallNote) -> Result<()> {
        use songbird_content::schema::{SyncMessage, content::Body, sync_message};
        let body = Body::Sync(SyncMessage {
            kind: Some(sync_message::Kind::CallLive(note.to_proto())),
        });
        self.send_own_expiring(body, 60).await
    }

    /// Tells this account's other devices about calls that ended here, or that this device
    /// took calls out of its history: one history across them. Sealed to each like
    /// any sync message, silent; the server sees an own-device send, as for any sync.
    pub async fn send_call_history(&mut self, sync: &HistorySync) -> Result<()> {
        use songbird_content::schema::{SyncMessage, content::Body, sync_message};
        self.send_own(Body::Sync(SyncMessage {
            kind: Some(sync_message::Kind::CallHistory(sync.to_proto())),
        }))
        .await
    }

    /// Tells this account's other devices what this one calls itself.
    pub async fn send_device_name(&mut self, name: &str) -> Result<()> {
        use songbird_content::schema::{DeviceNameSync, SyncMessage, content::Body, sync_message};
        self.send_own(Body::Sync(SyncMessage {
            kind: Some(sync_message::Kind::DeviceName(DeviceNameSync {
                name: bounded_name(name),
            })),
        }))
        .await
    }

    /// Declines a 1:1 call.
    pub async fn decline_call(&mut self, caller: &[u8; 16], call: &[u8; 16]) -> Result<()> {
        self.signal(caller, call, call_message::Kind::Decline(CallDecline {}))
            .await
    }

    /// Tells a caller this device is in another call.
    pub async fn busy_call(&mut self, caller: &[u8; 16], call: &[u8; 16]) -> Result<()> {
        self.signal(caller, call, call_message::Kind::Busy(CallBusy {}))
            .await
    }

    /// Hangs up a 1:1 call.
    pub async fn hang_up(&mut self, peer: &[u8; 16], call: &[u8; 16]) -> Result<()> {
        let h = CallHangup {
            reason: call_hangup::Reason::Normal.into(),
        };
        self.signal(peer, call, call_message::Kind::Hangup(h)).await
    }

    /// Stops a group's ring: its ringer left before anyone else joined (Signal cancels a group
    /// ring the same way). Members still ringing for `call` because of this account stop; a call
    /// someone joined never sends it, so it rings on while it goes on.
    pub async fn cancel_group_ring(&mut self, gid: &[u8; 16], call: &[u8; 16]) -> Result<()> {
        let h = CallHangup {
            reason: call_hangup::Reason::Normal.into(),
        };
        let content = call_content(call, call_message::Kind::Hangup(h))?;
        self.send_group_body(gid, content).await
    }

    /// A group call's epoch secret at the group's current epoch, and the epoch: the media layer
    /// derives every participant's sender key from it ([`EpochSecret::group`]) without coming
    /// back here for each newcomer. Asked again after every commit (a new epoch).
    pub fn group_call_secret(
        &self,
        gid: &[u8; 16],
        call: &[u8; 16],
    ) -> Result<(Zeroizing<[u8; 32]>, u64)> {
        #[cfg(feature = "private-groups")]
        if self.private_removal_pending(*gid)? {
            return Err(Error::KeysPending);
        }
        #[cfg(feature = "private-groups")]
        let state = crate::mls::private::Checkpoint::load(*gid, &self.store)?;
        #[cfg(feature = "private-groups")]
        let (group, provider) = (&state.group, &state.provider);
        #[cfg(not(feature = "private-groups"))]
        let (group, provider) = (self.load_group(gid)?, &self.mls);
        let exported = Zeroizing::new(
            group
                .export_secret(
                    provider.crypto(),
                    songbird_content::call::GROUP_EXPORTER_LABEL,
                    call,
                    songbird_content::call::GROUP_EXPORTER_LEN,
                )
                .map_err(|_| Error::Malformed)?,
        );
        let mut secret = Zeroizing::new([0u8; 32]);
        if exported.len() != secret.len() {
            return Err(Error::Malformed);
        }
        secret.copy_from_slice(&exported);
        Ok((secret, group.epoch().as_u64()))
    }

    /// The sender key of `identity` in a group's call at the group's current epoch.
    pub fn group_call_key(
        &self,
        gid: &[u8; 16],
        call: &[u8; 16],
        identity: &str,
    ) -> Result<(u32, Zeroizing<[u8; 32]>)> {
        let (secret, epoch) = self.group_call_secret(gid, call)?;
        let e = EpochSecret::group(*secret, epoch);
        Ok((
            e.key_index(),
            e.sender_key(identity.as_bytes())
                .map_err(|_| Error::Malformed)?,
        ))
    }

    /// This device's hello in a call (sent on the room's encrypted data channel, topic
    /// [`HELLO_TOPIC`]): who stands behind its participant identity, signed with the device's
    /// identity key so no other participant can claim to be someone else.
    pub fn call_hello(&self, call: &[u8; 16], identity: &str) -> Result<Vec<u8>> {
        let (account, device) = (self.local.account, self.local.device);
        let msg = hello_message(call, identity, &account, &device)?;
        let sig = self.local.identity.sign(&msg)?;
        let mut out = Vec::with_capacity(HELLO_LEN);
        out.extend_from_slice(&account);
        out.extend_from_slice(&device);
        out.extend_from_slice(&sig);
        Ok(out)
    }

    /// Checks a participant's hello: the device is in the account's signed device list and
    /// signed this call and identity. Answers the account.
    pub async fn verify_hello(
        &mut self,
        group: Option<[u8; 16]>,
        call: &[u8; 16],
        identity: &str,
        hello: &[u8],
    ) -> Result<[u8; 16]> {
        if hello.len() != HELLO_LEN {
            return Err(Error::Malformed);
        }
        let account: [u8; 16] = hello
            .get(..16)
            .and_then(|b| b.try_into().ok())
            .ok_or(Error::Malformed)?;
        let device: [u8; 16] = hello
            .get(16..32)
            .and_then(|b| b.try_into().ok())
            .ok_or(Error::Malformed)?;
        let sig: [u8; 64] = hello
            .get(32..)
            .and_then(|b| b.try_into().ok())
            .ok_or(Error::Malformed)?;
        let msg = hello_message(call, identity, &account, &device)?;
        #[cfg(not(feature = "private-groups"))]
        let _ = group;
        #[cfg(feature = "private-groups")]
        if let Some(g) = group {
            // A room participant cannot trigger a directory lookup.
            let (roles, members) = self.private_members(g)?;
            if members.get(&device) != Some(&account)
                || !roles.may_send(&songbird_types::AccountId::from_bytes(account))
            {
                return Err(Error::Verify);
            }
            let (_, ik) = self
                .store
                .devices(&account)?
                .into_iter()
                .find(|(d, _)| *d == device)
                .ok_or(Error::Verify)?;
            return songbird_keys::xeddsa::verify(&ik, &msg, &sig)
                .then_some(account)
                .ok_or(Error::Verify);
        }
        let mut key = self
            .devices_of(&account, false)
            .await?
            .into_iter()
            .find(|(d, _)| *d == device);
        if key.is_none() {
            // A device linked since the list was last fetched.
            key = self
                .devices_of(&account, true)
                .await?
                .into_iter()
                .find(|(d, _)| *d == device);
        }
        let (_, ik) = key.ok_or(Error::Verify)?;
        if songbird_keys::xeddsa::verify(&ik, &msg, &sig) {
            Ok(account)
        } else {
            Err(Error::Verify)
        }
    }

    /// Sends a call signal to every device of `to` (sealed, kept at most 60 s if undelivered).
    /// When the server says their devices changed (one linked or removed since the list was
    /// kept), the list is fetched again and the signal sent once more: a call to someone who
    /// just linked a computer rings it too.
    async fn signal(
        &mut self,
        to: &[u8; 16],
        call: &[u8; 16],
        kind: call_message::Kind,
    ) -> Result<()> {
        let content = call_content(call, kind)?;
        let (padded, _) = songbird_content::seal(&content, None).map_err(|_| Error::Malformed)?;
        let mut force = false;
        loop {
            let mut devices = self.devices_of(to, force).await?;
            if *to == self.local.account {
                devices.retain(|(d, _)| *d != self.local.device);
                if devices.is_empty() {
                    return Ok(());
                }
            }
            self.ensure_sessions(to, &devices).await?;
            let mut recipients = Vec::with_capacity(devices.len());
            for (d, _) in &devices {
                recipients.push((*d, self.sessions.encrypt(&self.local, &(*to, *d), &padded)?));
            }
            self.save_sessions_of(to, &devices)?;
            let access = if *to == self.local.account {
                None
            } else {
                self.store
                    .profile_key(to)?
                    .map(|k| songbird_keys::sealed::access_key(&k))
            };
            let hints = SendHints {
                access,
                expire_after_s: Some(60),
                ..SendHints::default()
            };
            match self
                .submit(to, *random::<16>()?, hints, recipients)
                .await?
                .0
            {
                SendStatus::Accepted => return Ok(()),
                SendStatus::DeviceMismatch(m) if !force => {
                    self.on_mismatch(to, &m)?;
                    force = true;
                }
                SendStatus::DeviceMismatch(m) => {
                    self.on_mismatch(to, &m)?;
                    return Err(Error::Server(409));
                }
                SendStatus::Rejected { .. } => return Err(Error::Server(0)),
            }
        }
    }
}

/// A device name as a call note carries it: at most
/// [`songbird_content::validate::MAX_DEVICE_NAME`] bytes, cut at a character.
#[must_use]
pub fn bounded_name(name: &str) -> String {
    cut(name.trim(), songbird_content::validate::MAX_DEVICE_NAME)
}

/// `s`, at most `max` bytes, cut at a character.
fn cut(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    out
}

/// The data-channel topic of a participant's hello ([`Messenger::call_hello`]).
pub const HELLO_TOPIC: &str = "songbird.v1/call-hello";
/// What a hello signs over: this context, the call, the identity, account and device.
const HELLO_CONTEXT: &[u8] = b"songbird.v1/call-hello\0";
/// A hello: account (16), device (16), XEdDSA signature (64).
const HELLO_LEN: usize = 96;

fn hello_message(
    call: &[u8; 16],
    identity: &str,
    account: &[u8; 16],
    device: &[u8; 16],
) -> Result<Vec<u8>> {
    let n = u8::try_from(identity.len()).map_err(|_| Error::Malformed)?;
    let mut m = Vec::with_capacity(HELLO_CONTEXT.len() + 16 + 1 + identity.len() + 32);
    m.extend_from_slice(HELLO_CONTEXT);
    m.extend_from_slice(call);
    m.push(n);
    m.extend_from_slice(identity.as_bytes());
    m.extend_from_slice(account);
    m.extend_from_slice(device);
    Ok(m)
}

/// A call's verification code (four symbols of 6 bits) in a 1:1 call, from the offer's secret.
pub fn one_to_one_code(call: &[u8; 16], secret: &[u8]) -> Result<[u8; 4]> {
    let secret: [u8; 32] = secret.try_into().map_err(|_| Error::Malformed)?;
    Ok(EpochSecret::one_to_one(call, &secret)
        .map_err(|_| Error::Malformed)?
        .verification_code())
}

/// A group call's verification code at `epoch`, from [`Messenger::group_call_secret`].
#[must_use]
pub fn group_code(secret: &[u8; 32], epoch: u64) -> [u8; 4] {
    EpochSecret::group(*secret, epoch).verification_code()
}

/// The sender key of `identity` in a 1:1 call (epoch 0), from the offer's secret:
/// (LiveKit key index, key).
pub fn one_to_one_key(
    call: &[u8; 16],
    secret: &[u8],
    identity: &str,
) -> Result<(u32, Zeroizing<[u8; 32]>)> {
    let secret: [u8; 32] = secret.try_into().map_err(|_| Error::Malformed)?;
    let e = EpochSecret::one_to_one(call, &secret).map_err(|_| Error::Malformed)?;
    Ok((
        e.key_index(),
        e.sender_key(identity.as_bytes())
            .map_err(|_| Error::Malformed)?,
    ))
}

pub(crate) fn call_content(call: &[u8; 16], kind: call_message::Kind) -> Result<Content> {
    let msg = CallMessage {
        call_id: call.to_vec(),
        kind: Some(kind),
    };
    songbird_content::call::validate(&msg).map_err(|_| Error::Malformed)?;
    Ok(Content {
        version: songbird_content::VERSION,
        required_version: 1,
        message_id: random::<16>()?.to_vec(),
        sent_at_ms: now_ms(),
        body: Some(Body::Call(msg)),
    })
}

/// A received `CallMessage` as a [`Signal`]; `None` for anything else (a link call's sender key
/// is the media crate's).
#[must_use]
pub fn signal_of(msg: &CallMessage, sent_at_ms: u64, now: u64) -> Option<([u8; 16], Signal)> {
    let call: [u8; 16] = msg.call_id.as_slice().try_into().ok()?;
    let s = match msg.kind.as_ref()? {
        call_message::Kind::Offer(o) => {
            let left = songbird_content::call::ring_left_ms(sent_at_ms, o.ring_until_ms, now);
            if left == 0 {
                return None;
            }
            Signal::Offer {
                video: o.media == i32::from(call_event::Kind::Video),
                secret: o.call_secret.clone(),
                group: o.group_id.as_slice().try_into().ok(),
                ring_until_ms: now + left,
            }
        }
        call_message::Kind::Answer(a) => Signal::Answer {
            device_name: a.device_name.clone(),
        },
        call_message::Kind::Decline(_) => Signal::Decline,
        call_message::Kind::Busy(_) => Signal::Busy,
        call_message::Kind::Hangup(_) => Signal::Hangup,
        call_message::Kind::SenderKey(_) => return None,
    };
    Some((call, s))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    #[test]
    fn a_call_note_goes_through_its_message_and_back_and_stays_in_bounds() {
        let notes = [
            CallNote {
                call: [7; 16],
                video: true,
                kind: Some(NoteCall::OneToOne {
                    peer: [2; 16],
                    secret: Zeroizing::new([4; 32]),
                }),
                device_name: "Radu's MacBook".into(),
                ended: false,
                move_to: Some([9; 16]),
                since_ms: 5,
                outgoing: true,
            },
            CallNote {
                call: [7; 16],
                video: false,
                kind: Some(NoteCall::Group([3; 16])),
                device_name: String::new(),
                ended: false,
                move_to: None,
                since_ms: 0,
                outgoing: false,
            },
            CallNote {
                call: [7; 16],
                video: false,
                kind: Some(NoteCall::Link {
                    root: Zeroizing::new([5; 32]),
                    admin: None,
                    name: "Standup".into(),
                    lobby: true,
                    expires_ms: 9,
                }),
                device_name: "your iPhone".into(),
                ended: false,
                move_to: None,
                since_ms: 1,
                outgoing: false,
            },
            CallNote {
                call: [7; 16],
                video: false,
                kind: None,
                device_name: "your iPhone".into(),
                ended: true,
                move_to: None,
                since_ms: 0,
                outgoing: false,
            },
        ];
        for n in notes {
            let p = n.to_proto();
            let c = Content {
                version: 1,
                message_id: vec![1; 16],
                body: Some(Body::Sync(songbird_content::schema::SyncMessage {
                    kind: Some(songbird_content::schema::sync_message::Kind::CallLive(
                        p.clone(),
                    )),
                })),
                ..Default::default()
            };
            songbird_content::validate::content(&c).unwrap();
            assert_eq!(CallNote::from_proto(&p).unwrap(), n);
        }
        // A long name is cut at a character, within the bound.
        let long = "é".repeat(100);
        let cut = bounded_name(&long);
        assert!(cut.len() <= songbird_content::validate::MAX_DEVICE_NAME);
        assert!(long.starts_with(&cut));
    }

    #[test]
    fn both_sides_of_a_one_to_one_call_derive_the_same_keys() {
        let (call, secret) = ([1u8; 16], [2u8; 32]);
        let a = one_to_one_key(&call, &secret, "aaaa").unwrap();
        let b = one_to_one_key(&call, &secret, "aaaa").unwrap();
        assert_eq!((a.0, &*a.1), (b.0, &*b.1));
        let c = one_to_one_key(&call, &secret, "bbbb").unwrap();
        assert_ne!(&*a.1, &*c.1, "each sender its own key");
    }

    #[test]
    fn stale_offers_never_ring() {
        let offer = CallMessage {
            call_id: vec![1; 16],
            kind: Some(call_message::Kind::Offer(CallOffer {
                media: call_event::Kind::Audio.into(),
                call_secret: vec![2; 32],
                group_id: Vec::new(),
                ring_until_ms: 1_000 + RING_MS,
            })),
        };
        assert!(signal_of(&offer, 1_000, 2_000).is_some());
        assert!(signal_of(&offer, 1_000, 1_000 + RING_MS + 1).is_none());
    }
}
