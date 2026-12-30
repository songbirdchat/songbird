//! Device-side fresh group creation. The first Add, the recipient list and
//! each sealed invitation survive an interrupted network request.
use super::{
    Checkpoint, Error, Invitation, Result,
    admin::{Answer, PATIENCE},
    bootstrap::{self, Start},
    directory::Directory,
    enroll,
    transport::Log,
};
use crate::{
    messenger::{Messenger, Net, hex, now_ms},
    store::Store,
};
use rusqlite::{OptionalExtension as _, params};
use songbird_proto::private_group::rpc;
use std::collections::BTreeSet;
type Id = [u8; 16];
type PendingInvite = (Option<Vec<u8>>, u64);

/// Groups being made, and who still waits for an invitation to one. `wire` is empty once the
/// invitation goes with what else that device couldn't take yet (`pg1_late`).
pub(super) const OUTBOX: &str = "
    CREATE TABLE IF NOT EXISTS pg1_creating(g BLOB PRIMARY KEY, expires INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS pg1_invites(g BLOB NOT NULL,device BLOB NOT NULL,wire BLOB,
        expires INTEGER NOT NULL,PRIMARY KEY(g,device));";
/// How long an invitation may stay open (s): the group's log keeps what it leads to as long.
const KEPT: u64 = 30 * 86400;

fn welcome(g: Id) -> String {
    format!("pg1-welcome-{}", hex(&g))
}
fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}
impl<N: Net> Messenger<N> {
    pub(super) fn welcome_access(&self, a: Id) -> Result<Vec<u8>> {
        let key = if a == self.local.account {
            Some(self.profile_key()?)
        } else {
            self.store.profile_key(&a)?
        };
        let Some(key) = key else {
            return Ok(vec![0, 0]);
        };
        let mut proof = vec![1, 0];
        proof.extend(songbird_keys::sealed::access_key(&key));
        Ok(proof)
    }
    /// The sealed invitation in a saved request. Each try sends it with the access this phone
    /// has by then: whoever accepts gets the very bytes that were refused before.
    fn sealed_in(wire: &[u8], d: Id) -> Result<&[u8]> {
        let frame = rpc::Frame::parse(wire).ok_or(Error::Malformed)?;
        if frame.kind != rpc::WELCOME || frame.target != d {
            return Err(Error::Verify);
        }
        let access = match frame.payload {
            [key @ (0 | 1), 0, ..] => 2 + 16 * usize::from(*key),
            _ => return Err(Error::Malformed),
        };
        frame.payload.get(access..).ok_or(Error::Malformed)
    }

    pub(crate) fn private_directory(&self, g: Id) -> Result<Directory> {
        enroll::load(&self.store, g, |a, d| {
            if *d == self.local.device {
                return (*a == self.local.account).then(|| self.local.identity.public());
            }
            self.store
                .devices(a)
                .ok()?
                .into_iter()
                .find(|(device, _)| device == d)
                .map(|(_, key)| key)
                .or_else(|| self.store.retired_binding(g, *a, *d).ok().flatten())
        })
    }

    /// The caller persists a random ID for retries. Fresh groups require at
    /// least one other account with all its current devices provisioned.
    pub async fn create_private_group(&mut self, g: Id, title: &str, members: &[Id]) -> Result<()> {
        self.create_private_with(g, title, members, songbird_groups::roles::Policy::GROUP)
            .await
    }

    pub(crate) async fn create_private_with(
        &mut self,
        g: Id,
        title: &str,
        members: &[Id],
        policy: songbird_groups::roles::Policy,
    ) -> Result<()> {
        if title.trim().is_empty()
            || title.chars().count() > 100
            || (!policy.is_space() && members.is_empty() != policy.is_channel())
            || members.len() > 256
            || members.contains(&self.local.account)
            || members.iter().collect::<BTreeSet<_>>().len() != members.len()
            || self.store.account_key(&g)?.is_some()
            || self.is_group(&g)
            || self.store.secret(&bootstrap::name(g))?.is_some()
        {
            return Err(Error::Verify);
        }
        let mut dir = Directory::own(&self.local, &self.mls_signer)?;
        let mut packages = Vec::new();
        for account in members {
            if self.store.is_blocked(account)? {
                return Err(Error::Verify);
            }
            let listed = self.devices_of(account, true).await?;
            let fetched = self.key_packages_of(account).await?;
            if fetched.is_empty() || fetched.len() != listed.len() {
                return Err(Error::KeysPending);
            }
            for kp in fetched {
                let d = super::device(kp.leaf_node().credential())?;
                let (_, identity) = listed
                    .iter()
                    .find(|(id, _)| *id == d)
                    .ok_or(Error::Verify)?;
                dir.add(account, identity, &kp)?;
                packages.push(kp);
            }
            self.ensure_sessions(account, &listed).await?;
        }
        self.ensure_private_outbox()?;
        {
            let tx = db(self.store.db_ref().unchecked_transaction())?;
            db(tx.execute(
                "INSERT INTO pg1_creating(g,expires) VALUES(?1,?2)",
                params![g, now_ms() / 1000 + KEPT],
            ))?;
            Start::prepare_with(
                &self.store,
                g,
                &self.local,
                &self.mls_signer,
                &packages,
                |d, k| dir.resolve(d, k),
                policy,
            )?;
            enroll::save(&self.store, g, &dir, title)?;
            for addr in dir.addresses().filter(|(_, d)| *d != self.local.device) {
                Store::write_sessions(&tx, &self.sessions, &addr)?;
            }
            db(tx.commit())?;
        }
        let result = self.resume_private_group(g).await;
        if matches!(result, Err(Error::Server(429)))
            && self.store.secret(&bootstrap::name(g))?.is_some()
        {
            // The very first CREATE was explicitly refused. Do not leave a
            // hidden job that could publish a duplicate after a manual retry.
            // A later resume after an ambiguous failure must still reconcile.
            self.finish_invites(g, true)?;
        } else if matches!(result, Err(Error::Server(404 | 429) | Error::Network))
            && self.has_private_group(g)?
            && self.private_invitations_pending(g)?
        {
            // CREATE succeeded and activated the local checkpoint. Return this
            // group to the caller, with the outstanding invitations visible,
            // rather than inviting a second CREATE with a new group id.
            self.left_waiting(crate::messenger::NETWORK_RETRY_MS);
            return Ok(());
        } else if matches!(result, Err(Error::Network)) || self.late_soon()? {
            self.left_waiting(crate::messenger::NETWORK_RETRY_MS);
        }
        result
    }

    /// Whether someone's invitation from when this device made the group is still open: not sent
    /// yet, or not taken because they haven't accepted this account.
    pub fn private_invitations_pending(&self, g: Id) -> Result<bool> {
        self.ensure_private_outbox()?;
        db(self.store.db_ref().query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key=?1)
             OR EXISTS(SELECT 1 FROM pg1_invites WHERE g=?2 AND expires>?3)",
            params![format!("s.{}", welcome(g)), g, now_ms() / 1000],
            |r| r.get(0),
        ))
    }

    fn ensure_private_outbox(&self) -> Result<()> {
        db(self.store.db_ref().execute_batch(OUTBOX))
    }

    pub(crate) fn private_work(&self) -> Result<Vec<(Id, bool)>> {
        let conn = self.store.db_ref();
        let mut work = vec![];
        for (table, query, creating) in [
            ("pg1_plan", "SELECT g FROM pg1_plan", false),
            ("pg1_creating", "SELECT g FROM pg1_creating", true),
            (
                "pg1_pending",
                "SELECT DISTINCT g FROM pg1_pending WHERE body IS NOT NULL",
                false,
            ),
        ] {
            if db(conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
                [table],
                |r| r.get::<_, bool>(0),
            ))? {
                let mut stmt = db(conn.prepare(query))?;
                for row in db(stmt.query_map([], |r| r.get(0)))? {
                    work.push((db(row)?, creating));
                }
            }
        }
        Ok(work)
    }

    pub(crate) async fn flush_private(&mut self) -> Result<()> {
        let mut failure = self.hand_out_late().await.err();
        for group in self.retry_private_invitations().await? {
            self.private_event(Received::GroupUpdated {
                group,
                title: String::new(),
            });
        }
        for (g, creating) in self.private_work()? {
            let result = if creating {
                self.resume_private_group(g).await
            } else {
                self.sync_and_return(g, true).await.map(|_| ())
            };
            if let Err(e) = result {
                failure = Some(e);
            }
        }
        if let Some(e) = failure {
            return Err(e);
        }
        Ok(())
    }

    fn finish_invites(&self, g: Id, expired: bool) -> Result<()> {
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        if expired {
            db(tx.execute("DELETE FROM pg1_invites WHERE g=?1", [g]))?;
            if !self.has_private_group(g)? {
                db(tx.execute("DELETE FROM pg1_retired WHERE g=?1", [g]))?;
                for key in [
                    bootstrap::name(g),
                    enroll::name(g),
                    format!("group_title.{}", hex(&g)),
                ] {
                    db(tx.execute("DELETE FROM meta WHERE key=?1", [format!("s.{key}")]))?;
                }
            }
        }
        db(tx.execute(
            "DELETE FROM meta WHERE key=?1",
            [format!("s.{}", welcome(g))],
        ))?;
        db(tx.execute("DELETE FROM pg1_creating WHERE g=?1", [g]))?;
        db(tx.commit())
    }

    fn creation_deadline(&self, g: Id) -> Result<Option<u64>> {
        db(self
            .store
            .db_ref()
            .query_row("SELECT expires FROM pg1_creating WHERE g=?1", [g], |r| {
                r.get::<_, u64>(0)
            })
            .optional())
    }

    fn pending_invite(&self, g: Id, d: Id) -> Result<Option<PendingInvite>> {
        db(self
            .store
            .db_ref()
            .query_row(
                "SELECT wire,expires FROM pg1_invites WHERE g=?1 AND device=?2",
                params![g, d],
                |r| Ok((r.get::<_, Option<Vec<u8>>>(0)?, r.get::<_, u64>(1)?)),
            )
            .optional())
    }

    /// Seals one device's invitation and saves it with the session, before it leaves this phone.
    async fn seal_invitation(&mut self, g: Id, to: (Id, Id), packet: &[u8]) -> Result<Vec<u8>> {
        let invite = Invitation::prepare(&self.net, packet).await?.encode()?;
        let mut sessions = self.sessions.clone();
        let sealed = sessions.encrypt(&self.local, &to, &invite)?;
        let access = self.welcome_access(to.0)?;
        let wire = rpc::encode(rpc::WELCOME, to.1, &[&access, &sealed]);
        rpc::Frame::parse(&wire).ok_or(Error::Malformed)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        Store::write_sessions(&tx, &sessions, &to)?;
        if db(tx.execute(
            "UPDATE pg1_invites SET wire=?3 WHERE g=?1 AND device=?2 AND wire IS NULL",
            params![g, to.1, wire],
        ))? != 1
        {
            return Err(Error::Storage);
        }
        db(tx.commit())?;
        self.sessions = sessions;
        Ok(wire)
    }

    pub async fn resume_private_group(&mut self, g: Id) -> Result<()> {
        self.ensure_private_outbox()?;
        let Some(deadline) = self.creation_deadline(g)? else {
            return if self.has_private_group(g)? {
                Ok(())
            } else {
                Err(Error::NoSession)
            };
        };
        if deadline <= now_ms() / 1000 {
            self.finish_invites(g, true)?;
            return Err(Error::Verify);
        }
        let dir = self.private_directory(g)?;
        let title = self.group_title(&g)?;
        if self.store.secret(&bootstrap::name(g))?.is_some() {
            let mut start = Start::load(&self.store, g)?;
            let raw = start
                .publish(&Log(&self.net), &self.local, |d, k| dir.resolve(d, k))
                .await?;
            start.activate_with(
                &self.store,
                &self.local,
                |d, k| dir.resolve(d, k),
                || {
                    self.store.put_secret(&welcome(g), &raw)?;
                    for (_, d) in dir.addresses().filter(|(_, d)| *d != self.local.device) {
                        db(self.store.db_ref().execute(
                            "INSERT INTO pg1_invites(g,device,expires) VALUES(?1,?2,?3)",
                            params![g, d, deadline],
                        ))?;
                    }
                    Ok(())
                },
            )?;
        }
        let Some(raw) = self.store.secret(&welcome(g))? else {
            return Ok(());
        };
        let active = Checkpoint::load(g, &self.store)?;
        let (mut works, mut unable) = (false, Vec::new());
        let me = self.local.device;
        for (a, d) in dir.addresses().filter(|(_, d)| *d != me) {
            let Some((saved, expires)) = self.pending_invite(g, d)? else {
                works = true;
                continue;
            };
            if saved.as_deref().is_some_and(<[u8]>::is_empty) {
                works = true;
                continue; // it goes later, with what else that device couldn't take
            }
            if expires <= now_ms() / 1000 {
                return Err(Error::Verify);
            }
            let first_send = saved.is_none();
            let wire = if let Some(bytes) = saved {
                bytes
            } else {
                let packet =
                    enroll::packet(&active, &self.store, &self.local, &dir, d, &raw, &title)?;
                self.seal_invitation(g, (a, d), &packet).await?
            };
            let sealed = Self::sealed_in(&wire, d)?;
            let answer = if self.store.is_blocked(&a)? {
                Answer::Refused
            } else {
                // The API follows the account registry asynchronously. A new contact may not yet
                // be listed when we deliver their Welcome, so ask once more. The server checks
                // its current policy on every attempt.
                match self.hand_to(a, d, sealed).await? {
                    Answer::Refused if first_send => {
                        self.net.wait_for_directory().await;
                        self.hand_to(a, d, sealed).await?
                    }
                    other => other,
                }
            };
            match answer {
                Answer::Taken => {
                    works = true;
                    db(self.store.db_ref().execute(
                        "DELETE FROM pg1_invites WHERE g=?1 AND device=?2",
                        params![g, d],
                    ))?;
                }
                // They haven't accepted this account yet, and may take weeks. The group is there
                // for everyone else meanwhile.
                Answer::Refused => {
                    works = true;
                    self.invite_later(g, (a, d), sealed, deadline)?;
                }
                Answer::Unable => unable.push((a, d, wire)),
            }
        }
        let made = deadline.saturating_sub(KEPT).saturating_mul(1000);
        if !unable.is_empty() && !works && now_ms().saturating_sub(made) < PATIENCE {
            return Err(Error::Network); // the service may be down
        }
        for (a, d, wire) in unable {
            self.invite_later(g, (a, d), Self::sealed_in(&wire, d)?, deadline)?;
        }
        self.finish_invites(g, false)
    }
}

use super::delivery::{Delivery, Next};
use crate::messenger::Received;
use crate::{messenger::data_row, store::Status};
use songbird_content::schema::{Content, content::Body, data_message::Kind};
use songbird_content::schema::{group_update, receipt_message};
use songbird_types::AccountId;

pub(super) fn content_class(content: &Content) -> super::Class {
    if matches!(&content.body, Some(Body::Data(data)) if matches!(data.kind,Some(Kind::GroupUpdate(_))))
    {
        super::Class::Edit
    } else {
        super::Class::Post
    }
}

/// Whether `content` is worth waking phones that are away: a message, or a call that starts.
/// Everything else (receipts, reactions, votes, edits, deletions, pins, group info) waits for
/// the next wake-up or the app's next look, so that a phone isn't woken to show nothing.
pub(super) fn worth_a_notice(content: &Content) -> bool {
    match &content.body {
        Some(Body::Data(data)) => {
            matches!(&data.kind, Some(Kind::Message(m)) if m.story_id.is_empty())
        }
        Some(Body::Call(call)) => matches!(
            call.kind,
            Some(songbird_content::schema::call_message::Kind::Offer(_))
        ),
        _ => false,
    }
}

impl<N: Net> Messenger<N> {
    // All changes are local to the authenticated group. An event referencing
    // a message from another chat cannot alter that message.
    fn event_target_allowed(&self, g: Id, sender: Id, kind: &Kind) -> Result<bool> {
        let target = match kind {
            Kind::Reaction(r) => r.target.as_ref(),
            Kind::Delete(d) => d.target.as_ref(),
            Kind::PollVote(v) => v.poll.as_ref(),
            Kind::PollClose(c) => c.poll.as_ref(),
            Kind::Edit(e) => {
                let Ok(id) = e.target_message_id.as_slice().try_into() else {
                    return Ok(false);
                };
                return Ok(self
                    .store
                    .message(&sender, &id)?
                    .is_some_and(|row| row.chat == g));
            }
            Kind::Pin(_) => {
                return Ok(self
                    .group_roles(&g)?
                    .may_pin(&AccountId::from_bytes(sender)));
            }
            _ => return Ok(true),
        };
        let Some(t) = target else { return Ok(false) };
        let (Ok(author), Ok(id)) = (
            t.author.as_slice().try_into(),
            t.message_id.as_slice().try_into(),
        ) else {
            return Ok(false);
        };
        Ok(self
            .store
            .message(&author, &id)?
            .is_some_and(|row| row.chat == g))
    }

    fn private_info(
        &self,
        g: Id,
        author: Id,
        u: &songbird_content::schema::GroupUpdate,
    ) -> Result<Received> {
        use group_update::Kind as Update;
        if u.actor != author
            || !self
                .group_roles(&g)?
                .may_edit_info(&AccountId::from_bytes(author))
        {
            return Ok(Received::Nothing);
        }
        let name = match Update::try_from(u.kind) {
            Ok(Update::SettingsChanged) => return self.community_edit(g, author, &u.value),
            Ok(Update::TitleChanged) if !u.value.trim().is_empty() => "group_title",
            Ok(Update::DescriptionChanged) => "group_about",
            Ok(Update::AvatarChanged)
                if u.value.is_empty() || crate::mls::links::parse_photo(&u.value).is_some() =>
            {
                "group_photo"
            }
            _ => return Ok(Received::Nothing),
        };
        self.store
            .put_secret(&format!("{name}.{}", hex(&g)), u.value.as_bytes())?;
        Ok(Received::GroupUpdated {
            group: g,
            title: self.group_title(&g)?,
        })
    }

    pub(super) fn receive_post(
        &self,
        tx: &rusqlite::Transaction<'_>,
        g: Id,
        author: Id,
        id: Id,
        class: super::Class,
        (body, stamp): (&[u8], Option<songbird_proto::envelope::Stamp>),
    ) -> Result<Received> {
        let Ok(opened) = songbird_content::open(body) else {
            return Ok(Received::Nothing);
        };
        let content = &opened.content;
        if content.message_id != id || content_class(content) != class {
            return Ok(Received::Nothing);
        }
        let data = match &content.body {
            Some(Body::Call(msg)) => {
                let Some((call, signal)) =
                    crate::calls::signal_of(msg, content.sent_at_ms, now_ms())
                else {
                    return Ok(Received::Nothing);
                };
                let valid = match &signal {
                    crate::calls::Signal::Offer { group, secret, .. } => {
                        *group == Some(g)
                            && secret.is_empty()
                            && self
                                .group_roles(&g)?
                                .may_start_call(&AccountId::from_bytes(author))
                    }
                    crate::calls::Signal::Hangup => true,
                    _ => false,
                };
                return Ok(if valid {
                    Received::Call {
                        account: author,
                        group: Some(g),
                        call,
                        signal,
                    }
                } else {
                    Received::Nothing
                });
            }
            Some(Body::GroupReceipt(r)) if self.group_sends_receipts(&g) => {
                return self.record_group_receipt(&g, &author, r);
            }
            Some(Body::Data(data)) if data.group_id == g => data,
            _ => return Ok(Received::Nothing),
        };
        match &data.kind {
            Some(Kind::Message(_)) => {
                let (Some(proof), Some(key)) = (stamp, opened.franking_key) else {
                    return Ok(Received::Nothing);
                };
                if !opened.franking_matches(&proof.commitment) {
                    return Ok(Received::Nothing);
                }
                let mine = self.local.account == author;
                // Written on another of this account's devices: the log has it, and its members'
                // receipts, sealed to this device too, say the rest.
                let status = if mine {
                    Status::Sent
                } else {
                    Status::Delivered
                };
                let row = data_row(content, data, g, author, status)?;
                if Store::write_message(tx, &row, !mine)? {
                    if mine && let Some(accounts) = self.group_accounts(&g)? {
                        self.store.set_audience(&author, &id, &accounts)?;
                    }
                    self.store.put_frank(
                        &author,
                        &id,
                        &crate::messenger::stamp_bytes(&proof),
                        &key,
                        &opened.content_bytes,
                    )?;
                    self.queue_group_receipt(
                        &g,
                        &author,
                        &row.id,
                        receipt_message::Kind::Delivered,
                    )?;
                    return Ok(Received::Message(row));
                }
            }
            Some(Kind::GroupUpdate(u)) => return self.private_info(g, author, u),
            Some(kind) if self.event_target_allowed(g, author, kind)? => {
                return Ok(self
                    .apply_event(&g, &author, data, content.sent_at_ms)?
                    .unwrap_or(Received::Nothing));
            }
            _ => {}
        }
        Ok(Received::Nothing)
    }

    pub(crate) fn private_members(
        &self,
        g: Id,
    ) -> Result<(super::Roles, std::collections::HashMap<Id, Id>)> {
        let dir = self.private_directory(g)?;
        let state = Checkpoint::load(g, &self.store)?;
        let view = super::Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        view.issuer(&self.local)?;
        Ok((
            view.roles,
            view.leaves
                .values()
                .map(|(d, a)| (*d, *a.as_bytes()))
                .collect(),
        ))
    }
    /// Account deletion must not erase the only local checkpoint while
    /// other people are in a group. Include archived and locked chats.
    pub async fn private_exit_complete(&self) -> Result<bool> {
        let ids = self.private_group_ids()?;
        // Never silently skip a checkpoint whose chat row disappeared.
        let count:usize=db(self.store.db_ref().query_row(
            "SELECT count(*) FROM meta WHERE length(key)=38 AND key GLOB 's.pg1-*' AND substr(key,7) NOT GLOB '*[^0-9a-f]*'",
            [],|r|r.get(0)))?;
        if ids.len() != count || !self.private_work()?.is_empty() {
            return Ok(false);
        }
        for g in ids {
            let (_, members) = self.private_members(g)?;
            if members.values().any(|a| *a != self.local.account) {
                return Ok(false);
            }
            // Only our devices remain. Confirm the verified roster still
            // matches the current branch before allowing local erasure.
            let state = Checkpoint::load(g, &self.store)?;
            let cp = &state.checkpoint;
            let read = bootstrap::access(&state.provider, &state.group)?;
            let Some(head) = Log(&self.net)
                .request(rpc::encode(rpc::HEAD, g, &[read.as_slice()]))
                .await?
            else {
                return Ok(false);
            };
            let mut r = super::Reader::new(&head);
            if r.u64()? != cp.epoch || r.u64()? != cp.rev {
                return Ok(false);
            }
            r.take(32)?; // winning record digest
            if r.array::<32>()? != cp.read_hash || r.rest() != cp.public.as_flattened() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn private_group_ids(&self) -> Result<Vec<Id>> {
        let mut stmt=db(self.store.db_ref().prepare("SELECT id FROM chats WHERE is_group=1 AND EXISTS(SELECT 1 FROM meta WHERE key='s.pg1-' || lower(hex(chats.id))) ORDER BY last_ms DESC"))?;
        let ids = db(stmt.query_map([], |r| r.get(0)))?;
        db(ids.collect())
    }

    // A linked device can have the chat history before its own
    // admission. Never route that group ID through an account lookup.
    pub(crate) fn known_group_chat(&self, g: Id) -> Result<bool> {
        db(self.store.db_ref().query_row(
            "SELECT EXISTS(SELECT 1 FROM chats WHERE id=?1 AND is_group=1)",
            [g],
            |r| r.get(0),
        ))
    }
    pub fn has_private_group(&self, g: Id) -> Result<bool> {
        db(self.store.db_ref().query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key=?1)",
            [format!("s.{}", Checkpoint::store_key(g))],
            |r| r.get(0),
        ))
    }
    pub async fn sync_private_group(&mut self, g: Id) -> Result<Next> {
        self.sync_and_return(g, false).await
    }
    pub(crate) async fn send_private_post(
        &mut self,
        g: Id,
        content: &Content,
        preview: &str,
    ) -> Result<Id> {
        if self.private_removal_pending(g)?
            || self
                .store
                .secret(&format!("pg1-leaving-{}", hex(&g)))?
                .is_some()
        {
            return Err(Error::Verify);
        }
        let id = content
            .message_id
            .as_slice()
            .try_into()
            .map_err(|_| Error::Malformed)?;
        let row = match &content.body {
            Some(Body::Data(data)) if data.group_id == g => {
                if matches!(data.kind, Some(Kind::Message(_))) {
                    let mut row = data_row(content, data, g, self.local.account, Status::Sending)?;
                    row.text = preview.into();
                    Some(row)
                } else {
                    None
                }
            }
            Some(Body::Call(_)) => None,
            Some(Body::GroupReceipt(r)) if r.group_id == g && self.group_sends_receipts(&g) => None,
            _ => return Err(Error::Verify),
        };
        let key = (content_class(content) == super::Class::Post)
            .then(crate::crypto::random::<32>)
            .transpose()?;
        let (body, _) =
            songbird_content::seal(content, key.map(|k| *k)).map_err(|_| Error::Malformed)?;
        let dir = self.private_directory(g)?;
        let id = Delivery::native(g, &self.store, self.local.account)?.queue_row(
            &self.local,
            &body,
            now_ms() / 1000,
            |d, k| dir.resolve(d, k),
            row.as_ref(),
            Some(id),
        )?;
        match self.sync_private_group(g).await {
            Ok(Next::More) | Err(Error::Network) => {
                self.left_waiting(crate::messenger::NETWORK_RETRY_MS);
            }
            Err(e) => return Err(e),
            _ => {}
        }
        Ok(id)
    }
}
