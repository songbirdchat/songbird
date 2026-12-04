//! Real 1:1 chats through app-core (A2 M4, D-0139).
//!
//! When the real backend is on and this device is registered, app-core
//! (`crates/app-core`) owns the conversation: it holds this device's
//! identity, prekeys and sessions and every message in its SQLCipher store,
//! encrypts what the user sends and decrypts what arrives. This module is
//! the seam between it and the UI store:
//!
//! - **IDs.** The UI counts in `u64`; accounts and messages are 16 random
//!   bytes. A real contact's (and its direct chat's) ID is the first 8 bytes
//!   of the account with the top bit set, a real message's the first 8 of its
//!   ID likewise, so they never meet the mock's small numbers and need no
//!   table on disk. Messages the user writes keep the ID the UI gave them,
//!   mapped to app-core's for the receipts that follow.
//! - **Lifecycle.** [`start`] opens the store (first run: publishes keys,
//!   the signed device list and the profile), retries the outbox and shows
//!   every stored chat; [`receive`] runs for each delivery, in order, before
//!   the delivery client acknowledges it.
//! - **Time.** The UI's clock is minutes from its mock "now" (0); real
//!   messages are placed by their minutes before or after the real now.
//!
//! The store key and the device identity seed are sealed under the platform's
//! secure store by the vault (`vault::Storage`, D-0172); the SQLCipher file
//! itself is encrypted.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use super::vault::Storage;
use nsh_core::prelude::*;
use songbird_app_core::{
    crypto::X25519Pair,
    messenger::{DeviceIdBytes, Messenger, Net, Received},
    session::Local,
    store::{MessageRow, Status, Store as CoreStore},
};
use songbird_proto::frame::{Recipient, SendHints, SendStatus};
use songbird_types::DeviceId;

use super::{live, wire};
use crate::store::{Body, ChatId, ChatKind, Contact, ContactId, MsgId, Presence, Store};
use crate::ui::{Tick, toast};

const K_DB_KEY: &str = "sb.core.db_key";
const K_DEVICE_IDENTITY: &str = "sb.core.device_identity";
const DB_FILE: &str = "songbird-core.db";

pub(super) type Core = Messenger<AppNet>;

thread_local! {
    /// The core, behind an async lock: one operation at a time, held across
    /// the network round trips inside it (NSH runs tasks on one thread).
    static CORE: Rc<tokio::sync::Mutex<Option<Core>>> = Rc::new(tokio::sync::Mutex::new(None));
    /// Real accounts by UI contact ID, and app-core message IDs by UI ID.
    static ACCOUNTS: RefCell<HashMap<ContactId, [u8; 16]>> = RefCell::new(HashMap::new());
    static OUTGOING: RefCell<HashMap<MsgId, [u8; 16]>> = RefCell::new(HashMap::new());
    /// Every real message shown: UI message → (author, app-core message ID).
    static IDS: RefCell<HashMap<MsgId, ([u8; 16], [u8; 16])>> = RefCell::new(HashMap::new());
    /// Real media messages: UI message → (author, app-core message ID).
    static MEDIA: RefCell<HashMap<MsgId, ([u8; 16], [u8; 16])>> = RefCell::new(HashMap::new());
    /// Photos and files on their way, kept until they are sent: Retry and the resend after a
    /// reconnect send these bytes again (a failed photo used to be unsendable).
    static PENDING: RefCell<HashMap<MsgId, Pending>> = RefCell::new(HashMap::new());
    /// Messages whose sending failed for want of a connection: sent again, by themselves, once
    /// it is back (what "sent when you're back online" promises).
    static RESEND: RefCell<Vec<(ChatId, MsgId)>> = const { RefCell::new(Vec::new()) };
    /// Accounts whose profile was fetched this run.
    static PROFILED: RefCell<std::collections::HashSet<[u8; 16]>> = RefCell::new(std::collections::HashSet::new());
}

/// Tells this account's contacts its profile changed (PROTOCOL §10.4), after an upload.
pub async fn announce_profile(version: u64) {
    let lock = core();
    let mut guard = lock.lock().await;
    if let Some(m) = guard.as_mut()
        && let Err(e) = m.announce_profile(version).await
    {
        log::info!(
            "contacts weren't told the profile changed ({})",
            error_kind(&e)
        );
    }
}

/// Fetches a contact's encrypted profile (`POST /v1/profile/fetch`) and opens it with the
/// profile key they shared: their real name, about, status and photo.
pub async fn refresh_profile(account: [u8; 16], key: [u8; 32]) {
    PROFILED.with_borrow_mut(|p| p.insert(account));
    let body = serde_json::json!({ "account": wire::hex(&account) })
        .to_string()
        .into_bytes();
    let answer = match super::signed("POST", "/v1/profile/fetch", Some(body), true).await {
        Ok((200, answer)) => answer,
        Ok((status, _)) => {
            log::info!("a contact's profile wasn't fetched: {status}");
            return;
        }
        Err(e) => {
            log::info!("a contact's profile wasn't fetched: {e}");
            return;
        }
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&answer) else {
        log::info!("a contact's profile answer isn't JSON");
        return;
    };
    let (Some(version), Some(blob)) = (
        v["version"].as_u64(),
        v["profile"].as_str().and_then(wire::unhex),
    ) else {
        log::info!("a contact's profile answer has no profile");
        return;
    };
    let Ok(p) = songbird_content::profile::open(&key, version, &blob) else {
        // Their profile key is older than the profile (rotated since it was shared).
        log::info!("a contact's profile doesn't open with the key they shared");
        return;
    };
    let id = ui_id(&account);
    if !p.name.trim().is_empty() {
        remember_name(&account, "name", p.name.trim());
    }
    if let Some(s) = crate::store::try_store() {
        let name = p.name.trim().to_owned();
        s.contacts.update(|cs| {
            if let Some(c) = cs.iter_mut().find(|c| c.id == id) {
                if !name.is_empty() {
                    c.name.clone_from(&name);
                }
                c.about.clone_from(&p.about);
                c.status_line = p
                    .status
                    .as_ref()
                    .map(|st| st.text.clone())
                    .filter(|t| !t.is_empty());
            }
        });
        if !name.is_empty() {
            s.edit_chat(id, |c| c.title.clone_from(&name));
        }
    }
    if let Some(a) = &p.avatar {
        let _ = super::avatar::fetch(id, &a.id, &a.key).await;
    }
}

pub(crate) fn core() -> Rc<tokio::sync::Mutex<Option<Core>>> {
    CORE.with(Rc::clone)
}

/// A real account's UI contact (and direct chat) ID.
pub fn ui_id(bytes: &[u8; 16]) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&bytes[..8]);
    u64::from_be_bytes(b) | (1 << 63)
}

thread_local! {
    /// Whether presence's contacts are read again periodically.
    static PRESENCE_TIMER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static NOTICING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the disappearing-message sweep runs.
    static SWEEPING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Real groups by UI chat ID (D-0146).
    static GROUPS: RefCell<HashMap<ChatId, [u8; 16]>> = RefCell::new(HashMap::new());
}

/// Sends again a photo or file that failed, from this device's copy in the store (after a
/// restart the app keeps no bytes of its own): its kind, name, size, stand-in and album place
/// come from the failed message, which is then removed.
fn retry_stored(s: Store, chat: ChatId, ui: MsgId, author: [u8; 16], id: [u8; 16]) {
    super::run(async move {
        let found = {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            let row = m.store.message(&author, &id).ok().flatten();
            let bytes = m.store.file(&author, &id, 0).ok().flatten();
            let found = row.zip(bytes).and_then(|(row, bytes)| {
                let p = songbird_app_core::messenger::attachments_of(&row.content)
                    .into_iter()
                    .next()?;
                let meta = songbird_app_core::attachments::FileMeta {
                    content_type: p.content_type,
                    file_name: p.file_name,
                    width: p.width,
                    height: p.height,
                    duration_ms: p.duration_ms,
                    flags: p.flags,
                    waveform: p.waveform,
                    caption: p.caption,
                    blurhash: p.blurhash,
                };
                let album = songbird_app_core::messenger::album_in(&row.content);
                Some(Pending {
                    bytes: bytes.to_vec(),
                    meta,
                    album,
                })
            });
            if found.is_some() {
                let _ = m.delete_for_me(&author, &id);
            }
            found
        };
        let Some(p) = found else {
            s.fail(chat, ui);
            return Err(super::problem("This photo is no longer on this device."));
        };
        MEDIA.with_borrow_mut(|m| m.remove(&ui));
        IDS.with_borrow_mut(|m| m.remove(&ui));
        PENDING.with_borrow_mut(|m| m.insert(ui, p.clone()));
        send_media(s, chat, ui, p);
        Ok(())
    });
}

/// A photo or file being sent: its bytes, what it is, and its album place.
#[derive(Clone)]
struct Pending {
    bytes: Vec<u8>,
    meta: songbird_app_core::attachments::FileMeta,
    album: Option<songbird_app_core::attachments::AlbumRef>,
}

/// Sends again what failed for want of a connection (called once connected): each message the
/// user hasn't retried or deleted meanwhile, in the order it was written.
pub fn resend_waiting() {
    // Photos and messages app-core keeps go at once, not at the next sweep.
    sweep_expired();
    let Some(s) = crate::store::try_store() else {
        return;
    };
    for (chat, id) in RESEND.with_borrow_mut(std::mem::take) {
        if s.message(chat, id)
            .is_some_and(|m| m.status == crate::ui::Tick::Failed)
        {
            s.retry(chat, id);
        }
    }
    // Photos that couldn't download try again quietly, as sends do: a photo opened offline
    // shouldn't need a tap once the connection is back (one try a reconnect, so one that is
    // gone for good costs nothing more).
    let failed =
        global::<FailedMedia>().with_untracked(|f| f.0.iter().copied().collect::<Vec<_>>());
    for msg in failed {
        load_photo(msg);
    }
}

fn resend_later(chat: ChatId, id: MsgId) {
    RESEND.with_borrow_mut(|r| {
        if !r.contains(&(chat, id)) {
            r.push((chat, id));
        }
    });
}

/// Whether `chat` is a real chat (1:1 or group) app-core owns.
pub fn owns(chat: ChatId) -> bool {
    ACCOUNTS.with_borrow(|a| a.contains_key(&chat)) || GROUPS.with_borrow(|g| g.contains_key(&chat))
}

pub(super) fn group_of(chat: ChatId) -> Option<[u8; 16]> {
    GROUPS.with_borrow(|g| g.get(&chat).copied())
}

/// Whether every one of `contacts` is a real account (a group can be made of them).
pub fn all_real(contacts: &[ContactId]) -> bool {
    !contacts.is_empty()
        && contacts
            .iter()
            .all(|c| ACCOUNTS.with_borrow(|a| a.contains_key(c)))
}

/// The UI chat for a real group, created on first sight.
fn ensure_group(s: Store, gid: [u8; 16], title: &str) -> ChatId {
    let id = ui_id(&gid);
    GROUPS.with_borrow_mut(|g| g.insert(id, gid));
    if s.chat(id).is_none() {
        let name = if title.is_empty() {
            "Group".to_string()
        } else {
            title.to_owned()
        };
        s.chats.update(|cs| {
            cs.push(crate::store::seed::chat(id, ChatKind::Group, &name));
        });
    } else if !title.is_empty() {
        s.edit_chat(id, |c| c.title = title.to_owned());
    }
    id
}

/// Waits `ms` milliseconds (on the UI's timers, so no runtime timer is needed).
pub(super) async fn pause(ms: u64) {
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    set_timeout(std::time::Duration::from_millis(ms), move || {
        let _ = tx.send(());
    });
    let _ = rx.await;
}

/// Whether an operation that failed this way may succeed if tried again: another commit came
/// first (409, the group moved on), a budget ran out (429), the server was busy (503), or the
/// network dropped.
fn worth_retrying(e: &songbird_app_core::Error) -> bool {
    matches!(
        e,
        songbird_app_core::Error::Server(409 | 429 | 503) | songbird_app_core::Error::Network
    )
}

/// A group operation in app-core, its failure shown in plain words. Tried up to four times,
/// 2, 4 and 8 seconds apart, when the failure may pass: the lock is let go in between, so the
/// commit that came first is received and the next try starts from it.
fn group_op<F>(chat: ChatId, failed: &'static str, op: F)
where
    F: for<'a> Fn(
            &'a mut Core,
            [u8; 16],
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = songbird_app_core::Result<()>> + 'a>,
        > + 'static,
{
    let Some(gid) = group_of(chat) else { return };
    super::run(async move {
        let mut wait = 2_000;
        for attempt in 0..4 {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            match op(m, gid).await {
                Ok(()) => {
                    // This device's own commit: a call in the group moves to the new keys too.
                    super::calls::group_changed(m, &gid);
                    return Ok(());
                }
                Err(e) if attempt < 3 && worth_retrying(&e) => {
                    drop(guard);
                    pause(wait).await;
                    wait *= 2;
                }
                Err(_) => {
                    // Said where the user is, not only on the Server screen.
                    crate::ui::toast(failed);
                    return Err(super::problem(failed));
                }
            }
        }
        crate::ui::toast(failed);
        Err(super::problem(failed))
    });
}

/// Leaves a real group.
pub fn leave_group(chat: ChatId) {
    group_op(chat, "Leaving the group failed. Try again.", |m, gid| {
        Box::pin(async move {
            m.leave_group(&gid).await?;
            if let Some(s) = crate::store::try_store() {
                super::group_sync::mark(s, &gid, false);
            }
            Ok(())
        })
    });
}

/// Adds real contacts to a real group.
pub fn add_to_group(chat: ChatId, contacts: Vec<ContactId>) {
    let accounts: Vec<[u8; 16]> = contacts.iter().filter_map(|c| account_of(*c)).collect();
    group_op(chat, "They couldn't be added. Try again.", move |m, gid| {
        let accounts = accounts.clone();
        Box::pin(async move { m.add_members(&gid, &accounts).await })
    });
}

/// Removes a real contact from a real group (admins; the server checks the role).
pub fn remove_from_group(chat: ChatId, contact: ContactId) {
    let Some(account) = account_of(contact) else {
        return;
    };
    group_op(
        chat,
        "They couldn't be removed. Only admins can remove people.",
        move |m, gid| Box::pin(async move { m.remove_members(&gid, &[account]).await }),
    );
}

/// The invite link of a real group: this device's, else a new one (the proof key committed
/// into the roles first, D-0148). Shown in the chat once made.
pub fn ensure_link(s: Store, chat: ChatId, fresh: bool) {
    let Some(gid) = group_of(chat) else { return };
    let approval = s.chat(chat).is_some_and(|c| c.permissions.approve_joins);
    // The limits the server enforces on a new link (§6.8).
    let limits = s.invite_settings(chat);
    let ttl_s = match limits.expiry {
        crate::store::ext_groups::InviteExpiry::Never => 0,
        crate::store::ext_groups::InviteExpiry::Day => 86_400,
        crate::store::ext_groups::InviteExpiry::Week => 7 * 86_400,
    };
    let max_uses = limits.uses.limit().unwrap_or(0);
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let current = m.group_link(&gid).ok().flatten().filter(|l| !l.is_empty());
        let url = match (current, fresh) {
            (Some(url), false) => url,
            (old, _) => {
                if let Some(old) = old {
                    let _ = m.revoke_link(&gid, &old).await;
                }
                m.create_link_with(&gid, approval, ttl_s, max_uses)
                    .await
                    .map_err(|_| {
                        crate::ui::toast("The link couldn't be made. Only admins can manage it.");
                        super::problem("The link couldn't be made. Only admins can manage it.")
                    })?
            }
        };
        let expires_ms = m.group_link_limits(&gid).ok().flatten().map_or(0, |l| l.0);
        drop(guard);
        s.edit_chat(chat, |c| c.invite_link = url);
        s.set_invite_settings(chat, |x| {
            x.limits_real = true;
            x.expires_ms = expires_ms;
        });
        Ok(())
    });
}

/// The UI's role for a group role.
fn ui_role(r: songbird_app_core::mls::Role) -> crate::store::Role {
    use songbird_app_core::mls::Role as R;
    match r {
        R::Owner => crate::store::Role::Owner,
        R::Admin | R::Moderator => crate::store::Role::Admin,
        _ => crate::store::Role::Member,
    }
}

/// A real group's settings as its roles hold them (D-0184): who may send, add, edit the info
/// and call; approval; the user's role and the roles of the members shown; its description;
/// and the limits of this device's link. Called at start and whenever the group changes.
fn load_group_admin(s: Store, m: &Core, chat: ChatId, gid: &[u8; 16]) {
    use songbird_app_core::mls::Role as R;
    let Ok(roles) = m.group_roles(gid) else {
        return;
    };
    let p = roles.policy;
    let me = m.local().account;
    let mine = ui_role(roles.role(&songbird_types::AccountId::from_bytes(me)));
    let about = m.group_about(gid).unwrap_or_default();
    let limits = m.group_link_limits(gid).ok().flatten();
    // Who is in it, from the group itself (only the creator's list was kept, so a member who
    // joined saw "0 people"): this account, then the others as contacts. Kept as it was while
    // a device isn't named yet.
    let members: Option<Vec<crate::store::Member>> =
        m.group_accounts(gid).ok().flatten().map(|accounts| {
            std::iter::once(None)
                .chain(
                    accounts
                        .into_iter()
                        .filter(|a| *a != me)
                        .map(|a| Some(ensure_contact(s, a, None))),
                )
                .map(|contact| crate::store::Member {
                    contact,
                    role: crate::store::Role::Member,
                })
                .collect()
        });
    s.edit_chat(chat, |c| {
        if let Some(members) = members {
            c.members = members;
        }
        c.permissions.members_send = p.send <= R::Member;
        c.permissions.members_add = p.add <= R::Member;
        c.permissions.members_edit_info = p.edit_info <= R::Member;
        c.permissions.members_call = p.call <= R::Member;
        c.permissions.approve_joins = p.flags & songbird_app_core::mls::FLAG_APPROVAL != 0;
        // Fixed by the protocol: moderators and above pin and delete others' messages.
        c.permissions.members_pin = false;
        c.permissions.admins_delete_any = true;
        if !matches!(c.kind, ChatKind::Channel { .. }) && c.community.is_none() {
            c.announcement_only = p.send > R::Member;
        }
        if !about.is_empty() {
            c.about = about.clone();
        }
        for member in &mut c.members {
            let account = match member.contact {
                None => Some(me),
                Some(contact) => account_of(contact),
            };
            if let Some(a) = account {
                member.role = if a == me {
                    mine
                } else {
                    ui_role(roles.role(&songbird_types::AccountId::from_bytes(a)))
                };
            }
        }
    });
    if let Some((expires_ms, max_uses, _)) = limits {
        use crate::store::ext_groups::{InviteExpiry, InviteUses};
        let left_ms = expires_ms.saturating_sub(crate::store::now_ms());
        s.set_invite_settings(chat, |x| {
            x.expiry = match expires_ms {
                0 => InviteExpiry::Never,
                _ if left_ms <= 86_400_000 => InviteExpiry::Day,
                _ => InviteExpiry::Week,
            };
            x.uses = match max_uses {
                0 => InviteUses::Unlimited,
                1 => InviteUses::One,
                2..=10 => InviteUses::Ten,
                _ => InviteUses::Hundred,
            };
            x.limits_real = true;
            x.expires_ms = expires_ms;
        });
    }
}

/// Changes a real group's policy to match `perms` (a commit only admins may make, checked by
/// every member). Pinning and deleting others' messages are the protocol's, not the policy's.
pub fn set_group_policy(chat: ChatId, perms: crate::store::GroupPermissions) {
    use songbird_app_core::mls::Role as R;
    let least = |members: bool| if members { R::Member } else { R::Admin };
    group_op(
        chat,
        "The group's settings couldn't be changed. Only admins can change them.",
        move |m, gid| {
            Box::pin(async move {
                m.set_policy(&gid, |p| {
                    if !p.is_channel() {
                        p.send = least(perms.members_send);
                    }
                    p.add = least(perms.members_add);
                    p.edit_info = least(perms.members_edit_info);
                    p.call = least(perms.members_call);
                    if perms.approve_joins {
                        p.flags |= songbird_app_core::mls::FLAG_APPROVAL;
                    } else {
                        p.flags &= !songbird_app_core::mls::FLAG_APPROVAL;
                    }
                })
                .await
            })
        },
    );
}

/// Makes a member of a real group an admin, or a member again (or hands over ownership).
pub fn set_group_role(chat: ChatId, contact: ContactId, role: crate::store::Role) {
    use songbird_app_core::mls::Role as R;
    let Some(account) = account_of(contact) else {
        return;
    };
    let role = match role {
        crate::store::Role::Owner => R::Owner,
        crate::store::Role::Admin => R::Admin,
        crate::store::Role::Member => R::Member,
    };
    group_op(
        chat,
        "The role couldn't be changed. Only admins who outrank them can.",
        move |m, gid| Box::pin(async move { m.set_role(&gid, &account, role).await }),
    );
}

/// Renames a real group or changes its description: every member is told.
pub fn set_group_info(chat: ChatId, title: Option<String>, about: Option<String>) {
    group_op(
        chat,
        "The group's info couldn't be changed. Only those allowed to edit it can.",
        move |m, gid| {
            let (title, about) = (title.clone(), about.clone());
            Box::pin(async move {
                m.set_group_info(&gid, title.as_deref(), about.as_deref())
                    .await
            })
        },
    );
}

/// Loads a real group's pending join requests into its chat (admins).
pub fn refresh_requests(s: Store, chat: ChatId) {
    let Some(gid) = group_of(chat) else { return };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let waiting = m.join_requests(&gid).await.unwrap_or_default();
        drop(guard);
        let ids: Vec<ContactId> = waiting
            .iter()
            .map(|(a, _)| ensure_chat(s, *a, None))
            .collect();
        s.edit_chat(chat, |c| c.join_requests = ids);
        Ok(())
    });
}

/// Approves (adds) or declines a request to join a real group.
pub fn answer_request(chat: ChatId, contact: ContactId, approve: bool) {
    let Some(account) = account_of(contact) else {
        return;
    };
    group_op(
        chat,
        "The request couldn't be answered. Try again.",
        move |m, gid| {
            Box::pin(async move {
                if approve {
                    m.approve_request(&gid, &account).await
                } else {
                    m.decline_request(&gid, &account).await
                }
            })
        },
    );
}

/// Opens a group invite link someone shared: joins, or asks to join.
pub async fn open_group_link(url: &str) -> Result<Option<ChatId>, super::Problem> {
    let lock = core();
    let mut guard = lock.lock().await;
    let m = guard
        .as_mut()
        .ok_or_else(|| super::problem("Not connected yet."))?;
    match m.open_link(url).await {
        Ok(songbird_app_core::mls::links::Opened::Joined(gid)) => {
            let title = m.group_title(&gid).unwrap_or_default();
            drop(guard);
            let s = crate::store::store();
            let chat = ensure_group(s, gid, &title);
            s.push_message(
                chat,
                None,
                Body::System("You joined with an invite link".into()),
            );
            Ok(Some(chat))
        }
        Ok(songbird_app_core::mls::links::Opened::Requested) => {
            toast("Request sent. An admin will let you in.");
            Ok(None)
        }
        Err(_) => Err(super::problem("This invite link doesn't work any more.")),
    }
}

/// A real community's UI ID (its announcement group keeps the group's own).
fn community_ui(cid: &[u8; 16]) -> ChatId {
    ui_id(cid) ^ 1
}

/// Gives a real group's chat its kind: a channel (admin or subscriber), or a community's
/// announcement group (with the community and its groups), from the group's roles (D-0149).
fn apply_kind(
    s: Store,
    chat: ChatId,
    gid: [u8; 16],
    title: &str,
    kind: Option<(bool, bool, songbird_app_core::mls::Role)>,
    community: Option<&[[u8; 16]]>,
) {
    use songbird_app_core::mls::Role as R;
    match kind {
        Some((true, _, role)) => {
            s.edit_chat(chat, |c| {
                c.kind = ChatKind::Channel {
                    followers: 1,
                    admin: role >= R::Admin,
                };
                c.announcement_only = role < R::Admin;
            });
        }
        Some((false, true, role)) => {
            let cid = community_ui(&gid);
            if s.chat(cid).is_none() {
                let mut c = crate::store::seed::chat(cid, ChatKind::Community, title);
                c.members = vec![crate::store::Member {
                    contact: None,
                    role: if role >= R::Owner {
                        crate::store::Role::Owner
                    } else if role >= R::Admin {
                        crate::store::Role::Admin
                    } else {
                        crate::store::Role::Member
                    },
                }];
                s.chats.update(|cs| cs.push(c));
            }
            s.edit_chat(chat, |c| {
                c.community = Some(cid);
                c.announcement_only = role < R::Admin;
                c.title = "Announcements".into();
            });
            for g in community.unwrap_or_default() {
                let gc = ui_id(g);
                if s.chat(gc).is_some() {
                    s.edit_chat(gc, |c| c.community = Some(cid));
                }
            }
        }
        _ => {}
    }
}

/// Creates a real channel: the user posts; others subscribe by its link.
pub fn create_channel(s: Store, title: String) -> ChatId {
    let gid: [u8; 16] = wire::random();
    let chat = ensure_group(s, gid, &title);
    apply_kind(
        s,
        chat,
        gid,
        &title,
        Some((true, false, songbird_app_core::mls::Role::Owner)),
        None,
    );
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.create_channel(gid, &title)
            .await
            .map_err(|_| super::problem("The channel couldn't be created. Try again."))?;
        Ok(())
    });
    chat
}

/// Creates a real community with its announcement group. Answers the community's chat.
pub fn create_community(s: Store, title: String) -> ChatId {
    let cid: [u8; 16] = wire::random();
    let ann = ensure_group(s, cid, &title);
    apply_kind(
        s,
        ann,
        cid,
        &title,
        Some((false, true, songbird_app_core::mls::Role::Owner)),
        None,
    );
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.create_community(cid, &title, &[])
            .await
            .map_err(|_| super::problem("The community couldn't be created. Try again."))?;
        Ok(())
    });
    community_ui(&cid)
}

/// Puts a real group into a real community (an admin of both).
pub fn community_add_group(community: ChatId, group: ChatId) {
    let cid = GROUPS.with_borrow(|g| {
        g.iter()
            .find(|(k, _)| community_ui(&g[*k]) == community)
            .map(|(_, v)| *v)
    });
    let (Some(cid), Some(gid)) = (cid, group_of(group)) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.community_add_group(&cid, &gid).await.map_err(|_| {
            super::problem("The group couldn't be added. You must be an admin of both.")
        })
    });
}

/// Creates a real group with real contacts: the chat shows at once; app-core creates it on the
/// server, adds every member's devices and sends the title (D-0146).
pub fn create_group(s: Store, title: String, members: Vec<ContactId>) -> ChatId {
    let gid: [u8; 16] = wire::random();
    let chat = ensure_group(s, gid, &title);
    let accounts: Vec<[u8; 16]> = members.iter().filter_map(|c| account_of(*c)).collect();
    s.edit_chat(chat, |c| {
        c.members = std::iter::once(crate::store::Member {
            contact: None,
            role: crate::store::Role::Owner,
        })
        .chain(members.iter().map(|&m| crate::store::Member {
            contact: Some(m),
            role: crate::store::Role::Member,
        }))
        .collect();
    });
    // Detached: the creating screen closes right away, and a failure must still be told.
    Owner::detached().run(|| {
        spawn(async move {
            let created = {
                let lock = core();
                let mut guard = lock.lock().await;
                match guard.as_mut() {
                    Some(m) => match m.create_group_with_id(gid, &title, &accounts).await {
                        Ok(_) => true,
                        Err(e) => {
                            if crate::PREVIEW_BUILD {
                                eprintln!("songbird: a group wasn't created ({})", error_kind(&e));
                            }
                            false
                        }
                    },
                    None => false,
                }
            };
            if !created {
                // A group no server knows can't carry a message: it goes, and the user is told
                // (D-0183: a failed creation left a chat whose every message failed).
                GROUPS.with_borrow_mut(|g| g.remove(&chat));
                s.delete_chat(chat);
                crate::ui::toast(
                    "The group couldn't be created. Check your connection and try again.",
                );
            }
        });
    });
    chat
}

pub(super) fn account_of(chat: ChatId) -> Option<[u8; 16]> {
    ACCOUNTS.with_borrow(|a| a.get(&chat).copied())
}

/// The network as app-core needs it: the api signed by this device, and the
/// delivery client.
#[derive(Debug)]
pub struct AppNet;

/// app-core's calls that only read, though sent as POSTs (D-0187). Fetching keys or key
/// packages uses one up: a second try wastes one, which is refilled, rather than leave a
/// conversation or a new group waiting on a dead connection (found on an iPhone: creating a
/// group failed when its delivery key fetch hung).
const POST_READS: &[&str] = &[
    "/v1/communities/state",
    "/v1/devices/identity",
    "/v1/devices/list/fetch",
    "/v1/groups/ds",
    "/v1/groups/log",
    "/v1/groups/state",
    "/v1/keypackages/fetch",
    "/v1/keys/fetch",
    "/v1/kt/audit",
    "/v1/kt/lookup",
    "/v1/kt/roots",
];

/// How long a send waits for the server's answer before the connection is taken for dead.
const SEND_DEADLINE: std::time::Duration = std::time::Duration::from_secs(15);

/// `send`, or a network failure when the server hasn't answered within [`SEND_DEADLINE`]: then
/// the connection is made again (a connection that died without a word would otherwise hold
/// the send until the client's 90 s idle limit). Nothing is lost or doubled: what wasn't
/// confirmed stays queued (the outbox, pending photos) and goes again with the same key or id.
async fn answered<T>(
    send: impl std::future::Future<Output = songbird_app_core::Result<T>>,
) -> songbird_app_core::Result<T> {
    super::within(SEND_DEADLINE, send).await.unwrap_or_else(|| {
        super::ws::connect();
        Err(songbird_app_core::Error::Network)
    })
}

impl Net for AppNet {
    async fn api(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) -> songbird_app_core::Result<(u16, Vec<u8>)> {
        let has_body = !body.is_empty();
        let json = body.first() == Some(&b'{');
        // A read sent as a POST (its query stays out of URLs and logs) goes once more, signed
        // afresh, when a dead connection runs it out of time; a write never does (D-0187).
        let read = method == "POST" && POST_READS.contains(&path);
        let sent = if read {
            super::signed_read(method, path, has_body.then_some(body), json).await
        } else {
            super::signed(method, path, has_body.then_some(body), json).await
        };
        // Which call, not whose: the path without any id in it (hex segments go).
        let at = || {
            path.split('/')
                .filter(|seg| seg.len() < 16 || !seg.bytes().all(|b| b.is_ascii_hexdigit()))
                .collect::<Vec<_>>()
                .join("/")
        };
        if crate::PREVIEW_BUILD
            && let Ok((status, _)) = &sent
            && *status >= 400
        {
            eprintln!("songbird: {method} {} answered {status}", at());
        }
        sent.map_err(|p| {
            if crate::PREVIEW_BUILD {
                eprintln!("songbird: {method} {} failed: {}", at(), p.0);
            }
            songbird_app_core::Error::Network
        })
    }

    async fn upload(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) -> songbird_app_core::Result<(u16, Vec<u8>)> {
        super::signed_upload(method, path, body)
            .await
            .map_err(|_| songbird_app_core::Error::Network)
    }

    async fn fetch(
        &self,
        path_or_url: &str,
    ) -> songbird_app_core::Result<(u16, Vec<u8>, Option<String>)> {
        super::unsigned("GET", path_or_url)
            .await
            .map(|(s, b)| (s, b, None))
            .map_err(|_| songbird_app_core::Error::Network)
    }

    async fn fetch_post(&self, path: &str) -> songbird_app_core::Result<u16> {
        super::unsigned("POST", path)
            .await
            .map(|(s, _)| s)
            .map_err(|_| songbird_app_core::Error::Network)
    }

    async fn send_group(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        body: Vec<u8>,
    ) -> songbird_app_core::Result<SendStatus> {
        let client = super::ws::client().ok_or(songbird_app_core::Error::Network)?;
        super::usage::count(super::usage::Lane::Messages, body.len() + 40, 0);
        answered(async move {
            client
                .send_with(
                    idempotency_key,
                    hints,
                    songbird_proto::frame::SendPayload::Shared {
                        devices: Vec::new(),
                        body: body.into(),
                    },
                )
                .await
                .map_err(|_| songbird_app_core::Error::Network)
        })
        .await
    }

    async fn ephemeral(
        &self,
        device: DeviceIdBytes,
        payload: Vec<u8>,
    ) -> songbird_app_core::Result<()> {
        let client = super::ws::client().ok_or(songbird_app_core::Error::Network)?;
        super::usage::count(super::usage::Lane::Messages, payload.len() + 24, 0);
        client
            .ephemeral(DeviceId::from_bytes(device), payload.into())
            .await
            .map_err(|_| songbird_app_core::Error::Network)
    }

    async fn attention(
        &self,
        device: DeviceIdBytes,
        payload: Vec<u8>,
    ) -> songbird_app_core::Result<()> {
        let client = super::ws::client().ok_or(songbird_app_core::Error::Network)?;
        super::usage::count(super::usage::Lane::Messages, payload.len() + 24, 0);
        client
            .attention(DeviceId::from_bytes(device), payload.into())
            .await
            .map_err(|_| songbird_app_core::Error::Network)
    }

    async fn send(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        recipients: Vec<(DeviceIdBytes, Vec<u8>)>,
    ) -> songbird_app_core::Result<SendStatus> {
        let client = super::ws::client().ok_or(songbird_app_core::Error::Network)?;
        let size: usize = recipients.iter().map(|(_, p)| p.len() + 20).sum();
        super::usage::count(super::usage::Lane::Messages, size + 40, 0);
        let r = recipients
            .into_iter()
            .map(|(d, e)| Recipient {
                device: DeviceId::from_bytes(d),
                envelope: e.into(),
            })
            .collect();
        answered(async move {
            client
                .send_hinted(idempotency_key, hints, r)
                .await
                .map_err(|_| songbird_app_core::Error::Network)
        })
        .await
    }
}

fn stored_seed(key: &str) -> [u8; 32] {
    if let Some(s) = Storage::get_item(key)
        .and_then(|h| wire::unhex(&h))
        .and_then(|v| <[u8; 32]>::try_from(v).ok())
    {
        return s;
    }
    let s: [u8; 32] = wire::random();
    if let Err(e) = Storage::set_item(key, wire::hex(&s)) {
        log::warn!("core storage: {e}");
    }
    s
}

fn hex16(s: &str) -> Option<[u8; 16]> {
    wire::unhex(s)?.try_into().ok()
}

/// Erases app-core's database on this device (D-0182): its key first, so whatever a deletion
/// leaves on flash can't be read, then the file and SQLite's journals. For Forget, and for a
/// store another account left.
pub(super) fn erase_store() {
    Storage::remove_item(K_DB_KEY);
    Storage::remove_item(K_NAMES);
    if let Some(dir) = data_dir() {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let _ = std::fs::remove_file(dir.join(format!("{DB_FILE}{suffix}")));
        }
    }
}

/// Opens app-core for this device (once per connection), publishing its keys,
/// device list and profile on the first run. Shows every stored chat.
pub async fn start() -> Result<(), super::Problem> {
    let lock = core();
    let mut guard = lock.lock().await;
    if guard.is_some() {
        return Ok(());
    }
    let (Some(account), Some(device)) = live().with_untracked(|l| {
        (
            l.account.as_deref().and_then(hex16),
            l.device.as_deref().and_then(hex16),
        )
    }) else {
        return Ok(());
    };
    let path = data_dir()
        .ok_or_else(|| super::problem("This device has no place to keep messages."))?
        .join(DB_FILE);
    let open = || {
        CoreStore::open(&path, &stored_seed(K_DB_KEY))
            .map_err(|_| super::problem("Your messages on this device couldn't be opened."))
    };
    let mut store = open()?;
    // A store another account left on this device (signed up again after Forget, from a build
    // before it erased the store, D-0182): never this account's, so it starts over, and this
    // account's keys and device list are published as on any first run.
    if store
        .local()
        .ok()
        .flatten()
        .is_some_and(|l| l.account != account)
    {
        drop(store);
        erase_store();
        store = open()?;
    }
    // The profile key the app publishes (`profile`) is the one app-core shares.
    store
        .put_secret("profile_key", &super::profile::profile_key())
        .map_err(|_| super::problem("Your messages on this device couldn't be opened."))?;
    let first = store.local().ok().flatten().is_none();
    let mut m = if first {
        let identity = X25519Pair::from_secret(&stored_seed(K_DEVICE_IDENTITY))
            .map_err(|_| super::problem("This device's key is damaged."))?;
        Messenger::create(
            store,
            AppNet,
            Local {
                account,
                device,
                identity,
            },
            None,
        )
    } else {
        Messenger::open(store, AppNet, None)
    }
    .map_err(|_| super::problem("Your messages on this device couldn't be opened."))?;
    if first {
        m.publish_keys(true)
            .await
            .map_err(|_| super::problem("This device's keys couldn't be published."))?;
        // Groups (D-0146): KeyPackages others add this device with.
        let _ = m
            .publish_key_packages(songbird_app_core::mls::client::KEY_PACKAGES, true)
            .await;
        // The primary signs the account's device list with the account key.
        if let Some(key) = Storage::get_item("sb.identity_seed")
            .and_then(|h| wire::unhex(&h))
            .and_then(|v| <[u8; 32]>::try_from(v).ok())
            .and_then(|s| wire::ed25519(&s))
        {
            let _ = m.publish_device_list(&key, |_, _| false).await;
        }
    } else {
        let _ = m.refill_keys().await;
    }
    // The profile, at every connection: an upload lost before (a refused version, no network)
    // goes now; one the server already holds sends nothing.
    if let Some(s) = crate::store::try_store() {
        super::profile::publish(s);
    }
    // Texts and group messages waiting go now; photos still to upload go after, without
    // holding app-core while they upload (D-0187).
    let _ = m.flush_queued().await;
    finish_pending();
    if let Some(s) = crate::store::try_store() {
        show_all(s, &m);
        // Who is in each group, named where this device hadn't yet (one it created), then shown.
        for c in m
            .store
            .chats()
            .unwrap_or_default()
            .iter()
            .filter(|c| c.group)
        {
            if m.group_accounts(&c.id).ok().flatten().is_none() {
                let _ = m.name_group_members(&c.id).await;
                load_group_admin(s, &m, ui_id(&c.id), &c.id);
            }
        }
        // The account's groups, recorded for its other devices; ones it joined elsewhere,
        // joined here (D-0167).
        super::group_sync::publish(s, &m);
        super::group_sync::join_missing(s);
    }
    super::calls::show_links(&m);
    if let Some(s) = crate::store::try_store() {
        // A crash report from last time, sent only if the user allows them (D-0170).
        super::crash::flush(s);
        // This device's push token, registered (D-0175). The system's call screen (D-0176)
        // started at launch already.
        super::push::install();
        // The app icon the person chose (D-0179).
        super::icon::on_start(s);
    }
    if let Some(s) = crate::store::try_store() {
        super::chat_state::reload(s);
    }
    if let Some(s) = crate::store::try_store() {
        super::presence::refresh(s);
        // New contacts (a profile key shared since) start getting presence within minutes.
        if !PRESENCE_TIMER.replace(true) {
            Owner::detached().run(|| {
                set_interval(std::time::Duration::from_secs(300), move || {
                    super::presence::refresh(s);
                });
            });
        }
    }
    super::packs::show(&m);
    clear_media_cache();
    // Security notices (key transparency, new devices; D-0168): shown as they come.
    show_notices(&m);
    if !NOTICING.replace(true) {
        Owner::detached().run(|| {
            set_interval(std::time::Duration::from_secs(20), || {
                let lock = core();
                let Ok(guard) = lock.try_lock() else {
                    return;
                };
                if let Some(m) = guard.as_ref() {
                    show_notices(m);
                }
            });
        });
    }
    // Disappearing messages go on time, even with the app left open.
    if !SWEEPING.replace(true) {
        sweep_expired();
        Owner::detached().run(|| {
            set_interval(std::time::Duration::from_secs(15), sweep_expired);
        });
    }
    let keyed: Vec<([u8; 16], [u8; 32])> = m
        .store
        .chats()
        .unwrap_or_default()
        .iter()
        .filter_map(|c| Some((c.id, *m.store.profile_key(&c.id).ok().flatten()?)))
        .collect();
    *guard = Some(m);
    drop(guard);
    for (account, key) in keyed {
        refresh_profile(account, key).await;
    }
    Ok(())
}

/// Closes app-core (disconnect, forget).
pub fn stop() {
    super::calls::stop();
    let lock = core();
    if let Ok(mut g) = lock.try_lock() {
        *g = None;
    }
    ACCOUNTS.with_borrow_mut(HashMap::clear);
    OUTGOING.with_borrow_mut(HashMap::clear);
}

fn minutes(ms: u64) -> i64 {
    crate::store::minutes_of_ms(ms)
}

fn tick(s: Status) -> Tick {
    match s {
        Status::Failed => Tick::Failed,
        Status::Sending => Tick::Sending,
        Status::Sent => Tick::Sent,
        Status::Delivered => Tick::Delivered,
        Status::Read => Tick::Read,
        Status::Played => Tick::Played,
    }
}

/// The UI contact and chat for a real account, created on first sight.
/// Contacts' names on this device, by account (hex): the username typed to reach them, and the
/// name their profile gave. Kept in the vault: app-core's store has no names, so without this a
/// restart showed every contact as "Songbird user …" (D-0183).
const K_NAMES: &str = "sb.contact_names";

fn names() -> serde_json::Map<String, serde_json::Value> {
    Storage::get_item(K_NAMES)
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// Remembers `account`'s `field` (`username` or `name`).
fn remember_name(account: &[u8; 16], field: &str, value: &str) {
    let mut all = names();
    let entry = all
        .entry(wire::hex(account))
        .or_insert_with(|| serde_json::json!({}));
    if entry[field].as_str() == Some(value) {
        return;
    }
    entry[field] = serde_json::Value::String(value.to_owned());
    if let Err(e) = Storage::set_item(K_NAMES, serde_json::Value::Object(all).to_string()) {
        log::warn!("contact names: {e}");
    }
}

/// What this device knows `account` as: their profile's name, else the username typed.
fn known_name(account: &[u8; 16]) -> (Option<String>, Option<String>) {
    let all = names();
    let e = all.get(&wire::hex(account));
    let get = |k: &str| {
        e.and_then(|e| e[k].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    (get("name"), get("username"))
}

fn ensure_chat(s: Store, account: [u8; 16], name: Option<&str>) -> ChatId {
    let id = ensure_contact(s, account, name);
    if s.chat(id).is_none() {
        let title = s.contact_name(Some(id));
        s.chats.update(|cs| {
            cs.push(crate::store::seed::chat(id, ChatKind::Direct(id), &title));
        });
    }
    id
}

/// The UI contact for `account` (a group member, a sender), made with the best name known.
fn ensure_contact(s: Store, account: [u8; 16], name: Option<&str>) -> ContactId {
    let id = ui_id(&account);
    ACCOUNTS.with_borrow_mut(|a| a.insert(id, account));
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        remember_name(&account, "username", n);
    }
    if s.contact(id).is_none() {
        let hex = wire::hex(&account);
        let (profile_name, username) = known_name(&account);
        let username = name.map(str::to_owned).or(username);
        let title = profile_name
            .or_else(|| username.clone())
            .unwrap_or_else(|| format!("Songbird user {}", &hex[..6]));
        s.contacts.update(|cs| {
            cs.push(Contact {
                id,
                name: title.clone(),
                username: username.unwrap_or_default(),
                about: String::new(),
                status_line: None,
                presence: Presence::LastSeen(None),
                verified: false,
                key_changed: false,
                safety_number: String::new(),
                blocked: false,
                // A choice another of the user's devices made (D-0184).
                nudges_off: super::records::under(&crate::store::chat_key(id, "nudges"))
                    .iter()
                    .any(|(_, v)| v == "off"),
            });
        });
    }
    id
}

fn show(s: Store, me: &[u8; 16], row: &MessageRow, count_unread: bool) {
    let in_group = GROUPS.with_borrow(|g| g.values().any(|x| *x == row.chat));
    let chat = if in_group {
        ui_id(&row.chat)
    } else {
        ensure_chat(s, row.chat, None)
    };
    let mine = row.author == *me;
    // In a group the sender is a contact of their own.
    let sender = if in_group && !mine {
        Some(ensure_chat(s, row.author, None))
    } else {
        None
    };
    let id = ui_id(&row.id);
    if s.message(chat, id).is_some()
        || OUTGOING.with_borrow(|o| o.iter().any(|(_, v)| *v == row.id))
    {
        return;
    }
    let from = if mine {
        None
    } else {
        Some(sender.unwrap_or(chat))
    };
    let body = body_of(row);
    IDS.with_borrow_mut(|m| m.insert(id, (row.author, row.id)));
    let media = matches!(
        body,
        Body::Image { .. }
            | Body::File { .. }
            | Body::Video { .. }
            | Body::ViewOnce { .. }
            | Body::Voice { .. }
    ) || (matches!(body, Body::Sticker { .. })
        && songbird_app_core::packs::sticker_in(&row.content).is_some_and(|(_, _, img)| img));
    if media {
        MEDIA.with_borrow_mut(|m| m.insert(id, (row.author, row.id)));
        // The photo's blurred stand-in, drawn until the photo itself is here (D-0186).
        if !mine && let Some(p) = songbird_app_core::messenger::attachments_of(&row.content).first()
        {
            keep_blur(id, &p.blurhash);
        }
    }
    let album =
        songbird_app_core::messenger::album_in(&row.content).map(|a| crate::store::AlbumTag {
            id: a.id,
            index: a.index,
            count: a.count,
        });
    s.messages.update(|m| {
        m.entry(chat).or_default().push(crate::store::Message {
            id,
            chat,
            from,
            body,
            at: minutes(row.sent_ms),
            status: tick(row.status),
            // The message it answers, when this device shows that one too.
            reply_to: songbird_app_core::messenger::quote_in(&row.content)
                .and_then(|(author, id)| ui_of(&author, &id)),
            reactions: Vec::new(),
            edited: false,
            starred: false,
            pinned: false,
            forwarded: false,
            receipts: Vec::new(),
            album,
        });
    });
    // Auto-download (Settings → Storage and data): what the user allowed,
    // by kind, for the link in use now (D-0188).
    if media {
        let photo = s
            .message(chat, id)
            .is_some_and(|m| matches!(m.body, Body::Image { .. }));
        let (wifi, mobile) = s
            .settings
            .with_untracked(|x| if photo { x.auto_photos } else { x.auto_docs });
        let allowed = if super::net_route::mobile_choice(untracked(network), is_desktop()) {
            mobile
        } else {
            wifi
        };
        // This device's own photos are in its store already: always shown (D-0183).
        if photo && (mine || allowed) {
            load_photo(id);
        }
    }
    if !mine && count_unread {
        s.edit_chat(chat, |c| c.unread += 1);
        s.on_incoming(chat);
        let sender = s.contact(chat).map(|c| c.name);
        s.arrive(crate::store::Arrival::Message {
            chat,
            sender,
            preview: row.text.clone(),
        });
    }
}

/// Shown media by UI message (photos as images).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown(pub HashMap<MsgId, nsh_core::element::ImageSrc>);

fn shown() -> Signal<Shown> {
    global::<Shown>()
}

/// Whether `msg` is a real attachment app-core holds.
pub fn is_media(msg: MsgId) -> bool {
    MEDIA.with_borrow(|m| m.contains_key(&msg))
}

/// The photo of a real media message, once this device has it (tracked).
pub fn media_src(msg: MsgId) -> Option<nsh_core::element::ImageSrc> {
    shown().with(|m| m.0.get(&msg).cloned())
}

fn show_bytes(msg: MsgId, bytes: &[u8]) {
    let src = nsh_core::element::ImageSrc::from(super::avatar::data_uri(bytes));
    shown().update(|m| {
        m.0.insert(msg, src);
    });
}

/// Fetches a real media message's file (from the encrypted store, else the
/// server: downloaded, verified, kept), then `then` with its bytes.
fn with_file(msg: MsgId, then: impl FnOnce(Vec<u8>) + 'static) {
    let Some((author, id)) = MEDIA.with_borrow(|m| m.get(&msg).copied()) else {
        return;
    };
    super::run(async move {
        let bytes = file_unlocked(author, id, 0)
            .await
            .map_err(|_| super::problem("The file couldn't be downloaded. Try again."))?;
        then(bytes.to_vec());
        Ok(())
    });
}

/// Saves a real photo or video message to the library (D-0174): the Photos library on iOS, the
/// shared collections on Android, the Pictures folder on a computer. `quiet`: no word on
/// success (the automatic save of received media). View-once media are never saved. Answers
/// whether `msg` is a real media message.
pub fn save_to_library(msg: MsgId, quiet: bool) -> bool {
    use songbird_device::photos::{self, Failure, Kind};
    let Some((author, id)) = MEDIA.with_borrow(|m| m.get(&msg).copied()) else {
        return false;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let row = m
            .store
            .message(&author, &id)
            .ok()
            .flatten()
            .ok_or_else(|| super::problem("This message is gone."))?;
        if songbird_app_core::messenger::view_once_in(&row.content) {
            return Err(super::problem(
                "View-once photos and videos can't be saved.",
            ));
        }
        let pointer = songbird_app_core::messenger::attachments_of(&row.content)
            .into_iter()
            .next()
            .ok_or_else(|| super::problem("There's nothing to save."))?;
        drop(guard);
        let bytes = file_unlocked(author, id, 0)
            .await
            .map_err(|_| super::problem("The file couldn't be downloaded. Try again."))?;
        let video = pointer.content_type.starts_with("video/");
        let name = if pointer.file_name.is_empty() {
            format!(
                "Songbird-{}.{}",
                row.sent_ms,
                pointer.content_type.rsplit('/').next().unwrap_or("bin")
            )
        } else {
            pointer.file_name.clone()
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        photos::save(
            bytes.to_vec(),
            if video { Kind::Video } else { Kind::Photo },
            &name,
            &pointer.content_type,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        );
        match rx.await.unwrap_or(Err(Failure::Failed)) {
            Ok(()) => {
                if !quiet {
                    crate::ui::toast(if is_desktop_os() {
                        "Saved to Pictures › Songbird"
                    } else {
                        "Saved to your photos"
                    });
                }
                Ok(())
            }
            Err(Failure::Denied) => Err(super::problem(
                "Songbird isn't allowed to add to your photos. Allow it in your device's settings, then try again.",
            )),
            Err(Failure::Failed) => Err(super::problem("It couldn't be saved. Try again.")),
        }
    });
    true
}

fn is_desktop_os() -> bool {
    !matches!(
        os(),
        nsh_core::platform::Os::Ios | nsh_core::platform::Os::Android
    )
}

/// Marks a shown view-once message opened when it was opened here before.
fn show_once_state(s: Store, m: &Core, row: &MessageRow) {
    if songbird_app_core::messenger::view_once_in(&row.content)
        && m.view_once_opened(&row.author, &row.id).unwrap_or(false)
        && let Some(msg) = ui_of(&row.author, &row.id)
    {
        edit_shown(s, msg, |x| {
            if let Body::ViewOnce { opened, .. } = &mut x.body {
                *opened = true;
            }
        });
    }
}

/// Where decrypted videos wait while they play (the platform's player needs a file): inside the
/// app's own data folder, emptied when app-core opens.
fn media_cache() -> Option<std::path::PathBuf> {
    data_dir().map(|d| d.join("media-playing"))
}

/// Empties the playing-media folder (at start, and when a view-once video closes).
pub fn clear_media_cache() {
    if let Some(dir) = media_cache() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A playable file for a real video message, then `then` with its `file://` URL.
pub fn media_file(msg: MsgId, then: impl FnOnce(String) + 'static) {
    with_file(msg, move |bytes| {
        if let Some(url) = write_playing(msg, &bytes) {
            then(url);
        }
    });
}

/// The file's extension the platform's player goes by.
fn extension_of(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        "wav"
    } else if bytes.get(4..8) == Some(b"ftyp") {
        "mp4"
    } else if bytes.starts_with(b"OggS") {
        "ogg"
    } else {
        "bin"
    }
}

fn write_playing(msg: MsgId, bytes: &[u8]) -> Option<String> {
    let dir = media_cache()?;
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{msg:016x}.{}", extension_of(bytes)));
    std::fs::write(&path, bytes).ok()?;
    Some(format!("file://{}", path.display()))
}

/// Sends a photo to be viewed once in a real chat.
pub fn send_view_once(s: Store, chat: ChatId, f: nsh_core::picker::PickedFile) {
    let Some(target) = core_chat(chat) else {
        return;
    };
    let bytes = f.data.bytes().to_vec();
    if bytes.is_empty() {
        return;
    }
    let ui = s.push_message(
        chat,
        None,
        Body::ViewOnce {
            photo: !f.mime.starts_with("video/"),
            opened: true,
        },
    );
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: f.mime.clone(),
        file_name: f.name.clone(),
        width: u32::try_from(f.size.width.0).unwrap_or(0),
        height: u32::try_from(f.size.height.0).unwrap_or(0),
        ..Default::default()
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let me = m.local().account;
        match m.send_view_once(&target, &bytes, &meta).await {
            Ok(id) => {
                let status = m
                    .store
                    .message(&me, &id)
                    .ok()
                    .flatten()
                    .map_or(Status::Sent, |r| r.status);
                drop(guard);
                OUTGOING.with_borrow_mut(|o| o.insert(ui, id));
                IDS.with_borrow_mut(|x| x.insert(ui, (me, id)));
                set_status(s, &id, status);
                Ok(())
            }
            Err(_) => {
                drop(guard);
                s.fail(chat, ui);
                Err(super::problem("The photo couldn't be sent."))
            }
        }
    });
}

/// Opens a received view-once message: its file is read, deleted from this device at once,
/// and shown in a viewer that keeps no copy.
pub fn open_view_once(s: Store, chat: ChatId, msg: MsgId) {
    let Some((author, id)) = MEDIA.with_borrow(|m| m.get(&msg).copied()) else {
        return;
    };
    super::run(async move {
        let bytes = file_unlocked(author, id, 0).await;
        let got = {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            let video = m
                .store
                .message(&author, &id)
                .ok()
                .flatten()
                .and_then(|r| {
                    songbird_app_core::messenger::attachments_of(&r.content)
                        .into_iter()
                        .next()
                })
                .is_some_and(|p| p.content_type.starts_with("video/"));
            // Gone from here as soon as it is read (as it is opened).
            let _ = m.consume_view_once(&author, &id);
            bytes.map(|b| (b.to_vec(), video))
        };
        let _ = chat;
        edit_shown(s, msg, |x| {
            if let Body::ViewOnce { opened, .. } = &mut x.body {
                *opened = true;
            }
        });
        let (bytes, video) =
            got.map_err(|_| super::problem("This view-once message can't be opened any more."))?;
        let src = if video {
            match write_playing(msg, &bytes) {
                Some(url) => crate::features::media::OnceSource::Video(url),
                None => return Err(super::problem("The video couldn't be shown.")),
            }
        } else {
            crate::features::media::OnceSource::Photo(nsh_core::element::ImageSrc::from(
                super::avatar::data_uri(&bytes),
            ))
        };
        crate::features::media::view_once(src);
        Ok(())
    });
}

/// Photos whose download failed (by UI message): their bubble offers to try again.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FailedMedia(pub std::collections::HashSet<MsgId>);

/// Whether `msg`'s photo couldn't be downloaded (tracked).
pub fn photo_failed(msg: MsgId) -> bool {
    global::<FailedMedia>().with(|f| f.0.contains(&msg))
}

/// Media messages whose files are downloading now (a spinner over the photo, D-0186).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadingMedia(pub std::collections::HashSet<MsgId>);

/// Whether `msg`'s file is downloading (tracked).
pub fn photo_loading(msg: MsgId) -> bool {
    global::<LoadingMedia>().with(|l| l.0.contains(&msg))
}

/// Received photos' blurred stand-ins (D-0186), drawn until the photo itself has downloaded.
#[derive(Clone, Default)]
pub struct Blurs(pub std::collections::HashMap<MsgId, nsh_core::element::ImageSrc>);

/// The blurred stand-in of `msg`'s photo, while there is one (tracked).
pub fn blur_src(msg: MsgId) -> Option<nsh_core::element::ImageSrc> {
    global::<Blurs>().with(|b| b.0.get(&msg).cloned())
}

/// `rgba` (`w` × `h`, straight 8-bit) as a PNG.
fn png_of(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let mut writer = e.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// Keeps `msg`'s stand-in from the `hash` its sender computed (checked: a malformed one is
/// simply not drawn).
fn keep_blur(msg: MsgId, hash: &str) {
    if hash.is_empty() {
        return;
    }
    if let Some(px) = songbird_app_core::blurhash::decode(hash, 24, 24) {
        // As a PNG, the way photos themselves are shown: a raw pixel source drew nothing on
        // iOS (found on an iPhone: the tiles stayed grey).
        let Some(png) = png_of(24, 24, &px) else {
            return;
        };
        let src = nsh_core::element::ImageSrc::from(super::avatar::data_uri(&png));
        global::<Blurs>().update(|b| {
            b.0.insert(msg, src);
        });
    }
}

/// Shows a photo (downloading it if needed), quietly: an automatic download that fails leaves
/// its bubble offering to try again.
pub fn load_photo(msg: MsgId) {
    fetch_photo(msg, false);
}

/// Downloads a photo the user asked for: a failure is said (D-0183: a failed download left a
/// blank bubble with no word why).
pub fn retry_photo(msg: MsgId) {
    fetch_photo(msg, true);
}

fn fetch_photo(msg: MsgId, asked: bool) {
    if media_src(msg).is_some() {
        return;
    }
    let Some((author, id)) = MEDIA.with_borrow(|m| m.get(&msg).copied()) else {
        return;
    };
    let failed = global::<FailedMedia>();
    failed.update(|f| {
        f.0.remove(&msg);
    });
    let loading = global::<LoadingMedia>();
    if loading.with_untracked(|l| l.0.contains(&msg)) {
        return;
    }
    loading.update(|l| {
        l.0.insert(msg);
    });
    // Detached: the bubble that asked may scroll away before the file arrives.
    Owner::detached().run(|| {
        spawn(async move {
            let got = file_unlocked(author, id, 0)
                .await
                .ok()
                .map(|b| b.to_vec());
            loading.update(|l| {
                l.0.remove(&msg);
            });
            match got {
                Some(bytes) => show_bytes(msg, &bytes),
                None => {
                    failed.update(|f| {
                        f.0.insert(msg);
                    });
                    if asked {
                        crate::ui::toast(
                            "The photo couldn't be downloaded. Check your connection and try again.",
                        );
                    }
                }
            }
        });
    });
}

/// A JPEG's or PNG's blurred stand-in (D-0186): decoded, averaged down to at most 32 pixels a
/// side, then a few cosine components. Empty when it can't be decoded (the photo is still sent).
fn blurhash_of(photo: &[u8]) -> String {
    let Some((w, h, px)) = rgb_of(photo) else {
        return String::new();
    };
    if w == 0 || h == 0 || px.len() < w * h * 3 {
        return String::new();
    }
    let side = 32usize;
    let (sw, sh) = if w >= h {
        (side, (h * side).div_ceil(w).max(1))
    } else {
        ((w * side).div_ceil(h).max(1), side)
    };
    let mut small = Vec::with_capacity(sw * sh * 3);
    for y in 0..sh {
        let (y0, y1) = (y * h / sh, ((y + 1) * h / sh).max(y * h / sh + 1));
        for x in 0..sw {
            let (x0, x1) = (x * w / sw, ((x + 1) * w / sw).max(x * w / sw + 1));
            let mut sum = [0u64; 3];
            for yy in y0..y1.min(h) {
                for xx in x0..x1.min(w) {
                    let i = (yy * w + xx) * 3;
                    for (s, v) in sum.iter_mut().zip(px.get(i..i + 3).unwrap_or(&[0, 0, 0])) {
                        *s += u64::from(*v);
                    }
                }
            }
            let n = ((y1.min(h) - y0) * (x1.min(w) - x0)).max(1) as u64;
            small.extend(sum.map(|s| u8::try_from(s / n).unwrap_or(255)));
        }
    }
    let (cx, cy) = if sw >= sh { (4, 3) } else { (3, 4) };
    songbird_app_core::blurhash::encode(cx, cy, sw as u32, sh as u32, &small).unwrap_or_default()
}

/// The largest picture decoded for its stand-in: 64 MiB of pixels (a 16-megapixel PNG with
/// alpha). Anything bigger goes without one rather than holding that much memory.
const MAX_DECODE: usize = 64 << 20;

/// A JPEG's or PNG's pixels as width, height and RGB rows (3 bytes a pixel); `None` for any
/// other kind, or one that doesn't decode. Screenshots are PNGs: without this they arrived as
/// flat grey (found on an iPhone).
fn rgb_of(photo: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    if photo.starts_with(&[0xFF, 0xD8]) {
        use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut d = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(photo), options);
        let px = d.decode().ok()?;
        let info = d.info()?;
        return Some((usize::from(info.width), usize::from(info.height), px));
    }
    if !photo.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut d = png::Decoder::new_with_limits(
        std::io::Cursor::new(photo),
        png::Limits { bytes: MAX_DECODE },
    );
    // Palette, grey and 16-bit pictures all come out as 8-bit grey or colour, with or
    // without alpha.
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = d.read_info().ok()?;
    let size = reader.output_buffer_size()?;
    if size > MAX_DECODE {
        return None;
    }
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (
        usize::try_from(info.width).ok()?,
        usize::try_from(info.height).ok()?,
    );
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in buf.chunks(info.line_size).take(h) {
        for p in row.chunks_exact(channels).take(w) {
            // Transparent parts are drawn on the bubble's dark tile: weigh colour by alpha.
            let (c, a) = match *p {
                [g] => ([g; 3], 255),
                [g, a] => ([g; 3], a),
                [r, g, b] => ([r, g, b], 255),
                [r, g, b, a] => ([r, g, b], a),
                _ => return None,
            };
            rgb.extend(c.map(|v| u8::try_from(u16::from(v) * u16::from(a) / 255).unwrap_or(v)));
        }
    }
    Some((w, h, rgb))
}

/// Saves a real media message's file where the user chooses.
pub fn save_media(msg: MsgId, name: String) {
    with_file(msg, move |b| crate::ui::save_file(name, b));
}

/// Sends picked files: shown at once as Sending, then encrypted, uploaded
/// and sent by app-core (D-0141).
pub fn send_picked(s: Store, chat: ChatId, files: Vec<nsh_core::picker::PickedFile>, photos: bool) {
    let group = group_of(chat);
    let to = account_of(chat);
    if group.is_none() && to.is_none() {
        return;
    }
    // Photos and videos picked together go as one album (D-0186): each its own message, all
    // with the album's id and their places, so the receiver draws the album from the first.
    let media = |f: &nsh_core::picker::PickedFile| photos || f.mime.starts_with("video/");
    let count = files
        .iter()
        .filter(|f| media(f) && !f.data.bytes().is_empty())
        .count();
    let album_id = (count >= 2)
        .then(|| songbird_app_core::crypto::random::<16>().ok().map(|r| *r))
        .flatten();
    let mut place = 0u32;
    for f in files {
        let bytes = f.data.bytes().to_vec();
        if bytes.is_empty() {
            continue;
        }
        let body = if f.mime.starts_with("video/") {
            Body::Video {
                caption: String::new(),
                secs: 0,
            }
        } else if photos {
            Body::Image {
                caption: String::new(),
                alt: f.name.clone(),
                w: u32::try_from(f.size.width.0).unwrap_or(1).max(1),
                h: u32::try_from(f.size.height.0).unwrap_or(1).max(1),
                hd: s.settings.with_untracked(|x| x.hd_uploads),
            }
        } else {
            Body::File {
                name: f.name.clone(),
                size: human_size(bytes.len()),
                kind: kind_of(&f.mime),
            }
        };
        let album = album_id.filter(|_| media(&f)).map(|id| {
            let a = songbird_app_core::attachments::AlbumRef {
                id,
                index: place,
                count: u32::try_from(count).unwrap_or(u32::MAX),
            };
            place += 1;
            a
        });
        let ui = s.push_message(chat, None, body);
        if let Some(a) = album {
            s.set_album(
                chat,
                ui,
                crate::store::AlbumTag {
                    id: a.id,
                    index: a.index,
                    count: a.count,
                },
            );
        }
        if photos {
            show_bytes(ui, &bytes);
        }
        let meta = songbird_app_core::attachments::FileMeta {
            content_type: f.mime.clone(),
            file_name: f.name.clone(),
            width: u32::try_from(f.size.width.0).unwrap_or(0),
            height: u32::try_from(f.size.height.0).unwrap_or(0),
            ..Default::default()
        };
        let p = Pending { bytes, meta, album };
        PENDING.with_borrow_mut(|m| m.insert(ui, p.clone()));
        send_media(s, chat, ui, p);
    }
}

thread_local! {
    /// Photo and file messages (app-core ids) uploading now (D-0187): a flush never starts a
    /// second upload of one.
    static FINISHING: RefCell<std::collections::HashSet<[u8; 16]>> =
        RefCell::new(std::collections::HashSet::new());
}

/// A message marked as uploading while this lives (cleared even if its task is dropped).
struct Finishing([u8; 16]);

impl Finishing {
    fn start(id: [u8; 16]) -> Option<Self> {
        FINISHING
            .with_borrow_mut(|f| f.insert(id))
            .then_some(Self(id))
    }
}

impl Drop for Finishing {
    fn drop(&mut self) {
        FINISHING.with_borrow_mut(|f| {
            f.remove(&self.0);
        });
    }
}

/// Uploads a stored photo or file message and sends it, holding app-core's lock only for the
/// short steps between uploads (D-0187): on a slow link a photo takes a while to upload, and
/// holding the lock meanwhile held everything else too (messages arriving, receipts, other
/// sends). A network failure leaves it waiting (Sending) for the next flush; any other gives
/// up on it (Failed).
async fn finish_unlocked(id: [u8; 16]) -> songbird_app_core::Result<()> {
    let Some(_busy) = Finishing::start(id) else {
        // Already on its way.
        return Ok(());
    };
    let r = upload_and_send(id).await;
    if let Err(e) = &r
        && !matches!(e, songbird_app_core::Error::Network)
    {
        let lock = core();
        let mut guard = lock.lock().await;
        if let Some(m) = guard.as_mut() {
            let _ = m.abandon_media(&id);
        }
    }
    r
}

async fn upload_and_send(id: [u8; 16]) -> songbird_app_core::Result<()> {
    use songbird_app_core::Error;
    loop {
        let job = {
            let lock = core();
            let mut guard = lock.lock().await;
            guard
                .as_mut()
                .ok_or(Error::Network)?
                .next_upload(&id)
                .await?
        };
        let Some(job) = job else {
            break;
        };
        // The upload itself, with the lock released.
        let object = job.upload(&AppNet).await?;
        let lock = core();
        let mut guard = lock.lock().await;
        guard
            .as_mut()
            .ok_or(Error::Network)?
            .uploaded(job, object)?;
    }
    let lock = core();
    let mut guard = lock.lock().await;
    guard
        .as_mut()
        .ok_or(Error::Network)?
        .finish_media(&id)
        .await
}

/// Photo and file messages still waiting to upload (D-0186) go, one after another, each through
/// [`finish_unlocked`]; the first network failure leaves the rest for the next flush.
fn finish_pending() {
    super::run(async move {
        let (ids, me) = {
            let lock = core();
            let guard = lock.lock().await;
            let Some(m) = guard.as_ref() else {
                return Ok(());
            };
            (
                m.store.pending_media().unwrap_or_default(),
                m.local().account,
            )
        };
        for id in ids {
            let r = finish_unlocked(id).await;
            let status = {
                let lock = core();
                let guard = lock.lock().await;
                guard
                    .as_ref()
                    .and_then(|m| m.store.message(&me, &id).ok().flatten())
                    .map(|row| row.status)
            };
            if let (Some(s), Some(status)) = (crate::store::try_store(), status) {
                set_status(s, &id, status);
            }
            if matches!(r, Err(songbird_app_core::Error::Network)) {
                break;
            }
        }
        Ok(())
    });
}

/// A message's file, downloaded (if this device hasn't it yet) with app-core's lock released
/// (D-0187), as [`finish_unlocked`] uploads.
async fn file_unlocked(
    author: [u8; 16],
    id: [u8; 16],
    idx: u32,
) -> songbird_app_core::Result<zeroize::Zeroizing<Vec<u8>>> {
    use songbird_app_core::{Error, messenger::FileAt};
    let at = {
        let lock = core();
        let mut guard = lock.lock().await;
        guard
            .as_mut()
            .ok_or(Error::Network)?
            .file_here(&author, &id, idx)?
    };
    match at {
        FileAt::Here(b) => Ok(b),
        FileAt::Fetch(pointer) => {
            let bytes = songbird_app_core::attachments::download(&AppNet, &pointer).await?;
            let lock = core();
            let mut guard = lock.lock().await;
            guard
                .as_mut()
                .ok_or(Error::Network)?
                .keep_file(&author, &id, idx, &bytes)?;
            Ok(bytes)
        }
    }
}

/// Sends one picked photo or file (and again on Retry or after a reconnect): its blurred
/// stand-in first, then app-core encrypts, uploads and sends it. Its bytes stay in [`PENDING`]
/// until it is sent.
fn send_media(s: Store, chat: ChatId, ui: MsgId, p: Pending) {
    let group = group_of(chat);
    let to = account_of(chat);
    let Pending {
        bytes,
        mut meta,
        album,
    } = p;
    super::run(async move {
        // The blurred stand-in the receiver draws at once, off the main thread.
        // By the bytes themselves (JPEG or PNG), whatever the picker called them.
        if meta.content_type.starts_with("image/") && meta.blurhash.is_empty() {
            let copy = bytes.clone();
            meta.blurhash = blocking(move || blurhash_of(&copy))
                .await
                .unwrap_or_default();
            let hash = meta.blurhash.clone();
            PENDING.with_borrow_mut(|m| {
                if let Some(p) = m.get_mut(&ui) {
                    p.meta.blurhash = hash;
                }
            });
        }
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let me = m.local().account;
        // Stored first, with no network (D-0186); then uploaded and sent without holding
        // app-core (D-0187).
        let r = match (group, to) {
            (Some(gid), _) => m.prepare_group_files_in(&gid, vec![(bytes, meta)], "", album),
            (None, Some(to)) => m.prepare_files_in(&to, vec![(bytes, meta)], "", album),
            (None, None) => Err(songbird_app_core::Error::NoSession),
        };
        drop(guard);
        let Ok(id) = r else {
            s.fail(chat, ui);
            return Err(super::problem("The file couldn't be sent."));
        };
        // From here it is this stored message, whatever the network does.
        PENDING.with_borrow_mut(|m| m.remove(&ui));
        OUTGOING.with_borrow_mut(|o| o.insert(ui, id));
        IDS.with_borrow_mut(|x| x.insert(ui, (me, id)));
        MEDIA.with_borrow_mut(|x| x.insert(ui, (me, id)));
        set_status(s, &id, Status::Sending);
        let sent = finish_unlocked(id).await;
        let status = {
            let lock = core();
            let guard = lock.lock().await;
            guard
                .as_ref()
                .and_then(|m| m.store.message(&me, &id).ok().flatten())
                .map(|row| row.status)
        };
        if let Some(status) = status {
            set_status(s, &id, status);
        }
        match sent {
            // No connection: it waits (Sending) and goes by itself once there is one.
            Ok(()) | Err(songbird_app_core::Error::Network) => Ok(()),
            Err(_) => Err(super::problem("The file couldn't be sent.")),
        }
    });
}

fn human_size(n: usize) -> String {
    let n = n as f64;
    if n >= 1_048_576.0 {
        format!("{:.1} MB", n / 1_048_576.0)
    } else {
        format!("{:.0} KB", (n / 1024.0).max(1.0))
    }
}

fn kind_of(mime: &str) -> String {
    match mime {
        "application/pdf" => "PDF".into(),
        m if m.starts_with("text/") => "Text".into(),
        m if m.starts_with("image/") => "Image".into(),
        m if m.starts_with("audio/") => "Audio".into(),
        m if m.starts_with("video/") => "Video".into(),
        m => m.rsplit('/').next().unwrap_or("File").to_uppercase(),
    }
}

/// What a stored message shows as: its text, or a real place on the map.
fn body_of(row: &MessageRow) -> Body {
    if row.content.is_empty() {
        return Body::Deleted;
    }
    if let Some((pack, emoji, _)) = songbird_app_core::packs::sticker_in(&row.content) {
        let name = if pack == songbird_app_core::packs::BUILTIN_PACK_ID {
            "Songbird friends".to_string()
        } else {
            crate::store::ext_groups::groups_state().with_untracked(|g| {
                g.packs
                    .iter()
                    .find(|p| super::packs::pack_id(p.id) == Some(pack))
                    .map_or_else(|| "a sticker pack".to_string(), |p| p.name.clone())
            })
        };
        return Body::Sticker { emoji, pack: name };
    }
    if let Some(p) = songbird_app_core::messenger::attachments_of(&row.content)
        .into_iter()
        .next()
    {
        if songbird_app_core::messenger::view_once_in(&row.content) {
            // Whether it was opened here is set after it is shown (`show_once_state`).
            return Body::ViewOnce {
                photo: !p.content_type.starts_with("video/"),
                opened: false,
            };
        }
        // A voice note (its flag, or any audio).
        if p.flags & 1 == 1 || p.content_type.starts_with("audio/") {
            return Body::Voice {
                secs: p.duration_ms.div_ceil(1000).max(1),
                played: row.status == Status::Played,
            };
        }
        if p.content_type.starts_with("video/") {
            return Body::Video {
                caption: if row.text == songbird_app_core::messenger::attachment_label(&p) {
                    String::new()
                } else {
                    row.text.clone()
                },
                secs: p.duration_ms.div_ceil(1000),
            };
        }
        let caption = if row.text == songbird_app_core::messenger::attachment_label(&p) {
            String::new()
        } else {
            row.text.clone()
        };
        return if p.content_type.starts_with("image/") {
            Body::Image {
                caption,
                alt: p.file_name,
                w: p.width.max(1),
                h: p.height.max(1),
                hd: false,
            }
        } else {
            Body::File {
                name: if p.file_name.is_empty() {
                    "File".into()
                } else {
                    p.file_name
                },
                size: human_size(usize::try_from(p.size).unwrap_or(0)),
                kind: kind_of(&p.content_type),
            }
        };
    }
    if let Some(p) = poll_in(&row.content) {
        return Body::Poll {
            question: p.question,
            options: p.options.into_iter().map(|o| (o, 0)).collect(),
            mine: Vec::new(),
            multiple: p.multiple_choice,
            closed: false,
        };
    }
    if let Some((lat, lon, name)) = songbird_app_core::messenger::location_of(&row.content) {
        let label = if name.is_empty() {
            format!("{lat:.5}, {lon:.5}")
        } else {
            name
        };
        return Body::Location {
            label,
            live: false,
            at: Some((lat, lon)),
        };
    }
    Body::Text(row.text.clone())
}

fn show_all(s: Store, m: &Core) {
    let me = m.local().account;
    for c in m.store.chats().unwrap_or_default() {
        let chat = if c.group {
            let title = m.group_title(&c.id).unwrap_or_default();
            let chat = ensure_group(s, c.id, &title);
            apply_kind(s, chat, c.id, &title, m.group_kind(&c.id).ok(), None);
            load_group_admin(s, m, chat, &c.id);
            chat
        } else {
            ensure_chat(s, c.id, None)
        };
        for row in m.store.messages(&c.id, None, 200).unwrap_or_default() {
            show(s, &me, &row, false);
            if let Some(msg) = ui_of(&row.author, &row.id) {
                for (reactor, emoji) in m.store.reactions(&row.author, &row.id).unwrap_or_default()
                {
                    let by = (reactor != me).then(|| ui_id(&reactor));
                    apply_reaction(s, msg, by, &emoji);
                }
            }
            if poll_in(&row.content).is_some() {
                show_tally(s, m, &row.author, &row.id);
            }
            show_once_state(s, m, &row);
        }
        for (author, id, _) in m.pins(&c.id).unwrap_or_default() {
            if let Some(msg) = ui_of(&author, &id) {
                edit_shown(s, msg, |x| x.pinned = true);
            }
        }
        let timer = timer_choice(m.timer(&c.id).unwrap_or(0));
        let request = !c.group && m.is_request(&c.id).unwrap_or(false);
        s.edit_chat(chat, |x| {
            x.unread = c.unread;
            x.disappearing = timer;
            x.request = request;
        });
    }
    apply_stars(s);
}

/// Handles one delivered envelope: decrypt, store, show. Answers whether the
/// caller may acknowledge it (everything was stored).
pub async fn receive(envelope: &[u8]) -> bool {
    let lock = core();
    let mut guard = lock.lock().await;
    let Some(m) = guard.as_mut() else {
        return false;
    };
    let me = m.local().account;
    show_notices(m);
    match m.receive(envelope).await {
        Ok(Received::Message(row)) => {
            // The author's profile, in a group as in a direct chat (a group's chat is the group).
            let fresh = row.author != me && !PROFILED.with_borrow(|p| p.contains(&row.author));
            let key = m.store.profile_key(&row.author).ok().flatten();
            let save = row.author != me
                && !songbird_app_core::messenger::view_once_in(&row.content)
                && songbird_app_core::messenger::attachments_of(&row.content)
                    .first()
                    .is_some_and(|p| {
                        p.content_type.starts_with("image/") || p.content_type.starts_with("video/")
                    });
            if let Some(s) = crate::store::try_store() {
                show(s, &me, &row, row.author != me);
                mark_request(s, m, &row.chat);
                if poll_in(&row.content).is_some() {
                    show_tally(s, m, &row.author, &row.id);
                }
            }
            drop(guard);
            // "Save to photos" (D-0174): received photos and videos, saved as they arrive.
            if save
                && crate::store::try_store()
                    .is_some_and(|s| s.settings.with_untracked(|x| x.save_to_photos))
                && let Some(msg) = ui_of(&row.author, &row.id)
            {
                save_to_library(msg, true);
            }
            match (fresh, key) {
                (true, Some(key)) => refresh_profile(row.author, *key).await,
                (true, None) => {
                    log::info!("a message from someone whose profile key this device lacks")
                }
                _ => {}
            }
            true
        }
        Ok(Received::Status { id, status }) => {
            if let Some(s) = crate::store::try_store() {
                set_status(s, &id, status);
            }
            true
        }
        Ok(Received::Reaction {
            author,
            id,
            reactor,
            emoji,
        }) => {
            if let (Some(s), Some(msg)) = (crate::store::try_store(), ui_of(&author, &id)) {
                let by = (reactor != me).then(|| ui_id(&reactor));
                apply_reaction(s, msg, by, &emoji);
            }
            true
        }
        Ok(Received::Edited { author, id, text }) => {
            if let (Some(s), Some(msg)) = (crate::store::try_store(), ui_of(&author, &id)) {
                edit_shown(s, msg, |m| {
                    m.body = Body::Text(text.clone());
                    m.edited = true;
                });
            }
            true
        }
        Ok(Received::Deleted { author, id }) => {
            if let (Some(s), Some(msg)) = (crate::store::try_store(), ui_of(&author, &id)) {
                edit_shown(s, msg, |m| {
                    m.body = Body::Deleted;
                    m.reactions.clear();
                });
            }
            true
        }
        Ok(Received::Typing { account, started }) => {
            // Shown only with Typing indicators on (off: neither sent nor shown).
            if let Some(s) = crate::store::try_store()
                && s.settings.with_untracked(|x| x.typing_indicators)
            {
                let chat = ui_id(&account);
                if owns(chat) {
                    s.edit_chat(chat, |c| c.typing = started.then(|| "typing…".to_string()));
                    if started {
                        // Apps stop showing it 15 s after the last "started" (§5.7).
                        set_timeout(std::time::Duration::from_secs(15), move || {
                            s.edit_chat(chat, |c| c.typing = None);
                        });
                    }
                }
            }
            true
        }
        Ok(Received::ProfileChanged { account, .. }) => {
            let key = m.store.profile_key(&account).ok().flatten();
            drop(guard);
            if let Some(key) = key {
                refresh_profile(account, *key).await;
            }
            true
        }
        Ok(Received::Joined { group }) => {
            let title = m.group_title(&group).unwrap_or_default();
            let kind = m.group_kind(&group).ok();
            let community = match kind {
                Some((false, true, _)) => m.community_groups(&group).await.ok().flatten(),
                _ => None,
            };
            if let Some(s) = crate::store::try_store() {
                let chat = ensure_group(s, group, &title);
                apply_kind(s, chat, group, &title, kind, community.as_deref());
                load_group_admin(s, m, chat, &group);
                s.push_message(chat, None, Body::System("You were added".into()));
                super::group_sync::mark(s, &group, true);
            }
            true
        }
        Ok(Received::GroupUpdated { group, title }) => {
            // A commit: a call in the group moves to the new epoch's keys.
            super::calls::group_changed(m, &group);
            let devices = m.group_devices(&group).map(|d| d.len()).unwrap_or(0);
            if let Some(s) = crate::store::try_store() {
                let chat = ensure_group(s, group, &title);
                // Roles, policy and description may have changed with it.
                load_group_admin(s, m, chat, &group);
                if let Some(ChatKind::Channel { admin, .. }) = s.chat(chat).map(|c| c.kind) {
                    let followers = u32::try_from(devices).unwrap_or(u32::MAX);
                    s.edit_chat(chat, |c| c.kind = ChatKind::Channel { followers, admin });
                }
            }
            true
        }
        Ok(Received::RemovedFromGroup { group }) => {
            super::calls::group_left(&group);
            if let Some(s) = crate::store::try_store() {
                let chat = ui_id(&group);
                super::group_sync::mark(s, &group, false);
                s.push_message(chat, None, Body::System("You were removed".into()));
                s.edit_chat(chat, |c| c.members.retain(|x| x.contact.is_some()));
            }
            true
        }
        Ok(Received::GroupRulesBroken { group }) => {
            if let Some(s) = crate::store::try_store() {
                s.push_message(
                    ui_id(&group),
                    None,
                    Body::System(
                        "Someone made a change this group's rules don't allow, so this device stopped following the group. Ask an admin to add you again."
                            .into(),
                    ),
                );
            }
            true
        }
        Ok(Received::Presence { account, presence }) => {
            drop(guard);
            super::presence::received(account, &presence);
            true
        }
        Ok(Received::TimerChanged { chat, by, secs }) => {
            if let Some(s) = crate::store::try_store() {
                let ui_chat = chat_ui(&chat);
                let t = timer_choice(secs);
                s.edit_chat(ui_chat, |c| c.disappearing = t);
                let who = if by == me {
                    "You".to_string()
                } else {
                    s.contact_name(Some(ui_id(&by)))
                };
                let line = match t {
                    Some(t) => format!(
                        "{who} turned on disappearing messages. New messages will disappear after {}.",
                        t.label()
                    ),
                    None => format!("{who} turned off disappearing messages."),
                };
                s.push_message(ui_chat, None, Body::System(line));
            }
            true
        }
        Ok(Received::Pinned {
            author,
            id,
            until_ms,
            ..
        }) => {
            if let (Some(s), Some(msg)) = (crate::store::try_store(), ui_of(&author, &id)) {
                edit_shown(s, msg, |x| x.pinned = until_ms > 0);
            }
            true
        }
        Ok(Received::PollChanged { author, id }) => {
            if let Some(s) = crate::store::try_store() {
                show_tally(s, m, &author, &id);
            }
            true
        }
        Ok(Received::Call {
            account,
            group,
            call,
            signal,
        }) => {
            super::calls::signal(m, account, group, call, signal).await;
            true
        }
        Ok(Received::RequestAnswered { account, accepted }) => {
            // Another of the user's devices answered a message request.
            if let Some(s) = crate::store::try_store() {
                let chat = ui_id(&account);
                if accepted {
                    s.edit_chat(chat, |c| c.request = false);
                } else {
                    s.chats.update(|cs| cs.retain(|c| c.id != chat));
                    s.messages.update(|x| {
                        x.remove(&chat);
                    });
                }
            }
            true
        }
        Ok(_) => true,
        // A store failure: leave it on the server, it comes again. Development builds say which
        // kind of failure (no content, ids or keys: invariant 6), so a stuck envelope is found.
        Err(e) => {
            log::warn!("an envelope wasn't stored ({})", error_kind(&e));
            false
        }
    }
}

/// The name of an app-core error's kind, without the data some variants carry.
fn error_kind(e: &songbird_app_core::Error) -> String {
    let s = format!("{e:?}");
    s.split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or("Error")
        .to_string()
}

/// Shows a real 1:1 chat as a message request while the user hasn't written to its account or
/// accepted it (app-core decides, PROTOCOL §5.10). Groups are never requests.
fn mark_request(s: Store, m: &Core, account: &[u8; 16]) {
    if GROUPS.with_borrow(|g| g.values().any(|x| x == account)) {
        return;
    }
    let request = m.is_request(account).unwrap_or(false);
    let chat = ui_id(account);
    if s.chat(chat).is_some_and(|c| c.request != request) {
        s.edit_chat(chat, |c| c.request = request);
    }
}

/// Whether a real chat is a message request: it gets no read receipts until it is accepted.
fn is_request(chat: ChatId) -> bool {
    crate::store::try_store()
        .and_then(|s| s.chat(chat))
        .is_some_and(|c| c.request)
}

/// Accepts a real message request: the requester gets the user's profile key and may write as
/// a contact; the user's other devices are told; what was read is now said to be read.
pub fn accept_request(chat: ChatId) {
    let Some(account) = account_of(chat) else {
        return;
    };
    super::run(async move {
        {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            m.accept_request(&account).await.map_err(|_| {
                super::problem("The request was accepted here, but they couldn't be told yet.")
            })?;
        }
        mark_read(chat);
        Ok(())
    });
}

/// Deletes a real chat from this device's store too, so it doesn't come back at the next start.
/// A message request's deletion reaches the user's other devices (PROTOCOL §5.10); nothing
/// reaches the other person.
pub fn delete_chat(chat: ChatId, request: bool) {
    let Some(id) = core_chat(chat) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let done = if request {
            m.delete_request(&id).await
        } else {
            m.delete_chat(&id)
        };
        done.map_err(|_| super::problem("The chat couldn't be deleted from this device."))
    });
}

/// Clears a real chat's messages from this device's store too (the chat stays).
pub fn clear_chat(chat: ChatId) {
    let Some(id) = core_chat(chat) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.clear_chat(&id)
            .map_err(|_| super::problem("The chat couldn't be cleared on this device."))
    });
}

/// Reports a real message request, then blocks its sender and deletes it, in that order (the
/// report needs the messages the deletion removes).
pub fn report_request(s: Store, chat: ChatId) {
    let Some(account) = account_of(chat) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let reported = m.report(&account, 5, 5).await;
        let key = super::profile::rotate();
        let blocked = m.block(&account, &key).await;
        if blocked.is_ok() {
            let _ = m.delete_request(&account).await;
        }
        drop(guard);
        if blocked.is_ok() {
            super::profile::publish(s);
        }
        let said = match (reported, blocked) {
            (Ok(0), Ok(())) => Ok("Blocked. There was nothing from them to report."),
            (Ok(_), Ok(())) => Ok("Reported and blocked"),
            (Err(_), _) => Err("The report couldn't be sent. Try again."),
            (_, Err(_)) => Err("The block couldn't be saved. Try again."),
        };
        crate::ui::toast(match said {
            Ok(t) | Err(t) => t,
        });
        said.map(drop).map_err(super::problem)
    });
}

fn set_status(s: Store, core_id: &[u8; 16], status: Status) {
    let ui = OUTGOING
        .with_borrow(|o| o.iter().find(|(_, v)| *v == core_id).map(|(k, _)| *k))
        .unwrap_or_else(|| ui_id(core_id));
    // 1:1 chats and groups (a group's photo or message ticks too: only 1:1 chats were looked
    // in, so a group message's tick never moved).
    let mut chats: Vec<ChatId> = ACCOUNTS.with_borrow(|a| a.keys().copied().collect());
    chats.extend(GROUPS.with_borrow(|g| g.keys().copied().collect::<Vec<_>>()));
    for chat in chats {
        if s.message(chat, ui).is_some() {
            if status == Status::Failed {
                s.fail(chat, ui);
            } else {
                s.advance(chat, ui, tick(status));
            }
        }
    }
}

/// Sends what the user wrote in a real chat (`ui_id` is the message the UI
/// already shows as Sending).
pub fn send(s: Store, chat: ChatId, ui_msg: MsgId, body: &Body) {
    // A reply names the message it answers, so the other side shows the quote too (D-0183).
    let quoted = quoted_of(s, chat, ui_msg);
    if let Body::Poll {
        question,
        options,
        multiple,
        ..
    } = body
    {
        let Some(target) = core_chat(chat) else {
            return;
        };
        let (question, multiple) = (question.clone(), *multiple);
        let options: Vec<String> = options.iter().map(|o| o.0.clone()).collect();
        super::run(async move {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            let me = m.local().account;
            match m.send_poll(&target, &question, &options, multiple).await {
                Ok(id) => {
                    let status = m
                        .store
                        .message(&me, &id)
                        .ok()
                        .flatten()
                        .map_or(Status::Sent, |r| r.status);
                    drop(guard);
                    OUTGOING.with_borrow_mut(|o| o.insert(ui_msg, id));
                    IDS.with_borrow_mut(|x| x.insert(ui_msg, (me, id)));
                    set_status(s, &id, status);
                    Ok(())
                }
                Err(_) => {
                    drop(guard);
                    s.fail(chat, ui_msg);
                    Err(super::problem("The poll couldn't be sent."))
                }
            }
        });
        return;
    }
    if let Some(gid) = group_of(chat) {
        let text = match body {
            Body::Text(t) => t.clone(),
            Body::Link { text, .. } => text.clone(),
            _ => {
                s.fail(chat, ui_msg);
                toast("Only text can be sent in groups for now.");
                return;
            }
        };
        super::run(async move {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            let me = m.local().account;
            let sent = match &quoted {
                Some((target, words)) => m.send_reply(&gid, &text, *target, words).await,
                None => m.send_group_text(&gid, &text).await,
            };
            match sent {
                Ok(id) => {
                    // Sent, or waiting in the group outbox with its id (D-0187): it goes by
                    // itself once there is a connection, never as a second message.
                    let status = m
                        .store
                        .message(&me, &id)
                        .ok()
                        .flatten()
                        .map_or(Status::Sending, |r| r.status);
                    drop(guard);
                    OUTGOING.with_borrow_mut(|o| o.insert(ui_msg, id));
                    IDS.with_borrow_mut(|x| x.insert(ui_msg, (me, id)));
                    set_status(s, &id, status);
                    Ok(())
                }
                Err(_) => {
                    drop(guard);
                    s.fail(chat, ui_msg);
                    Err(super::problem("The message couldn't be sent to the group."))
                }
            }
        });
        return;
    }
    let Some(to) = account_of(chat) else { return };
    if let Body::Location {
        label,
        at: Some((lat, lon)),
        ..
    } = body
    {
        let (lat, lon, label) = (*lat, *lon, label.clone());
        super::run(async move {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            let r = m.send_location(&to, lat, lon, &label).await;
            let st = r.as_ref().ok().and_then(|id| {
                m.store
                    .message(&m.local().account, id)
                    .ok()
                    .flatten()
                    .map(|row| (*id, row.status))
            });
            drop(guard);
            match st {
                Some((id, status)) => {
                    OUTGOING.with_borrow_mut(|o| o.insert(ui_msg, id));
                    IDS.with_borrow_mut(|m| m.insert(ui_msg, (me_account(), id)));
                    set_status(s, &id, status);
                    Ok(())
                }
                None => {
                    s.fail(chat, ui_msg);
                    Err(super::problem("The location couldn't be sent."))
                }
            }
        });
        return;
    }
    let text = match body {
        Body::Text(t) => t.clone(),
        Body::Link { text, .. } => text.clone(),
        // Attachments, polls and the rest come with A2's later milestones.
        _ => {
            s.fail(chat, ui_msg);
            toast("This kind of message can't be sent in this chat yet.");
            return;
        }
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let sent = match &quoted {
            Some((target, words)) => m.send_reply(&to, &text, *target, words).await,
            None => m.send_text(&to, &text).await,
        };
        match sent {
            Ok(id) => {
                OUTGOING.with_borrow_mut(|o| o.insert(ui_msg, id));
                IDS.with_borrow_mut(|m| m.insert(ui_msg, (me_account(), id)));
                let status = m
                    .store
                    .message(&m.local().account, &id)
                    .ok()
                    .flatten()
                    .map_or(Status::Sending, |r| r.status);
                drop(guard);
                set_status(s, &id, status);
                Ok(())
            }
            Err(e) => {
                drop(guard);
                s.fail(chat, ui_msg);
                Err(super::problem(match e {
                    songbird_app_core::Error::IdentityChanged => {
                        s.set_key_changed(chat, true);
                        "This person's safety number changed. Open it from their profile to continue."
                    }
                    songbird_app_core::Error::Network => {
                        resend_later(chat, ui_msg);
                        "Can't reach the server. The message will be sent when you're back online."
                    }
                    _ => "The message couldn't be sent.",
                }))
            }
        }
    });
}

/// A quoted message as app-core names it (author account, message ID), and its words.
type Quoted = (([u8; 16], [u8; 16]), String);

/// The message `ui_msg` replies to, as app-core knows it, and its words for the quote.
fn quoted_of(s: Store, chat: ChatId, ui_msg: MsgId) -> Option<Quoted> {
    let target = s.message(chat, ui_msg)?.reply_to?;
    let ids = IDS.with_borrow(|m| m.get(&target).copied())?;
    let words = match s.message(chat, target).map(|m| m.body) {
        Some(Body::Text(t)) => t,
        Some(Body::Link { text, .. }) => text,
        _ => String::new(),
    };
    Some((ids, words.chars().take(200).collect()))
}

/// Sends a failed message again: the failed copy app-core kept (if any) goes, and the same
/// bubble is sent anew, its ticks following the new send.
pub fn retry(s: Store, chat: ChatId, ui_msg: MsgId, body: &Body) {
    // A photo or file that failed before a restart: its bytes are in the store.
    let stored = matches!(
        body,
        Body::Image { .. } | Body::Video { .. } | Body::File { .. }
    ) && !PENDING.with_borrow(|m| m.contains_key(&ui_msg));
    if let Some((author, id)) = MEDIA
        .with_borrow(|m| m.get(&ui_msg).copied())
        .filter(|_| stored)
    {
        retry_stored(s, chat, ui_msg, author, id);
        return;
    }
    let old = OUTGOING.with_borrow_mut(|o| o.remove(&ui_msg));
    IDS.with_borrow_mut(|x| x.remove(&ui_msg));
    if let Some(id) = old {
        super::run(async move {
            let lock = core();
            let mut guard = lock.lock().await;
            if let Some(m) = guard.as_mut() {
                let me = m.local().account;
                let _ = m.delete_for_me(&me, &id);
            }
            Ok(())
        });
    }
    // A photo or file: its own bytes again, with its album place.
    if let Some(p) = PENDING.with_borrow(|m| m.get(&ui_msg).cloned()) {
        send_media(s, chat, ui_msg, p);
        return;
    }
    send(s, chat, ui_msg, body);
}

/// Deletes messages of a real chat from this device's store too, so they don't come back at
/// the next start. Nobody else is told.
pub fn delete_for_me(ids: &[MsgId]) {
    let keys: Vec<([u8; 16], [u8; 16])> =
        IDS.with_borrow(|x| ids.iter().filter_map(|id| x.get(id).copied()).collect());
    if keys.is_empty() {
        return;
    }
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        for (author, id) in keys {
            m.delete_for_me(&author, &id)
                .map_err(|_| super::problem("A message couldn't be deleted from this device."))?;
        }
        Ok(())
    });
}

pub(super) fn me_account() -> [u8; 16] {
    live()
        .with_untracked(|l| l.account.as_deref().and_then(hex16))
        .unwrap_or([0; 16])
}

/// Keeps a real chat's starred messages in its encrypted record `c/<chat>/stars` (D-0184), so
/// stars survive a restart and follow the user to their other devices.
pub fn save_stars(s: Store, chat: ChatId) {
    if !owns(chat) {
        return;
    }
    let starred: Vec<MsgId> = s.messages.with_untracked(|m| {
        m.get(&chat)
            .map(|v| v.iter().filter(|x| x.starred).map(|x| x.id).collect())
            .unwrap_or_default()
    });
    let mut keys: Vec<String> = IDS.with_borrow(|x| {
        starred
            .iter()
            .filter_map(|id| x.get(id))
            .map(|(a, i)| format!("{}:{}", wire::hex(a), wire::hex(i)))
            .collect()
    });
    keys.sort();
    let value = (!keys.is_empty()).then(|| serde_json::to_string(&keys).unwrap_or_default());
    super::records::put(s, &crate::store::chat_key(chat, "stars"), value);
}

/// Marks the starred messages the records name (at start, and after a sync).
pub fn apply_stars(s: Store) {
    let starred: Vec<MsgId> = super::records::under("c/")
        .into_iter()
        .filter(|(k, _)| k.ends_with("/stars"))
        .flat_map(|(_, v)| serde_json::from_str::<Vec<String>>(&v).unwrap_or_default())
        .filter_map(|k| {
            let (a, i) = k.split_once(':')?;
            ui_of(&hex16(a)?, &hex16(i)?)
        })
        .collect();
    let differs = s.messages.with_untracked(|m| {
        m.iter()
            .filter(|(chat, _)| owns(**chat))
            .flat_map(|(_, v)| v.iter())
            .any(|x| x.starred != starred.contains(&x.id))
    });
    if !differs {
        return;
    }
    // What the records say, for every real chat (a star taken off elsewhere goes here too).
    s.messages.update(|m| {
        for (chat, v) in m.iter_mut() {
            if owns(*chat) {
                for x in v.iter_mut() {
                    x.starred = starred.contains(&x.id);
                }
            }
        }
    });
}

/// The UI message for (author, app-core ID), if shown.
fn ui_of(author: &[u8; 16], id: &[u8; 16]) -> Option<MsgId> {
    IDS.with_borrow(|m| {
        m.iter()
            .find(|(_, v)| v.0 == *author && v.1 == *id)
            .map(|(k, _)| *k)
    })
}

/// Marks a real chat read here and, when "Read receipts" is on, tells the
/// authors (Settings → Privacy; off sends nothing, as Signal and WhatsApp do).
pub fn mark_read(chat: ChatId) {
    let Some(account) = account_of(chat) else {
        return;
    };
    // A message request is never told it was read until it is accepted (PROTOCOL §5.10).
    let send = !is_request(chat)
        && crate::store::try_store().is_none_or(|s| s.settings.with_untracked(|x| x.read_receipts));
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        if let Some(m) = guard.as_mut() {
            if send {
                let _ = m.mark_read(&account).await;
            } else {
                let me = m.local().account;
                let _ = m.store.mark_read(&account, &me);
            }
        }
        Ok(())
    });
}

/// Blocks (or unblocks) a real contact. Blocking tells the server, rotates
/// the profile key (republished, and shared with every other contact by
/// app-core) so the blocked account's old access key stops working, and
/// drops anything it still sends (PROTOCOL §5.11).
pub fn block(s: Store, contact: ContactId, blocked: bool) {
    let Some(account) = account_of(contact) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        if blocked {
            let key = super::profile::rotate();
            m.block(&account, &key)
                .await
                .map_err(|_| super::problem("The block couldn't be saved. Try again."))?;
            drop(guard);
            super::profile::publish(s);
        } else {
            m.unblock(&account).await.map_err(|e| {
                super::problem(match e {
                    songbird_app_core::Error::Server(403) => "Only your main phone can unblock.",
                    _ => "The unblock couldn't be saved. Try again.",
                })
            })?;
        }
        Ok(())
    });
}

/// Reports a real chat: its newest five messages from others, each with the proof the
/// server checks (PROTOCOL §5.14). Nothing else about the chat leaves. Says how it went.
pub fn report(chat: ChatId) {
    let (account, group) = (account_of(chat), group_of(chat));
    if account.is_none() && group.is_none() {
        return;
    }
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        // A group's or channel's: the newest five other members' messages, each against its
        // own sender (§5.14).
        let sent = match (account, group) {
            (Some(a), _) => m.report(&a, 5, 5).await,
            (None, Some(g)) => m.report_group(&g, 5, 5).await,
            (None, None) => Ok(0),
        };
        let n = sent.map_err(|_| {
            crate::ui::toast("The report couldn't be sent. Try again.");
            super::problem("The report couldn't be sent. Try again.")
        })?;
        drop(guard);
        crate::ui::toast(if n == 0 {
            "There's nothing from them to report yet.".to_string()
        } else {
            format!(
                "Reported {n} message{}. Thank you.",
                if n == 1 { "" } else { "s" }
            )
        });
        Ok(())
    });
}

thread_local! {
    /// The last typing state sent per chat and when (ms).
    static TYPING: RefCell<HashMap<ChatId, (bool, f64)>> = RefCell::new(HashMap::new());
}

/// Tells a real chat the user is (or stopped) typing: "started" at most
/// every 10 s, "stopped" once. Only with Typing indicators on.
pub fn typing(chat: ChatId, started: bool) {
    let Some(account) = account_of(chat) else {
        return;
    };
    let now = nsh_core::time::unix_ms();
    let due = TYPING.with_borrow_mut(|t| {
        let due = match t.get(&chat) {
            Some((was, at)) => *was != started || (started && now - at > 10_000.0),
            None => started,
        };
        if due {
            t.insert(chat, (started, now));
        }
        due
    });
    if !due {
        return;
    }
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        if let Some(m) = guard.as_mut() {
            let _ = m.typing(&account, started).await;
        }
        Ok(())
    });
}

fn target(chat: ChatId, msg: MsgId) -> Option<([u8; 16], [u8; 16], [u8; 16])> {
    let peer = account_of(chat)?;
    let (author, id) = IDS.with_borrow(|m| m.get(&msg).copied())?;
    Some((peer, author, id))
}

/// Reacts in a real chat (empty: the user's reaction removed).
pub fn react(chat: ChatId, msg: MsgId, emoji: String) {
    let Some((peer, author, id)) = target(chat, msg) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.react(&peer, &author, &id, &emoji)
            .await
            .map_err(|_| super::problem("The reaction couldn't be sent."))
    });
}

/// Edits the user's own message in a real chat.
pub fn edit(chat: ChatId, msg: MsgId, text: String) {
    let Some((peer, _, id)) = target(chat, msg) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.edit(&peer, &id, &text)
            .await
            .map_err(|_| super::problem("The edit couldn't be sent."))
    });
}

/// Deletes the user's own message for everyone in a real chat.
pub fn delete_for_everyone(chat: ChatId, msg: MsgId) {
    let Some((peer, _, id)) = target(chat, msg) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.delete_for_everyone(&peer, &id)
            .await
            .map_err(|_| super::problem("The message couldn't be deleted for everyone."))
    });
}

fn apply_reaction(s: Store, msg: MsgId, by: Option<ContactId>, emoji: &str) {
    edit_shown(s, msg, |m| {
        for r in &mut m.reactions {
            r.by.retain(|b| *b != by);
        }
        m.reactions.retain(|r| !r.by.is_empty());
        if !emoji.is_empty() {
            match m.reactions.iter_mut().find(|r| r.emoji == emoji) {
                Some(r) => r.by.push(by),
                None => m.reactions.push(crate::store::Reaction {
                    emoji: emoji.to_owned(),
                    by: vec![by],
                }),
            }
        }
    });
}

fn edit_shown(s: Store, msg: MsgId, f: impl Fn(&mut crate::store::Message)) {
    s.messages.update(|all| {
        for v in all.values_mut() {
            if let Some(m) = v.iter_mut().find(|x| x.id == msg) {
                f(m);
                return;
            }
        }
    });
}

/// The UI chat of a real chat ID (an account or a group).
fn chat_ui(id: &[u8; 16]) -> ChatId {
    ui_id(id)
}

/// The app-core chat ID of a real UI chat: its group, else its account.
pub fn core_chat(chat: ChatId) -> Option<[u8; 16]> {
    group_of(chat).or_else(|| account_of(chat))
}

/// The poll a message holds, if any.
fn poll_in(content: &[u8]) -> Option<songbird_content::schema::PollCreate> {
    songbird_app_core::messenger::poll_in(content)
}

/// Shows a poll's tally as app-core counts it.
fn show_tally(s: Store, m: &Core, author: &[u8; 16], id: &[u8; 16]) {
    let Some(msg) = ui_of(author, id) else { return };
    let Ok((counts, mine, closed)) = m.poll_tally(author, id) else {
        return;
    };
    edit_shown(s, msg, |x| {
        if let Body::Poll {
            options,
            mine: shown,
            closed: c,
            ..
        } = &mut x.body
        {
            for (o, n) in options.iter_mut().zip(&counts) {
                o.1 = *n;
            }
            *shown = mine
                .iter()
                .filter_map(|o| usize::try_from(*o).ok())
                .collect();
            *c = closed;
        }
    });
}

/// Votes in a real chat's poll (pressing an option again takes it back).
pub fn vote(s: Store, chat: ChatId, msg: MsgId, option: usize) {
    let (Some(target), Some((author, id))) =
        (core_chat(chat), IDS.with_borrow(|x| x.get(&msg).copied()))
    else {
        return;
    };
    let (mine, multiple) = s
        .message(chat, msg)
        .and_then(|m| match m.body {
            Body::Poll { mine, multiple, .. } => Some((mine, multiple)),
            _ => None,
        })
        .unwrap_or_default();
    let next: Vec<u32> = Store::after_press(&mine, option, multiple)
        .into_iter()
        .filter_map(|o| u32::try_from(o).ok())
        .collect();
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let r = m.vote(&target, &author, &id, &next).await;
        show_tally(s, m, &author, &id);
        r.map_err(|_| super::problem("Your vote couldn't be sent. The poll may be closed."))
    });
}

/// Closes the user's own poll in a real chat.
pub fn close_poll(s: Store, chat: ChatId, msg: MsgId) {
    let (Some(target), Some((author, id))) =
        (core_chat(chat), IDS.with_borrow(|x| x.get(&msg).copied()))
    else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let r = m.close_poll(&target, &id).await;
        show_tally(s, m, &author, &id);
        r.map_err(|_| super::problem("The poll couldn't be closed."))
    });
}

/// How long a pin lasts: 7 days (the protocol offers 24 hours, 7 days or 30 days).
const PIN_SECS: u32 = 604_800;

/// Pins (or unpins) a message for everyone in a real chat.
pub fn pin(s: Store, chat: ChatId, msg: MsgId, on: bool) {
    let (Some(target), Some((author, id))) =
        (core_chat(chat), IDS.with_borrow(|x| x.get(&msg).copied()))
    else {
        toast("This message can't be pinned yet.");
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.pin(&target, &author, &id, PIN_SECS, !on)
            .await
            .map_err(|_| super::problem("The pin couldn't be sent."))?;
        drop(guard);
        edit_shown(s, msg, |x| x.pinned = on);
        Ok(())
    });
}

/// A disappearing timer in seconds, from the UI's choice.
pub fn timer_secs(t: Option<crate::store::Disappear>) -> u32 {
    match t {
        None => 0,
        Some(crate::store::Disappear::Day) => 86_400,
        Some(crate::store::Disappear::Week) => 604_800,
        Some(crate::store::Disappear::FourWeeks) => 2_419_200,
    }
}

/// The UI's choice for a timer in seconds (the nearest it offers, rounding down).
fn timer_choice(secs: u32) -> Option<crate::store::Disappear> {
    match secs {
        0 => None,
        s if s >= 2_419_200 => Some(crate::store::Disappear::FourWeeks),
        s if s >= 604_800 => Some(crate::store::Disappear::Week),
        _ => Some(crate::store::Disappear::Day),
    }
}

/// Sets a real chat's disappearing timer for everyone in it.
pub fn set_timer(chat: ChatId, t: Option<crate::store::Disappear>) {
    let Some(target) = core_chat(chat) else {
        return;
    };
    let secs = timer_secs(t);
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.set_timer(&target, secs)
            .await
            .map_err(|_| super::problem("The timer couldn't be changed."))
    });
}

/// Deletes the messages whose time is up, here and from the screen; every 15 seconds while
/// app-core is open.
fn sweep_expired() {
    super::run(async move {
        let (gone, retried) = {
            let lock = core();
            let mut guard = lock.lock().await;
            let Some(m) = guard.as_mut() else {
                return Ok(());
            };
            // Messages a budget or a busy server held back go out again (they wait in the
            // outbox, in order).
            // The 1:1 and group outboxes go here; photo and file messages still to upload
            // (D-0186) go after, without holding app-core while they upload (D-0187).
            let mut waiting: Vec<[u8; 16]> = m
                .store
                .outbox()
                .unwrap_or_default()
                .into_iter()
                .map(|(_, _, id, _)| id)
                .collect();
            waiting.extend(
                m.store
                    .group_outbox()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| e.message),
            );
            if !waiting.is_empty()
                && let Err(e) = m.flush_queued().await
                && crate::PREVIEW_BUILD
            {
                eprintln!("songbird: waiting messages didn't go ({})", error_kind(&e));
            }
            if !m.store.pending_media().unwrap_or_default().is_empty() {
                finish_pending();
            }
            let me = m.local().account;
            let retried: Vec<([u8; 16], Status)> = waiting
                .into_iter()
                .filter_map(|id| Some((id, m.store.message(&me, &id).ok().flatten()?.status)))
                .collect();
            (m.expire_messages().unwrap_or_default(), retried)
        };
        if let Some(s) = crate::store::try_store() {
            for (id, status) in retried {
                set_status(s, &id, status);
            }
        }
        if let Some(s) = crate::store::try_store() {
            for (chat, author, id) in gone {
                if let Some(msg) = ui_of(&author, &id) {
                    let ui_chat = chat_ui(&chat);
                    s.messages.update(|all| {
                        if let Some(v) = all.get_mut(&ui_chat) {
                            v.retain(|m| m.id != msg);
                        }
                    });
                    IDS.with_borrow_mut(|x| x.remove(&msg));
                    MEDIA.with_borrow_mut(|x| x.remove(&msg));
                }
            }
        }
        Ok(())
    });
}

/// Opens a real contact's safety number: fetched from both accounts' identity keys, then shown.
pub fn open_safety(contact: ContactId) {
    let Some(account) = account_of(contact) else {
        return;
    };
    super::run(async move {
        let got = {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            m.safety(&account).await
        };
        match got {
            Ok((number, verified)) => {
                if let Some(s) = crate::store::try_store() {
                    s.contacts.update(|cs| {
                        if let Some(c) = cs.iter_mut().find(|c| c.id == contact) {
                            c.safety_number = number.digits.clone();
                            c.verified = verified;
                        }
                    });
                }
                crate::features::devices::push_safety(contact);
                Ok(())
            }
            Err(songbird_app_core::Error::IdentityChanged) => {
                if let Some(s) = crate::store::try_store() {
                    s.set_key_changed(contact, true);
                }
                crate::features::devices::push_safety(contact);
                Ok(())
            }
            Err(_) => Err(super::problem("The safety number couldn't be loaded.")),
        }
    });
}

/// Keeps whether the user verified a real contact.
pub fn set_verified(contact: ContactId, verified: bool) {
    let Some(account) = account_of(contact) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let guard = lock.lock().await;
        if let Some(m) = guard.as_ref() {
            let _ = m.set_verified(&account, verified);
        }
        Ok(())
    });
}

/// Accepts a real contact's new identity key (after it changed): their new safety number
/// shows, unverified, and messages to them work again.
pub fn accept_identity(contact: ContactId) {
    let Some(account) = account_of(contact) else {
        return;
    };
    super::run(async move {
        let got = {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            match m.accept_identity_change(&account).await {
                Ok(()) => m.safety(&account).await,
                Err(e) => Err(e),
            }
        };
        let (number, _) =
            got.map_err(|_| super::problem("The new safety number couldn't be accepted."))?;
        if let Some(s) = crate::store::try_store() {
            s.contacts.update(|cs| {
                if let Some(c) = cs.iter_mut().find(|c| c.id == contact) {
                    c.safety_number = number.digits.clone();
                    c.verified = false;
                    c.key_changed = false;
                }
            });
        }
        crate::nav::pop();
        crate::features::devices::push_safety(contact);
        toast("New safety number accepted. Compare it to verify them again.");
        Ok(())
    });
}

/// Reads a real group's change log (D-0156) into "Member changes", newest first.
pub fn load_member_changes(chat: ChatId) {
    let Some(gid) = group_of(chat) else { return };
    super::run(async move {
        let (log, me) = {
            let lock = core();
            let mut guard = lock.lock().await;
            let m = guard
                .as_mut()
                .ok_or_else(|| super::problem("Not connected yet."))?;
            let me = m.local().account;
            (m.change_log(&gid).await, me)
        };
        let log = log.map_err(|_| super::problem("The member changes couldn't be loaded."))?;
        let Some(s) = crate::store::try_store() else {
            return Ok(());
        };
        let name = |a: &[u8; 16], start: bool| {
            if *a == me {
                if start { "You" } else { "you" }.to_string()
            } else {
                s.contact_name(Some(ui_id(a)))
            }
        };
        let list = |v: &[[u8; 16]]| {
            v.iter()
                .map(|a| name(a, false))
                .collect::<Vec<_>>()
                .join(", ")
        };
        use songbird_content::schema::group_update::Kind as K;
        let lines: Vec<crate::store::ext_groups::MemberChange> = log
            .iter()
            .rev()
            .filter_map(|c| {
                let who = name(&c.actor, true);
                let text = match c.kind {
                    K::Created => format!("{who} created the group"),
                    K::MembersAdded => format!("{who} added {}", list(&c.subjects)),
                    K::MembersRemoved => format!("{who} removed {}", list(&c.subjects)),
                    K::MemberLeft if c.subjects.is_empty() => {
                        format!("{who} committed someone's leaving")
                    }
                    K::MemberLeft => format!("{} left", list(&c.subjects)),
                    K::MemberJoinedByLink => format!("{who} joined using the invite link"),
                    K::RoleChanged => format!("{who} changed {}'s role", list(&c.subjects)),
                    K::SettingsChanged => format!("{who} changed the group's settings"),
                    K::TitleChanged => format!("{who} changed the group's name"),
                    _ => return None,
                };
                Some(crate::store::ext_groups::MemberChange {
                    at: minutes(c.at_ms),
                    text,
                })
            })
            .collect();
        global::<crate::store::ext_groups::RealChanges>().update(|r| {
            r.0.insert(chat, lines);
        });
        Ok(())
    });
}

/// Sends a sticker in a real chat: the built-in pack's (`pack` `None`) or an installed pack's
/// asset `object`.
pub fn send_sticker(
    s: Store,
    chat: ChatId,
    pack: Option<u64>,
    object: u32,
    emoji: String,
    name: String,
) {
    let Some(target) = core_chat(chat) else {
        return;
    };
    let pack_id = match pack {
        Some(ui) => match super::packs::pack_id(ui) {
            Some(id) => Some(id),
            None => return,
        },
        None => None,
    };
    let ui = s.push_message(
        chat,
        None,
        Body::Sticker {
            emoji: emoji.clone(),
            pack: name,
        },
    );
    if let Some(ui_pack) = pack
        && let Some(src) = super::packs::image(ui_pack, object)
    {
        shown().update(|m| {
            m.0.insert(ui, src);
        });
    }
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let me = m.local().account;
        match m
            .send_sticker(&target, pack_id.as_ref(), object, &emoji)
            .await
        {
            Ok(id) => {
                let status = m
                    .store
                    .message(&me, &id)
                    .ok()
                    .flatten()
                    .map_or(Status::Sent, |r| r.status);
                drop(guard);
                OUTGOING.with_borrow_mut(|o| o.insert(ui, id));
                IDS.with_borrow_mut(|x| x.insert(ui, (me, id)));
                if pack_id.is_some() {
                    MEDIA.with_borrow_mut(|x| x.insert(ui, (me, id)));
                }
                set_status(s, &id, status);
                Ok(())
            }
            Err(_) => {
                drop(guard);
                s.fail(chat, ui);
                Err(super::problem("The sticker couldn't be sent."))
            }
        }
    });
}

/// One recipient's receipts for a real message, as Message info shows them: who, and when it
/// was delivered, read and played (UI minutes). `Some(None)`: reached, at a time this device
/// didn't keep (receipts from before it kept each time).
pub type ReceiptTimes = (
    ContactId,
    Option<Option<i64>>,
    Option<Option<i64>>,
    Option<Option<i64>>,
);

/// The receipts app-core keeps for one of the user's real messages (D-0184); `None` for a
/// message that isn't real or while app-core is busy.
pub fn receipt_times(msg: MsgId) -> Option<Vec<ReceiptTimes>> {
    let (author, id) = IDS.with_borrow(|x| x.get(&msg).copied())?;
    let lock = core();
    let guard = lock.try_lock().ok()?;
    let m = guard.as_ref()?;
    let rows = m.store.receipt_times(&author, &id).ok()?;
    let at = |reached: bool, ms: Option<u64>| reached.then(|| ms.map(minutes));
    Some(
        rows.into_iter()
            .map(|r| {
                (
                    ui_id(&r.account),
                    at(r.level >= Status::Delivered, r.delivered_ms),
                    at(r.level >= Status::Read, r.read_ms),
                    at(r.level >= Status::Played, r.played_ms),
                )
            })
            .collect(),
    )
}

/// Whether a real contact saved the user (shared their profile key): only they get broadcasts.
pub fn is_contact(chat: ChatId) -> bool {
    let Some(account) = account_of(chat) else {
        return false;
    };
    let lock = core();
    let Ok(guard) = lock.try_lock() else {
        return true;
    };
    guard
        .as_ref()
        .and_then(|m| m.store.profile_key(&account).ok().flatten())
        .is_some()
}

/// Sends a nudge to a real chat's other person.
pub fn nudge(chat: ChatId) {
    let Some(account) = account_of(chat) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        m.nudge(&account)
            .await
            .map(|_| ())
            .map_err(|_| super::problem("The nudge couldn't be sent."))
    });
}

/// An attention event (a nudge) from the delivery connection.
pub async fn receive_attention(payload: &[u8]) {
    let lock = core();
    let mut guard = lock.lock().await;
    let Some(m) = guard.as_mut() else { return };
    if let Ok(Received::Nudge { account }) = m.receive_attention(payload).await {
        drop(guard);
        if let Some(s) = crate::store::try_store() {
            let chat = ui_id(&account);
            // Nudges off (globally or for them), or blocked: nothing shows.
            let allowed = s.settings.with_untracked(|x| x.nudges)
                && !super::rules::nudges_off()
                && s.contact(chat).is_some_and(|c| !c.nudges_off && !c.blocked);
            if owns(chat) && allowed {
                s.push_message(chat, Some(chat), Body::Nudge);
            }
        }
    }
}

/// Sends a voice note in a real chat.
pub fn send_voice(s: Store, chat: ChatId, rec: songbird_recorder::Recording) {
    let Some(target) = core_chat(chat) else {
        return;
    };
    let ui = s.push_message(
        chat,
        None,
        Body::Voice {
            secs: rec.duration_ms.div_ceil(1000).max(1),
            played: false,
        },
    );
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: "audio/wav".into(),
        file_name: "voice-note.wav".into(),
        duration_ms: rec.duration_ms,
        flags: 1, // FLAG_VOICE_NOTE
        waveform: rec.waveform.clone(),
        ..Default::default()
    };
    let bytes = rec.wav;
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        let m = guard
            .as_mut()
            .ok_or_else(|| super::problem("Not connected yet."))?;
        let me = m.local().account;
        let r = if m.is_group(&target) {
            m.prepare_group_files_in(&target, vec![(bytes, meta)], "", None)
        } else {
            m.prepare_files_in(&target, vec![(bytes, meta)], "", None)
        };
        drop(guard);
        let Ok(id) = r else {
            s.fail(chat, ui);
            return Err(super::problem("The voice message couldn't be sent."));
        };
        OUTGOING.with_borrow_mut(|o| o.insert(ui, id));
        IDS.with_borrow_mut(|x| x.insert(ui, (me, id)));
        MEDIA.with_borrow_mut(|x| x.insert(ui, (me, id)));
        set_status(s, &id, Status::Sending);
        // Uploaded and sent without holding app-core (D-0187).
        let sent = finish_unlocked(id).await;
        let status = {
            let lock = core();
            let guard = lock.lock().await;
            guard
                .as_ref()
                .and_then(|m| m.store.message(&me, &id).ok().flatten())
                .map(|row| row.status)
        };
        if let Some(status) = status {
            set_status(s, &id, status);
        }
        match sent {
            Ok(()) | Err(songbird_app_core::Error::Network) => Ok(()),
            Err(_) => Err(super::problem("The voice message couldn't be sent.")),
        }
    });
}

/// A real voice note's waveform in `bars` bars (0 to 1), from what its sender measured.
pub fn waveform(msg: MsgId, bars: usize) -> Option<Vec<f32>> {
    let (author, id) = MEDIA.with_borrow(|m| m.get(&msg).copied())?;
    let lock = core();
    let guard = lock.try_lock().ok()?;
    let row = guard.as_ref()?.store.message(&author, &id).ok()??;
    let w = songbird_app_core::messenger::attachments_of(&row.content)
        .into_iter()
        .next()?
        .waveform;
    if w.is_empty() || bars == 0 {
        return None;
    }
    Some(
        (0..bars)
            .map(|i| {
                let at = i * w.len() / bars;
                (f32::from(w.get(at).copied().unwrap_or(0)) / 255.0).max(0.08)
            })
            .collect(),
    )
}

/// A received voice note began playing: kept as played, and its author told (1:1 chats).
pub fn played(msg: MsgId) {
    let Some((author, id)) = MEDIA.with_borrow(|m| m.get(&msg).copied()) else {
        return;
    };
    super::run(async move {
        let lock = core();
        let mut guard = lock.lock().await;
        if let Some(m) = guard.as_mut() {
            let _ = m.mark_played(&author, &id).await;
        }
        Ok(())
    });
}

thread_local! {
    /// Kept files by their storage-page ID: (author, message ID).
    static KEPT: RefCell<HashMap<u64, ([u8; 16], [u8; 16])>> = RefCell::new(HashMap::new());
}

/// The files app-core keeps on this device, for Manage storage.
pub fn kept_files() -> Vec<crate::store::ext_groups::StoredFile> {
    use crate::store::ext_groups::{FileKind, StoredFile};
    let lock = core();
    let Ok(guard) = lock.try_lock() else {
        return Vec::new();
    };
    let Some(m) = guard.as_ref() else {
        return Vec::new();
    };
    let files = m.store.file_index().unwrap_or_default();
    drop(guard);
    files
        .into_iter()
        .map(|f| {
            let p = songbird_app_core::messenger::attachments_of(&f.content)
                .into_iter()
                .nth(usize::try_from(f.idx).unwrap_or(0));
            let (kind, name) = match p {
                Some(p) if p.flags & 1 == 1 || p.content_type.starts_with("audio/") => {
                    (FileKind::Voice, "Voice message".to_string())
                }
                Some(p) if p.content_type.starts_with("image/") => (
                    FileKind::Photo,
                    if p.file_name.is_empty() {
                        "Photo".into()
                    } else {
                        p.file_name
                    },
                ),
                Some(p) if p.content_type.starts_with("video/") => (
                    FileKind::Video,
                    if p.file_name.is_empty() {
                        "Video".into()
                    } else {
                        p.file_name
                    },
                ),
                Some(p) => (
                    FileKind::Document,
                    if p.file_name.is_empty() {
                        "File".into()
                    } else {
                        p.file_name
                    },
                ),
                None => (FileKind::Document, "File".into()),
            };
            let id = ui_id(&f.id) ^ u64::from(f.idx);
            KEPT.with_borrow_mut(|k| k.insert(id, (f.author, f.id)));
            StoredFile {
                id,
                chat: ui_id(&f.chat),
                name,
                kind,
                bytes: f.bytes,
                at: minutes(f.stored_ms),
            }
        })
        .collect()
}

/// Deletes kept files from this device (the messages stay; a file is fetched again only while
/// the server still holds it).
pub fn delete_kept(ids: &[u64]) {
    let targets: Vec<([u8; 16], [u8; 16])> =
        KEPT.with_borrow(|k| ids.iter().filter_map(|i| k.get(i).copied()).collect());
    if targets.is_empty() {
        return;
    }
    super::run(async move {
        let lock = core();
        let guard = lock.lock().await;
        if let Some(m) = guard.as_ref() {
            for (a, i) in targets {
                let _ = m.store.drop_files(&a, &i);
            }
        }
        Ok(())
    });
}

/// Marks every real chat read (Chats → Mark all as read).
pub fn mark_all_read(s: Store) {
    let chats: Vec<ChatId> = s.chats.with_untracked(|cs| {
        cs.iter()
            .filter(|c| !c.archived && !c.request && owns(c.id))
            .map(|c| c.id)
            .collect()
    });
    for chat in chats {
        mark_read(chat);
    }
}

/// Starts (or opens) a chat with the account that holds `username`
/// (`POST /v1/username/lookup`: only the username's hash leaves the device).
pub async fn start_with_username(username: &str) -> Result<ChatId, super::Problem> {
    if username.trim().starts_with("https://songbird.chat/g#") {
        return open_group_link(username)
            .await?
            .ok_or_else(|| super::problem("Waiting for an admin to let you in."));
    }
    if username.trim().starts_with("https://songbird.chat/u#") {
        let (name, handle) = super::username::open(username).await?;
        return start_with(&name, Some(handle)).await;
    }
    start_with(username, None).await
}

async fn start_with(username: &str, link: Option<[u8; 16]>) -> Result<ChatId, super::Problem> {
    let name = songbird_keys::username::Username::parse(username.trim().trim_start_matches('@'))
        .map_err(|_| super::problem("That isn't a username."))?;
    let mut q = serde_json::json!({ "hash": wire::hex(&name.hash()) });
    if let Some(h) = link {
        q["link"] = serde_json::Value::String(wire::hex(&h));
    }
    let body = q.to_string().into_bytes();
    let (status, answer) =
        super::signed_read("POST", "/v1/username/lookup", Some(body), true).await?;
    if status == 404 {
        return Err(super::problem("No one on Songbird has that username."));
    }
    let v = super::ok_json(status, &answer)?;
    let account = v["account"]
        .as_str()
        .and_then(hex16)
        .ok_or_else(|| super::problem("The server's answer was incomplete."))?;
    if live().with_untracked(|l| l.account.as_deref().and_then(hex16)) == Some(account) {
        return Err(super::problem("That's you."));
    }
    // A supervised child's new contact waits for the parent's approval (D-0166).
    if !owns(ui_id(&account))
        && !super::rules::may_start(&account, username.trim().trim_start_matches('@'))
    {
        return Err(super::problem(super::rules::NEEDS_APPROVAL));
    }
    // Resolve their devices now, so a changed or missing identity shows here.
    {
        let lock = core();
        let mut guard = lock.lock().await;
        if let Some(m) = guard.as_mut() {
            m.devices_of(&account, false).await.map_err(|e| {
                super::problem(match e {
                    songbird_app_core::Error::IdentityChanged => {
                        "This person's safety number changed."
                    }
                    _ => "Their devices couldn't be checked. Try again.",
                })
            })?;
        }
    }
    let s = crate::store::store();
    Ok(ensure_chat(
        s,
        account,
        Some(username.trim().trim_start_matches('@')),
    ))
}

// ---------------------------------------------------------------- security notices (D-0168)

/// Shows what app-core noticed about the people the user talks to: new devices, a device list
/// the key log doesn't vouch for, a log that contradicts itself.
fn show_notices(m: &Core) {
    use songbird_app_core::kt::Notice;
    let Ok(notices) = m.take_notices() else {
        return;
    };
    let Some(s) = crate::store::try_store() else {
        return;
    };
    let me = m.local().account;
    for n in notices {
        match n {
            Notice::NewDevices { account, count } if account == me => {
                let what = if count == 1 {
                    "A new device was"
                } else {
                    "New devices were"
                };
                crate::ui::toast(format!(
                    "{what} linked to your account. If it wasn't you, remove it in Linked devices."
                ));
            }
            Notice::NewDevices { account, count } => {
                let chat = ui_id(&account);
                if owns(chat) {
                    let name = s.chat(chat).map(|c| c.title).unwrap_or_default();
                    let line = if count == 1 {
                        format!("{name} linked a new device")
                    } else {
                        format!("{name} linked {count} new devices")
                    };
                    s.push_message(chat, None, Body::System(line));
                }
            }
            Notice::ListNotInLog { account } => {
                let chat = ui_id(&account);
                if owns(chat) {
                    s.push_message(
                        chat,
                        None,
                        Body::System(
                            "Songbird's key log doesn't match this person's devices. Check your safety number with them before sharing anything sensitive."
                                .into(),
                        ),
                    );
                }
            }
            Notice::Fork => {
                live().update(|l| {
                    l.problem = Some(
                        "Songbird's key log contradicts itself: the server may be showing you something others don't see. Check safety numbers in person."
                            .into(),
                    );
                });
            }
        }
    }
}

// ---------------------------------------------------------------- backups (D-0165)

/// app-core's database for a backup's own connection: (path, key). `create`: a restore on a
/// new device makes the key the store will be opened with; a backup needs a store that exists.
pub fn core_db(create: bool) -> Option<(std::path::PathBuf, zeroize::Zeroizing<[u8; 32]>)> {
    let path = data_dir()?.join(DB_FILE);
    if !create && (!path.exists() || Storage::get_item(K_DB_KEY).is_none()) {
        return None;
    }
    Some((path, zeroize::Zeroizing::new(stored_seed(K_DB_KEY))))
}

/// The UI chat showing app-core chat `real`, if shown.
pub fn ui_chat(s: Store, real: &[u8; 16]) -> Option<ChatId> {
    s.chats.with_untracked(|cs| {
        cs.iter()
            .map(|c| c.id)
            .find(|id| core_chat(*id) == Some(*real))
    })
}

/// Shows every stored chat again (after a restore wrote into the store).
pub async fn reload_all(s: Store) {
    let lock = core();
    let guard = lock.lock().await;
    if let Some(m) = guard.as_ref() {
        show_all(s, m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_ids_never_meet_the_mocks() {
        let a = [0u8; 16];
        let b = [0xFFu8; 16];
        assert!(ui_id(&a) >= 1 << 63 && ui_id(&b) >= 1 << 63);
        assert_ne!(ui_id(&[1; 16]), ui_id(&[2; 16]));
        // The mock's ids are small counters and seeds.
        assert!(ui_id(&a) > 1_000_000_000);
    }

    #[test]
    fn statuses_map_to_ticks() {
        assert_eq!(tick(Status::Sending), Tick::Sending);
        assert_eq!(tick(Status::Read), Tick::Read);
        assert_eq!(tick(Status::Failed), Tick::Failed);
    }
}

#[cfg(test)]
mod blurhash_tests {
    #[test]
    fn a_jpeg_gets_a_stand_in_that_decodes() {
        let hash = super::blurhash_of(include_bytes!("testdata/photo.jpg"));
        assert!(!hash.is_empty(), "a stand-in for a real JPEG");
        let px = songbird_app_core::blurhash::decode(&hash, 24, 24).unwrap();
        // Drawn as a PNG (the way photos are shown on iOS).
        let png = super::png_of(24, 24, &px).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
    }

    #[test]
    fn what_isnt_a_photo_gets_none() {
        assert!(super::blurhash_of(b"not a photo").is_empty());
        assert!(super::blurhash_of(b"\x89PNG\r\n\x1a\nbroken").is_empty());
        assert!(super::blurhash_of(&[0xFF, 0xD8, 0xFF]).is_empty());
    }

    /// A PNG of `w` × `h` in `color` at `depth`, from `data`.
    fn png(w: u32, h: u32, color: png::ColorType, depth: png::BitDepth, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(color);
        e.set_depth(depth);
        if color == png::ColorType::Indexed {
            e.set_palette(vec![200, 40, 90, 10, 10, 10]);
        }
        let mut writer = e.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        writer.finish().unwrap();
        out
    }

    /// The stand-in's average colour, decoded at 8 × 8.
    fn mean(hash: &str) -> [u32; 3] {
        let px = songbird_app_core::blurhash::decode(hash, 8, 8).unwrap();
        let mut sum = [0u32; 3];
        for p in px.as_chunks::<4>().0 {
            for (s, v) in sum.iter_mut().zip(p) {
                *s += u32::from(*v);
            }
        }
        sum.map(|s| s / 64)
    }

    fn near(a: [u32; 3], b: [u32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 4)
    }

    #[test]
    fn every_kind_of_png_gets_its_colour() {
        use png::{BitDepth::*, ColorType::*};
        let (w, h) = (40u32, 20u32);
        let n = usize::try_from(w * h).unwrap();
        let rgb: Vec<u8> = (0..n).flat_map(|_| [200u8, 40, 90]).collect();
        let rgba: Vec<u8> = (0..n).flat_map(|_| [200u8, 40, 90, 255]).collect();
        let grey = vec![128u8; n];
        let wide: Vec<u8> = (0..n).flat_map(|_| [200u8, 0, 40, 0, 90, 0]).collect();
        let indexed = vec![0u8; n];
        for (bytes, want) in [
            (png(w, h, Rgb, Eight, &rgb), [200, 40, 90]),
            (png(w, h, Rgba, Eight, &rgba), [200, 40, 90]),
            (png(w, h, Grayscale, Eight, &grey), [128, 128, 128]),
            (png(w, h, Rgb, Sixteen, &wide), [200, 40, 90]),
            (png(w, h, Indexed, Eight, &indexed), [200, 40, 90]),
        ] {
            let hash = super::blurhash_of(&bytes);
            assert!(!hash.is_empty());
            assert!(near(mean(&hash), want), "{:?} for {want:?}", mean(&hash));
        }
    }

    #[test]
    fn a_transparent_png_is_dark_where_it_is_clear() {
        let n = 16 * 16;
        let clear: Vec<u8> = (0..n).flat_map(|_| [255u8, 255, 255, 0]).collect();
        let hash = super::blurhash_of(&png(
            16,
            16,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &clear,
        ));
        assert!(near(mean(&hash), [0, 0, 0]));
    }
}
