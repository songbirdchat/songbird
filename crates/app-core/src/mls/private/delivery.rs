//! A single `SQLCipher` writer drives one verified group. Only the winning
//! log record acknowledges a send. Transport responses are advisory.
use super::ask::{self, ASK};
use super::{
    AccountId, Advance, Checkpoint, Class, DeviceSigner, Error, Local, Reader, Result, Roster,
    Zeroizing,
};
use crate::{
    crypto::{random, sha256},
    messenger::Received,
    store::Store,
};
use openmls::prelude::tls_codec::Serialize as _;
use rusqlite::{OptionalExtension as _, params};
use songbird_proto::private_group::{
    ASK_RECORD, EDIT_RECORD, MAX_ASK, MAX_POST, POST_RECORD, VERSION, statement,
};
type Id = [u8; 16];
const PREFIX: &[u8] = b"PG1D";
const LIMIT: usize = MAX_POST - 1024;
const TTL: u64 = 30 * 86400;

fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

type Draft = (
    Id,
    Option<Zeroizing<Vec<u8>>>,
    Vec<u8>,
    Option<[u8; 32]>,
    Option<Vec<u8>>,
    Id,
);

pub struct Delivery<'a> {
    group: Id,
    store: &'a Store,
    native: Option<Id>,
}
pub struct Attempt {
    pub class: Class,
    /// Wakes the members' phones that are away.
    pub notify: bool,
    pub id: Id,
    pub epoch: u64,
    pub rev: u64,
    pub after: u64,
    pub wire: Vec<u8>,
    pub signature: [u8; 64],
}
/// What a draft is, as far as sending it goes.
struct Kind {
    class: Class,
    call: bool,
    notify: bool,
}
pub enum Next {
    Idle,
    More,
    WaitingForGrant,
    /// Entries were deleted before this device read them.
    Missed,
    /// Ask the sender to review the current recipients before retrying.
    Review {
        id: Id,
        branch: [u8; 32],
    },
    Expired(Id),
    Send(Attempt),
}
macro_rules! redacted {
    ($t:ty) => {
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("[redacted]")
            }
        }
    };
}
redacted!(Next);
redacted!(Attempt);
redacted!(Delivery<'_>);

fn authorized(view: &Roster<'_>, local: &Local, class: Class) -> bool {
    let actor = AccountId::from_bytes(local.account);
    match class {
        Class::Edit => view.roles.may_edit_info(&actor),
        Class::Post => view.roles.may_send(&actor),
        Class::Ask => !view.roles.may_send(&actor),
        Class::Add | Class::Members => false,
    }
}
fn audience(view: &Roster<'_>, local: &Local, class: Class) -> Result<Vec<u8>> {
    view.issuer(local)?;
    if !authorized(view, local, class) {
        return Err(Error::Verify);
    }
    let mut ids = Vec::new();
    for m in view.group.members() {
        let (device, account) = view.leaves.get(&m.index).ok_or(Error::Verify)?;
        ids.push(sha256(&[device, account.as_bytes(), &m.signature_key]));
    }
    ids.sort_unstable();
    Ok(ids.concat())
}
/// What members decrypt: a message with its ID, or a request as it is.
fn framed(id: Id, body: &[u8]) -> Zeroizing<Vec<u8>> {
    let mut plain = Zeroizing::new(Vec::with_capacity(20 + body.len()));
    if !body.starts_with(ASK) {
        plain.extend(PREFIX);
        plain.extend(id);
    }
    plain.extend(body);
    plain
}
fn decode_post(plain: &[u8]) -> Option<(Id, &[u8])> {
    let mut r = Reader::new(plain);
    if r.take(4).ok()? != PREFIX {
        return None;
    }
    let id = r.array().ok()?;
    let body = r.rest();
    (!body.is_empty() && body.len() <= LIMIT).then_some((id, body))
}
// The stamp is outside the MLS record. Match the commitment covered by
// the signed slot before using it. Only moderation can verify its MAC.
pub(super) fn split_receipt(
    record: &[u8],
) -> Result<(Option<songbird_proto::envelope::Stamp>, &[u8])> {
    use songbird_proto::{
        envelope::{FRANKED_MAGIC, Stamp},
        private_group::post_commitment,
    };
    if !record.starts_with(&FRANKED_MAGIC) {
        return Ok((None, record));
    }
    let (stamp, inner) = Stamp::split(record).map_err(|_| Error::Malformed)?;
    let wire = inner
        .strip_prefix(POST_RECORD)
        .and_then(|b| b.get(64..))
        .ok_or(Error::Verify)?;
    if post_commitment(wire) != Some(&stamp.commitment) {
        return Err(Error::Verify);
    }
    Ok((Some(stamp), inner))
}

fn subset(now: &[u8], original: &[u8]) -> bool {
    let (keys, tail) = original.as_chunks::<32>();
    !now.is_empty()
        && now.len().is_multiple_of(32)
        && tail.is_empty()
        && now
            .as_chunks::<32>()
            .0
            .iter()
            .all(|k| keys.binary_search(k).is_ok())
}
impl<'a> Delivery<'a> {
    pub fn open(group: Id, store: &'a Store) -> Result<Self> {
        db(store.db_ref().execute_batch(
            "
         CREATE TABLE IF NOT EXISTS pg1_pending(
          g BLOB NOT NULL,id BLOB NOT NULL,author BLOB NOT NULL,audience BLOB NOT NULL,
          expires INTEGER NOT NULL,body BLOB,branch BLOB,wire BLOB,echo BLOB,PRIMARY KEY(g,id));
         CREATE TABLE IF NOT EXISTS pg1_edits(
          g BLOB NOT NULL,slot INTEGER NOT NULL,author BLOB NOT NULL,body BLOB NOT NULL,PRIMARY KEY(g,slot));
         CREATE TABLE IF NOT EXISTS pg1_received(
          g BLOB NOT NULL,author BLOB NOT NULL,id BLOB NOT NULL,slot INTEGER NOT NULL,
          body BLOB NOT NULL,PRIMARY KEY(g,author,id),UNIQUE(g,slot));",
        ))?;
        Ok(Self {
            group,
            store,
            native: None,
        })
    }

    pub(super) fn native(group: Id, store: &'a Store, account: Id) -> Result<Self> {
        let mut delivery = Self::open(group, store)?;
        delivery.native = Some(account);
        Ok(delivery)
    }
    fn kind(&self, body: &[u8], view: &Roster<'_>, local: &Local) -> Result<Kind> {
        let ask = body.starts_with(ASK);
        if self.native.is_none() || ask {
            return Ok(Kind {
                class: if ask {
                    ask::class(view, local)
                } else {
                    Class::Post
                },
                call: false,
                notify: false,
            });
        }
        let content = songbird_content::open(body)
            .map_err(|_| Error::Malformed)?
            .content;
        Ok(Kind {
            class: super::client::content_class(&content),
            call: matches!(
                content.body,
                Some(songbird_content::schema::content::Body::Call(_))
            ),
            notify: super::client::worth_a_notice(&content),
        })
    }

    fn application_aad(&self, class: Class, body: &[u8]) -> Result<Vec<u8>> {
        let mut aad = vec![VERSION, class.code()];
        if class == Class::Post {
            let commitment = if self.native.is_some() && !body.starts_with(ASK) {
                let opened = songbird_content::open(body).map_err(|_| Error::Malformed)?;
                songbird_content::commitment(
                    &opened.franking_key.ok_or(Error::Verify)?,
                    &opened.content_bytes,
                )
            } else {
                // A request to the admins, or a raw benchmark payload: there is nothing to
                // report, and a random commitment looks like any other.
                songbird_content::commitment(&*random::<32>()?, body)
            };
            aad.extend(commitment);
        }
        Ok(aad)
    }

    /// Unix seconds. Never extend the deadline on a retry.
    pub fn queue(
        &self,
        local: &Local,
        body: &[u8],
        now: u64,
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
    ) -> Result<Id> {
        self.queue_row(local, body, now, resolve, None, None)
    }

    pub(super) fn queue_row(
        &self,
        local: &Local,
        body: &[u8],
        now: u64,
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
        row: Option<&crate::store::MessageRow>,
        event_id: Option<Id>,
    ) -> Result<Id> {
        if body.is_empty() || body.len() > LIMIT {
            return Err(Error::Malformed);
        }
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        let state = Checkpoint::load(self.group, self.store)?;
        let roster = Roster::verify(&state.group, resolve)?;
        let Kind { class, call, .. } = self.kind(body, &roster, local)?;
        let mut allowed = audience(&roster, local, class)?;
        let id = if let Some(row) = row {
            if row.chat != self.group || row.author != local.account {
                return Err(Error::Verify);
            }
            if !Store::write_message(&tx, row, false)? {
                // A media upload stores its own row before sending. Transfer
                // responsibility to the log outbox in this same transaction.
                let Some((chat, true, content, _)) = self.store.pending_media_get(&row.id)? else {
                    return Err(Error::Verify);
                };
                if chat != self.group
                    || content != row.content
                    || !self
                        .store
                        .message(&row.author, &row.id)?
                        .is_some_and(|prior| {
                            prior.chat == chat
                                && prior.status == crate::store::Status::Sending
                                && prior.content == content
                        })
                {
                    return Err(Error::Verify);
                }
                // Transfer the device set at compose time. A new member
                // during upload must take the same review path as text.
                allowed = db(tx
                    .query_row(
                        "SELECT audience FROM pg1_media WHERE message=?1 AND g=?2",
                        params![row.id, chat],
                        |r| r.get(0),
                    )
                    .optional())?
                .ok_or(Error::Verify)?;
                self.store.pending_media_done(&row.id)?;
            }
            let accounts: Vec<_> = roster.leaves.values().map(|(_, a)| *a.as_bytes()).collect();
            self.store
                .set_audience(&local.account, &row.id, &accounts)?;
            row.id
        } else if let Some(id) = event_id {
            id
        } else {
            *random::<16>()?
        };
        // A call and a request are for the group as it is now, or for nobody.
        let bound = call || body.starts_with(ASK);
        let branch = bound.then_some(state.checkpoint.read_hash);
        let expires = now
            .checked_add(if call { 60 } else { TTL })
            .ok_or(Error::Malformed)?;
        if db(tx.execute(
            "INSERT INTO pg1_pending(g,id,author,audience,expires,body,branch)
             SELECT ?1,?2,?3,?4,?5,?6,?7 WHERE (SELECT count(*) FROM pg1_pending WHERE g=?1)<128",
            params![self.group, id, local.device, allowed, expires, body, branch],
        ))? != 1
        {
            return Err(Error::TooFarAhead);
        }
        db(tx.commit())?;
        Ok(id)
    }

    pub fn expire(&self, now: u64) -> Result<()> {
        db(self.store.db_ref().execute(
            "UPDATE pg1_pending SET body=NULL,wire=NULL,audience=zeroblob(0) WHERE expires<=?1 AND body IS NOT NULL",
            [now],
        ))?;
        Ok(())
    }

    fn review(&self, id: Id, branch: [u8; 32], current: &[u8]) -> Result<Next> {
        // Never replay an implicit receipt or a stale action to new devices.
        if let Some(account) = self.native
            && !self
                .store
                .message(&account, &id)?
                .is_some_and(|r| r.chat == self.group && r.status == crate::store::Status::Sending)
        {
            return Ok(Next::Expired(id));
        }
        Ok(Next::Review {
            id,
            branch: sha256(&[&id, &branch, current]),
        })
    }

    fn hold_review(
        &self,
        tx: rusqlite::Transaction<'_>,
        id: Id,
        branch: [u8; 32],
        current: &[u8],
        original: &[u8],
    ) -> Result<Next> {
        let decision = self.review(id, branch, current)?;
        // Once presented for review a send stays held, even if a later
        // membership change restores the original audience during a tap.
        if self.native.is_some() && !original.is_empty() && matches!(decision, Next::Review { .. })
        {
            db(tx.execute(
                "UPDATE pg1_pending SET audience=zeroblob(0) WHERE g=?1 AND id=?2",
                params![self.group, id],
            ))?;
            db(tx.commit())?;
        }
        Ok(decision)
    }

    fn first(&self, tx: &rusqlite::Transaction<'_>) -> Result<Option<Draft>> {
        db(tx
            .query_row(
                "SELECT id,body,audience,branch,wire,author FROM pg1_pending
             WHERE g=?1 ORDER BY rowid LIMIT 1",
                [self.group],
                |r| {
                    Ok((
                        r.get::<_, Id>(0)?,
                        r.get::<_, Option<Vec<u8>>>(1)?.map(Zeroizing::new),
                        r.get::<_, Vec<u8>>(2)?,
                        r.get::<_, Option<[u8; 32]>>(3)?,
                        r.get::<_, Option<Vec<u8>>>(4)?,
                        r.get::<_, Id>(5)?,
                    ))
                },
            )
            .optional())
    }

    /// Call on startup, after syncing or installing a grant, and after unknown writes.
    pub fn next(
        &self,
        local: &Local,
        signer: &DeviceSigner,
        now: u64,
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
    ) -> Result<Next> {
        self.expire(now)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        let row = self.first(&tx)?;
        let Some((id, body, original, old, wire, author)) = row else {
            return Ok(Next::Idle);
        };
        let Some(body) = body else {
            return Ok(Next::Expired(id));
        };
        if let Some(account) = self.native
            && self
                .store
                .message_expired(&account, &id, crate::messenger::now_ms())?
        {
            return Ok(Next::Expired(id));
        }
        let mut state = Checkpoint::load(self.group, self.store)?;
        let cp = &state.checkpoint;
        let view = Roster::verify(&state.group, resolve)?;
        if local.device != author
            || !state.group.members().any(|m| {
                m.index == state.group.own_leaf_index() && m.signature_key == signer.public()
            })
        {
            return Err(Error::Verify);
        }
        let Kind {
            class,
            call,
            notify,
        } = self.kind(&body, &view, local)?;
        // A room cannot be carried forward to a different epoch, nor can a request.
        let ask = body.starts_with(ASK);
        if (call || ask) && old != Some(cp.read_hash) {
            return Ok(Next::Expired(id));
        }
        view.issuer(local)?;
        // Losing write permission retires the draft rather than sending it
        // much later if this device is promoted again.
        if self.native.is_some() && !authorized(&view, local, class) {
            return Ok(Next::Expired(id));
        }
        let current = audience(&view, local, class)?;
        let branch = cp.read_hash;
        if !subset(&current, &original) {
            return self.hold_review(tx, id, branch, &current, &original);
        }
        let grant = match view.load_grant(local, cp.public, self.store) {
            Ok(g) => g,
            Err(Error::KeysPending | Error::Verify) => return Ok(Next::WaitingForGrant),
            Err(e) => return Err(e),
        };
        let (prefix, longest) = match class {
            Class::Edit => (EDIT_RECORD, MAX_POST),
            Class::Ask => (ASK_RECORD, MAX_ASK),
            _ => (POST_RECORD, MAX_POST),
        };
        let wire = if let Some(w) = wire.filter(|_| old == Some(branch)) {
            w
        } else {
            let plain = framed(id, &body);
            state.group.set_aad(self.application_aad(class, &body)?);
            let w = state
                .group
                .create_message(&state.provider, signer, &plain)
                .map_err(|_| Error::Verify)?
                .tls_serialize_detached()
                .map_err(|_| Error::Malformed)?;
            if w.len() > longest {
                return Err(Error::Malformed);
            }
            cp.save(&state.provider, self.store)?;
            w
        };
        let input = statement(
            &self.group,
            cp.epoch,
            cp.rev,
            cp.seq.checked_add(1).ok_or(Error::Verify)?,
            class,
            &wire,
        );
        let signature = grant.sign(class, &input)?;
        let echo = sha256(&[prefix, &signature, &wire]);
        db(tx.execute(
            "UPDATE pg1_pending SET branch=?3,wire=?4,echo=?5 WHERE g=?1 AND id=?2",
            params![self.group, id, branch, wire, echo],
        ))?;
        db(tx.commit())?;
        Ok(Next::Send(Attempt {
            class,
            notify,
            id,
            epoch: cp.epoch,
            rev: cp.rev,
            after: cp.seq,
            wire,
            signature,
        }))
    }

    /// The caller must display this branch's recipients and obtain explicit consent.
    pub fn confirm_retry(
        &self,
        local: &Local,
        id: Id,
        branch: [u8; 32],
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
    ) -> Result<()> {
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        let state = Checkpoint::load(self.group, self.store)?;
        let body = db(tx.query_row(
            "SELECT body FROM pg1_pending WHERE g=?1 AND id=?2 AND body IS NOT NULL",
            params![self.group, id],
            |r| r.get::<_, Vec<u8>>(0),
        ))?;
        let view = Roster::verify(&state.group, &resolve)?;
        let allowed = audience(&view, local, self.kind(&body, &view, local)?.class)?;
        if sha256(&[&id, &state.checkpoint.read_hash, &allowed]) != branch {
            return Err(Error::Verify);
        }

        let changed = db(tx.execute(
            "UPDATE pg1_pending SET audience=?4
              WHERE g=?1 AND id=?2 AND author=?3 AND body IS NOT NULL",
            params![self.group, id, local.device, allowed],
        ))?;
        if changed != 1 {
            return Err(Error::Verify);
        }
        if let Some(account) = self.native {
            let view = Roster::verify(&state.group, resolve)?;
            let accounts: Vec<_> = view.leaves.values().map(|(_, a)| *a.as_bytes()).collect();
            self.store.set_audience(&account, &id, &accounts)?;
        }
        db(tx.commit())
    }

    /// Puts a request to the admins in front of everything else that waits to be written.
    pub(super) fn ask(
        &self,
        tx: &rusqlite::Transaction<'_>,
        local: &Local,
        state: &Advance,
        view: &Roster<'_>,
        sealed: &[u8],
    ) -> Result<()> {
        db(tx.execute(
            "INSERT INTO pg1_pending(rowid,g,id,author,audience,expires,body,branch)
             SELECT coalesce(min(rowid),1)-1,?1,?2,?3,?4,?5,?6,?7 FROM pg1_pending",
            params![
                self.group,
                *random::<16>()?,
                local.device,
                audience(view, local, ask::class(view, local))?,
                crate::messenger::now_ms() / 1000 + TTL,
                sealed,
                state.checkpoint.read_hash
            ],
        ))?;
        Ok(())
    }

    /// Whether what goes next is a request to the admins.
    pub(super) fn asks(&self) -> Result<bool> {
        db(self.store.db_ref().query_row(
            "SELECT coalesce((SELECT substr(body,1,4)=?2 FROM pg1_pending
             WHERE g=?1 ORDER BY rowid LIMIT 1),0)",
            params![self.group, ASK],
            |r| r.get(0),
        ))
    }

    pub(super) fn fail_head(&self, id: Id) -> Result<()> {
        let account = self.native.ok_or(Error::Verify)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        if db(tx.execute("DELETE FROM pg1_pending WHERE g=?1 AND id=?2 AND rowid=(SELECT min(rowid) FROM pg1_pending WHERE g=?1)",params![self.group,id]))?!=1 {
            return Err(Error::Verify);
        }
        if self
            .store
            .message(&account, &id)?
            .is_some_and(|m| m.chat == self.group)
        {
            self.store
                .advance(&account, &id, crate::store::Status::Failed)?;
        }
        db(tx.commit())
    }

    /// An expired draft retains only its identifier and possible echo digest until dismissed.
    pub fn dismiss_expired(&self, id: Id) -> Result<()> {
        db(self.store.db_ref().execute(
            "DELETE FROM pg1_pending WHERE g=?1 AND id=?2 AND body IS NULL",
            params![self.group, id],
        ))?;
        Ok(())
    }

    /// Commit the inbox event, replay key, ratchet and cursor together.
    pub fn apply(
        &self,
        record: &[u8],
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
    ) -> Result<()> {
        let (_, record) = split_receipt(record)?;
        let none = |_: &rusqlite::Transaction<'_>, _: &Advance, _: (Id, Id), _: &[u8]| Ok(());
        self.apply_with(record, resolve, none, |_, _, _, _, _| Err(Error::Verify))
            .map(|_| ())
    }

    pub(super) fn apply_with(
        &self,
        record: &[u8],
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
        asked: impl FnOnce(&rusqlite::Transaction<'_>, &Advance, (Id, Id), &[u8]) -> Result<()>,
        receive: impl FnOnce(&rusqlite::Transaction<'_>, Id, Id, Class, &[u8]) -> Result<Received>,
    ) -> Result<Received> {
        let mut event = Received::Nothing;
        if record.len() > songbird_proto::private_group::MAX_ENTRY + 1024 {
            return Err(Error::Malformed);
        }
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        let mut state = Checkpoint::load(self.group, self.store)?;
        let cp = &mut state.checkpoint;
        let edit = record.starts_with(EDIT_RECORD);
        let echo = if edit || record.starts_with(POST_RECORD) || record.starts_with(ASK_RECORD) {
            db(tx
                .query_row(
                    "DELETE FROM pg1_pending WHERE g=?1 AND echo=?2 AND branch=?3 RETURNING id,body",
                    params![self.group, sha256(&[record]), cp.read_hash],
                    |r| Ok((r.get::<_, Id>(0)?,r.get::<_, Option<Vec<u8>>>(1)?.map(Zeroizing::new))),
                )
                .optional())?
        } else {
            None
        };
        if let Some((id, body)) = echo {
            // OpenMLS cannot decrypt our own messages. Require the exact signed slot.
            cp.verify_echo(record)?;
            if let Some(account) = self.native {
                if edit {
                    if let Some(data) = body {
                        event = receive(&tx, account, id, Class::Edit, &data)?;
                    }
                } else {
                    self.store
                        .advance(&account, &id, crate::store::Status::Sent)?;
                }
            }
            cp.seq = cp.seq.checked_add(1).ok_or(Error::Verify)?;
            cp.save(&state.provider, self.store)?;
        } else {
            let mut next = cp.advance(&state.provider, record, &resolve)?;
            if let Some((class, plain)) = next.event.take() {
                if class != Class::Edit && plain.starts_with(ASK) {
                    let sender = next.sender.ok_or(Error::Verify)?;
                    let view = Roster::verify(&next.group, &resolve)?;
                    let account = view
                        .leaves
                        .values()
                        .find_map(|(d, a)| (*d == sender).then_some(*a.as_bytes()))
                        .ok_or(Error::Verify)?;
                    asked(&tx, &next, (account, sender), &plain)?;
                    next.checkpoint.save(&next.provider, self.store)?;
                    db(tx.commit())?;
                    return Ok(Received::Nothing);
                }
                if class == Class::Ask {
                    // Whoever may not write can't pass a message off as a request.
                } else if class == Class::Edit && self.native.is_none() {
                    db(tx.execute(
                        "INSERT INTO pg1_edits(g,slot,author,body) VALUES(?1,?2,?3,?4)",
                        params![
                            self.group,
                            next.checkpoint.seq,
                            next.sender.ok_or(Error::Verify)?,
                            plain.as_slice()
                        ],
                    ))?;
                } else {
                    // Permission, MLS and the signed record have been verified.
                    // An unusable inner frame cannot hold subsequent native posts.
                    let Some((id, body)) = decode_post(&plain) else {
                        if self.native.is_none() {
                            return Err(Error::Malformed);
                        }
                        next.checkpoint.save(&next.provider, self.store)?;
                        db(tx.commit())?;
                        return Ok(Received::Nothing);
                    };
                    if self.native.is_some() {
                        let sender = next.sender.ok_or(Error::Verify)?;
                        let key = next
                            .group
                            .members()
                            .find(|m| super::device(&m.credential).ok() == Some(sender))
                            .ok_or(Error::Verify)?
                            .signature_key;
                        let author = resolve(&sender, &key).ok_or(Error::Verify)?;
                        if !self.store.is_blocked(author.as_bytes())? {
                            event = receive(&tx, *author.as_bytes(), id, class, body)?;
                        }
                    } else {
                        db(tx.execute(
                            "INSERT INTO pg1_received(g,author,id,slot,body) VALUES(?1,?2,?3,?4,?5)
                     ON CONFLICT(g,author,id) DO NOTHING",
                            params![
                                self.group,
                                next.sender.ok_or(Error::Verify)?,
                                id,
                                next.checkpoint.seq,
                                body
                            ],
                        ))?;
                    }
                }
            }
            next.checkpoint.save(&next.provider, self.store)?;
        }
        db(tx.commit())?;
        Ok(event)
    }
    pub fn edit(&self, slot: u64) -> Result<Option<Zeroizing<Vec<u8>>>> {
        db(self
            .store
            .db_ref()
            .query_row(
                "SELECT body FROM pg1_edits WHERE g=?1 AND slot=?2",
                params![self.group, slot],
                |r| r.get(0),
            )
            .optional())
        .map(|b| b.map(Zeroizing::new))
    }
    pub fn message(&self, sender: Id, id: Id) -> Result<Option<Zeroizing<Vec<u8>>>> {
        db(self
            .store
            .db_ref()
            .query_row(
                "SELECT body FROM pg1_received WHERE g=?1 AND author=?2 AND id=?3",
                params![self.group, sender, id],
                |r| r.get(0),
            )
            .optional())
        .map(|b| b.map(Zeroizing::new))
    }
}
/// A bounded opaque transport. A submit response alone never clears a draft.
#[allow(
    async_fn_in_trait,
    reason = "single-device writer does not cross threads"
)]
pub trait Transport {
    async fn record(&self, g: Id, epoch: u64, seq: u64, key: &Id) -> Result<Option<Vec<u8>>>;
    /// `false`: another entry has the place.
    async fn submit(&self, g: Id, a: &Attempt) -> Result<bool>;
}

impl Delivery<'_> {
    /// Run on reconnect, on verified grant delivery and when local work arrives.
    /// Bound a sync pass even if the group is receiving continuous writes.
    pub async fn sync(
        &self,
        net: &impl Transport,
        local: &Local,
        signer: &DeviceSigner,
        now: u64,
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
    ) -> Result<Next> {
        use openmls_traits::OpenMlsProvider as _;
        self.expire(now)?;
        let mut submitted = false;
        for _ in 0..64 {
            let state = Checkpoint::load(self.group, self.store)?;
            let cp = &state.checkpoint;
            let key = Zeroizing::new(
                state
                    .group
                    .export_secret(
                        state.provider.crypto(),
                        "songbird private group read v1",
                        &self.group,
                        16,
                    )
                    .map_err(|_| Error::Verify)?,
            );
            let record = net
                .record(
                    self.group,
                    cp.epoch,
                    cp.seq.checked_add(1).ok_or(Error::Verify)?,
                    key.as_slice().try_into().map_err(|_| Error::Verify)?,
                )
                .await?;
            if let Some(bytes) = record {
                self.apply(&bytes, &resolve)?;
                submitted = false;
                continue;
            }
            if submitted {
                return Err(Error::Network);
            }
            match self.next(local, signer, now, &resolve)? {
                Next::Send(a) => {
                    net.submit(self.group, &a).await?;
                    submitted = true;
                }
                other => return Ok(other),
            }
        }
        Ok(Next::More)
    }
}
/// Local-only view of the first held message. Never include chat content in diagnostics.
pub struct SendReview {
    pub group: Id,
    pub token: String,
    pub title: String,
    pub preview: String,
    pub recipients: Vec<(Id, Id)>,
}
redacted!(SendReview);

impl<N: crate::messenger::Net> crate::messenger::Messenger<N> {
    /// Called in the same transaction that saves the pending upload.
    pub(crate) fn bind_private_upload(&self, g: Id, id: Id) -> Result<()> {
        if self.private_removal_pending(g)? {
            return Err(Error::KeysPending);
        }
        let state = Checkpoint::load(g, &self.store)?;
        let dir = self.private_directory(g)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let original = audience(&view, &self.local, Class::Post)?;
        let conn = self.store.db_ref();
        db(conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS pg1_media(
             message BLOB PRIMARY KEY REFERENCES pending_media(message) ON DELETE CASCADE,
             g BLOB NOT NULL, audience BLOB NOT NULL);",
        ))?;
        db(conn.execute(
            "INSERT INTO pg1_media(message,g,audience) VALUES (?1,?2,?3)",
            params![id, g, original],
        ))?;
        Ok(())
    }

    /// Inspect only live drafts. In particular, do not call `next()` here:
    /// constructing a send would advance the device's sending ratchet.
    pub fn private_send_reviews(&self) -> Result<Vec<SendReview>> {
        let conn = self.store.db_ref();
        if !db(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='pg1_pending' AND type='table')",
            [],
            |r| r.get::<_, bool>(0),
        ))? {
            return Ok(vec![]);
        }
        let mut stmt = db(conn.prepare(
            "SELECT g,id FROM pg1_pending
            WHERE rowid IN (SELECT min(rowid) FROM pg1_pending GROUP BY g)
            AND author=?1 AND body IS NOT NULL AND expires>?2 AND length(audience)=0",
        ))?;
        let mut rows = db(stmt.query(params![
            self.local.device,
            crate::messenger::now_ms() / 1000
        ]))?;
        let mut out = vec![];
        while let Some(row) = db(rows.next())? {
            let group: Id = db(row.get(0))?;
            let id: Id = db(row.get(1))?;
            if self
                .store
                .message_expired(&self.local.account, &id, crate::messenger::now_ms())?
            {
                continue;
            }
            let Some(message) = self
                .store
                .message(&self.local.account, &id)?
                .filter(|m| m.chat == group && m.status == crate::store::Status::Sending)
            else {
                continue;
            };
            let state = Checkpoint::load(group, &self.store)?;
            let dir = self.private_directory(group)?;
            let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
            if !authorized(&view, &self.local, Class::Post) {
                continue;
            }
            let current = audience(&view, &self.local, Class::Post)?;
            let mut recipients: Vec<_> = view
                .leaves
                .values()
                .map(|(d, a)| (*a.as_bytes(), *d))
                .collect();
            recipients.sort_unstable();
            let branch = sha256(&[&id, &state.checkpoint.read_hash, &current]);
            out.push(SendReview {
                group,
                token: review_token(group, branch),
                title: self.group_title(&group)?,
                preview: message.text.chars().take(200).collect(),
                recipients,
            });
        }
        Ok(out)
    }

    // An attachment object disappears on its last granted download. The
    // old grant may be too small even if only one new device joined. Move
    // the approved draft back to the upload worker in one transaction.
    fn requeue_private_files(&self, group: Id, id: Id) -> Result<bool> {
        let me = self.local.account;
        let row = self.store.message(&me, &id)?.ok_or(Error::Verify)?;
        if row.chat != group || row.status != crate::store::Status::Sending {
            return Err(Error::Verify);
        }
        let Some(content) = crate::messenger::reset_uploads(&row.content)? else {
            return Ok(false);
        };
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        let now = crate::messenger::now_ms();
        if self.store.message_expired(&me, &id, now)?
            || db(tx.execute(
                "DELETE FROM pg1_pending WHERE g=?1 AND id=?2 AND author=?3
                 AND length(audience)=0 AND body IS NOT NULL AND expires>?4",
                params![group, id, self.local.device, now / 1000],
            ))? != 1
        {
            return Err(Error::Verify);
        }
        self.store.set_content(&me, &id, &content)?;
        self.store
            .pending_media_put(&id, &group, true, &content, &row.text, row.stored_ms)?;
        self.bind_private_upload(group, id)?;
        db(tx.commit())?;
        Ok(true)
    }

    /// Sync first so an already accepted echo or a newer roster invalidates the tap.
    /// Returns the ID to resume on the host's upload worker, if any.
    pub async fn decide_private_send(
        &mut self,
        group: Id,
        token: &str,
        send: bool,
    ) -> Result<Option<Id>> {
        let Next::Review { id, branch } = self.sync_private_group(group).await? else {
            return Err(Error::Verify);
        };
        if review_token(group, branch) != token {
            return Err(Error::Verify);
        }
        let delivery = Delivery::native(group, &self.store, self.local.account)?;
        if send {
            if self.requeue_private_files(group, id)? {
                return Ok(Some(id));
            }
            let dir = self.private_directory(group)?;
            delivery.confirm_retry(&self.local, id, branch, |d, k| dir.resolve(d, k))?;
        } else {
            delivery.fail_head(id)?;
        }
        self.sync_private_group(group).await?;
        Ok(None)
    }
}
fn review_token(group: Id, branch: [u8; 32]) -> String {
    crate::messenger::hex(&sha256(&[b"pg1 local send review\0", &group, &branch]))
}

#[cfg(test)]
mod tests {
    #[test]
    fn inner_frames_require_an_id_and_a_bounded_body() {
        let header = [super::PREFIX, &[7; 16]].concat();
        for n in 0..=header.len() {
            assert!(super::decode_post(&header[..n]).is_none());
        }
        let mut frame = header;
        frame.push(1);
        assert_eq!(super::decode_post(&frame), Some(([7; 16], &[1][..])));
        frame[0] = 0;
        assert!(super::decode_post(&frame).is_none());
        frame[0] = super::PREFIX[0];
        frame.resize(21 + super::LIMIT, 0);
        assert!(super::decode_post(&frame).is_none());
    }
    #[test]
    fn only_removals_can_narrow_delivery() {
        let a = [1; 32];
        let b = [2; 32];
        assert!(super::subset(&a, &[a, b].concat()));
        assert!(!super::subset(&[a, b].concat(), &a));
        assert!(!super::subset(&b, &a));
        assert!(!super::subset(&[], &a));
    }
}
