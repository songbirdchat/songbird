//! Changes of a group's members, and what other members send about theirs. A change this phone
//! makes is carried out by `handout`. All tables are in `SQLCipher`.
use super::{
    AccountId, Advance, Capabilities, Checkpoint, Class, Decrypted, Error, Invitation, Local,
    Reader, Result, Role, Roles, Roster, Zeroizing,
    admission::{self, Applicant, Offer},
    ask::{self, Kind, Own, own_name},
    bootstrap::access,
    delivery::{Next, Transport},
    directory::Directory,
    enroll,
    gap::{self, Empty, Gap},
    keys, leaves,
    review::review_name,
    transport::Log,
};
use crate::{
    crypto::sha256,
    messenger::{Messenger, Net, hex, now_ms},
    store::Store,
};
use openmls::prelude::{OpenMlsProvider as _, tls_codec::Serialize as _};
use rusqlite::params;
use songbird_proto::private_group::{
    ADD_RECORD, MAX_ENTRY, MAX_PROPOSALS, MEMBERS_RECORD, VERSION, rpc, statement, with_sealed,
};

mod again;
mod handout;
mod maintenance;
mod retirement;
use again::again_name;
pub(super) use handout::{Answer, PATIENCE};
use handout::{Packet, Recipe};
type Id = [u8; 16];
#[derive(Clone, Copy)]
pub(crate) enum Change<'a> {
    Add(&'a [Id]),
    Remove(&'a [Id]),
    /// Every device of the account but this one, to invite them again.
    Again(Id),
    Retire(&'a [(Id, Id)]),
    Roles(&'a Roles),
    Link(Option<&'a Offer>),
    Admit(&'a Applicant),
    /// What members asked for.
    Proposals(&'a [&'a [u8]]),
    Refresh,
    Prune(u64),
}
fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}
fn tables(store: &Store) -> Result<()> {
    db(store.db_ref().execute_batch("
    CREATE TABLE IF NOT EXISTS pg1_changes(g BLOB,epoch INTEGER,at_ms INTEGER,actor BLOB,kind INTEGER,people BLOB,PRIMARY KEY(g,epoch));
    CREATE TABLE IF NOT EXISTS pg1_control(g BLOB,echo BLOB,device BLOB,account BLOB,body BLOB,expires INTEGER,
        PRIMARY KEY(g,echo,device));"))?;
    db(store.db_ref().execute_batch(handout::TABLES))?;
    db(store.db_ref().execute_batch(super::client::OUTBOX))?;
    db(store.db_ref().execute(
        "DELETE FROM pg1_control WHERE expires<=?1",
        [now_ms() / 1000],
    ))?;
    Ok(())
}

/// Takes what another member asks the group's admins for.
pub(crate) fn receive_control(
    store: &Store,
    msg: &Decrypted,
    persist: impl FnOnce(&Store, &rusqlite::Transaction<'_>) -> Result<()>,
) -> Result<()> {
    let mut r = Reader::new(&msg.plaintext);
    if r.take(4)? != b"PG1U" {
        return Err(Error::Malformed);
    }
    let g: Id = r.array()?;
    let echo: [u8; 32] = r.array()?;
    let body = r.rest();
    if body.is_empty() || body.len() > MAX_ENTRY {
        return Err(Error::Malformed);
    }
    let state = store
        .secret(&Checkpoint::store_key(g))?
        .and_then(|data| Checkpoint::decode(g, &data).ok())
        .ok_or(Error::Verify)?;
    if !state
        .group
        .members()
        .any(|m| super::device(&m.credential).ok() == Some(msg.device))
    {
        return Err(Error::Verify);
    }
    tables(store)?;
    let tx = db(store.db_ref().unchecked_transaction())?;
    let row = params![
        g,
        echo,
        msg.device,
        msg.account,
        body,
        now_ms() / 1000 + KEPT
    ];
    if db(tx.execute(KEEP, row))? != 1 {
        return Err(Error::Verify);
    }
    persist(store, &tx)?;
    db(tx.commit())
}

/// How long what others ask for is kept (s): the group's log keeps its entries as long.
pub(super) const KEPT: u64 = 30 * 86400;
/// One request of a kind from each device, and not without end.
pub(super) const KEEP: &str = "INSERT OR IGNORE INTO pg1_control
    SELECT ?1,?2,?3,?4,?5,?6 WHERE (SELECT count(*)<1024
        AND coalesce(sum(length(body)),0)+length(?5)<=16777216 FROM pg1_control)";

fn clear(store: &Store, g: Id) -> Result<()> {
    for sql in [
        "DELETE FROM pg1_packet WHERE g=?1",
        "DELETE FROM pg1_plan WHERE g=?1",
    ] {
        db(store.db_ref().execute(sql, [g]))?;
    }
    db(store.db_ref().execute(
        "DELETE FROM meta WHERE key=?1",
        [format!("s.pg1-register-{}", hex(&g))],
    ))?;
    Ok(())
}
fn departed(store: &Store, cp: &Checkpoint, author: Id) -> Result<()> {
    let tx = db(store.db_ref().unchecked_transaction())?;
    retire(store, &tx, cp, author)?;
    db(tx.commit())
}

/// Drop the group's active state inside `tx`. Its chat stays.
pub(super) fn retire(
    store: &Store,
    tx: &rusqlite::Transaction<'_>,
    cp: &Checkpoint,
    author: Id,
) -> Result<()> {
    let g = cp.group;
    clear(store, g)?;
    db(tx.execute("DELETE FROM pg1_retired WHERE g=?1", [g]))?;
    db(tx.execute("DELETE FROM pg1_control WHERE g=?1", [g]))?;
    gap::fail_waiting(tx, g, author)?;
    for k in [
        Checkpoint::store_key(g),
        enroll::name(g),
        review_name(g),
        format!("pg1-age-{}", hex(&g)),
        own_name(g),
        format!("pg1-community-parent-{}", hex(&g)),
        format!("pg1-community-child-{}", hex(&g)),
        format!("pg1-link-{}", hex(&g)),
        format!("pg1-applicants-{}", hex(&g)),
        format!("pg1-shown-{}", hex(&g)),
        format!("group_link.{}", hex(&g)),
        format!("group_link_opts.{}", hex(&g)),
        format!("pg1-grant-{}", hex(&g)),
        format!("pg1-retire-{}", hex(&g)),
        gap::name(g),
        gap::seen_name(g),
        again_name(g),
    ] {
        db(tx.execute("DELETE FROM meta WHERE key=?1", [format!("s.{k}")]))?;
    }
    db(tx.execute(
        "DELETE FROM meta WHERE key=?1",
        [format!("s.pg1-leaving-{}", hex(&g))],
    ))?;
    // A verified Members record advances all three counters by one.
    // Keep only those floors so a replay cannot resurrect a removed device.
    let mut floor = Vec::with_capacity(24);
    for counter in [cp.epoch, cp.rev, cp.seq] {
        floor.extend(counter.checked_add(1).ok_or(Error::Verify)?.to_be_bytes());
    }
    store.put_secret(&format!("pg1-left-{}", hex(&g)), &floor)
}

impl<N: Net> Messenger<N> {
    /// Whether this device has a verified departure marker for the group.
    /// Successful readmission clears the marker in the admission transaction.
    ///
    /// # Errors
    /// Returns a storage error if the local state cannot be read.
    pub fn private_left(&self, g: Id) -> Result<bool> {
        Ok(self
            .store
            .secret(&format!("pg1-left-{}", hex(&g)))?
            .is_some())
    }
    fn decode_directory(&self, g: Id, b: &[u8]) -> Result<Directory> {
        let problem = std::cell::Cell::new(None);
        let dir = Directory::decode(b, |a, d| {
            if d == &self.local.device {
                return (a == &self.local.account).then(|| self.local.identity.public());
            }
            match self.store.devices(a) {
                Ok(list) => list
                    .into_iter()
                    .find(|(device, _)| device == d)
                    .map(|(_, key)| key)
                    // Only bindings retained for the exact old directory.
                    // An Add must still include all the old signing keys.
                    .or_else(|| self.store.retired_binding(g, *a, *d).ok().flatten()),
                Err(e) => {
                    problem.set(Some(e));
                    None
                }
            }
        });
        if let Some(e) = problem.take() {
            return Err(e);
        }
        dir
    }

    /// Follows a change of members with what it brings along, checked against the roster
    /// before it. Answers whether it could: an Add of people whose device lists this device
    /// doesn't have waits for its user (`review.rs`).
    fn apply_control(
        &self,
        g: Id,
        state: &Advance,
        old: &Directory,
        record: &[u8],
    ) -> Result<bool> {
        let own = Own::in_change(&self.store, &state.checkpoint, record)?;
        let state = own.as_ref().unwrap_or(state);
        let cp = &state.checkpoint;
        let add = record.starts_with(ADD_RECORD);
        if !add
            && cp
                .departed(&state.provider, record, |d, k| old.resolve(d, k))
                .is_ok()
        {
            departed(&self.store, cp, self.local.account)?;
            self.private_event(crate::messenger::Received::RemovedFromGroup { group: g });
            return Ok(true);
        }
        let review = review_name(g);
        let sealed = cp.sealed(record)?;
        let mut dir = if add {
            let author = cp.author(&state.provider, record)?;
            let account = old
                .addresses()
                .find_map(|(a, d)| (d == author).then_some(a))
                .ok_or(Error::Verify)?;
            let all = keys::open_joined(state, old, sealed)?;
            match self.decode_directory(g, &all) {
                Ok(dir) => dir,
                Err(Error::Storage) => return Err(Error::Storage),
                Err(_) => {
                    // The Add can have let in someone who asked another member too. Drop the
                    // previews of the group as it was, and poll again after the Add.
                    db(self.store.db_ref().execute(
                        "DELETE FROM meta WHERE key=?1",
                        [format!("s.pg1-applicants-{}", hex(&g))],
                    ))?;
                    let mut held = Zeroizing::new([account, author].concat());
                    held.extend_from_slice(&all);
                    self.store.put_secret(&review, &held)?;
                    return Ok(false);
                }
            }
        } else {
            self.private_directory(g)?
        };
        let next = cp.advance(&state.provider, record, |d, k| dir.resolve(d, k))?;
        let account = next
            .sender
            .and_then(|by| old.addresses().find(|(_, d)| *d == by))
            .ok_or(Error::Verify)?
            .0;
        dir.retain_group(&next.group)?;
        let view = Roster::verify(&next.group, |d, k| dir.resolve(d, k))?;
        let (keys, offer) = if add {
            let before = Roster::verify(&state.group, |d, k| old.resolve(d, k))?;
            let keys = before.load_grant(&self.local, cp.public, &self.store)?;
            (keys, None)
        } else {
            keys::open(&next, &view, &self.local, sealed)?
        };
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        self.log_private_transition(state, &view, account)?;
        next.checkpoint.save(&next.provider, &self.store)?;
        view.save_grant(&self.local, &keys, &self.store)?;
        if !add {
            admission::save(
                &self.store,
                &view.grant(self.local.device, next.checkpoint.public)?,
                offer.as_ref(),
            )?;
        }
        self.store.save_verified_directory(g, &dir)?;
        handout::end_invitations(&tx, g, &dir)?;
        db(tx.execute("DELETE FROM meta WHERE key=?1", [format!("s.{review}")]))?;
        forget_requests(&self.store, &tx, cp)?;
        self.settle_group(&g)?;
        db(tx.commit())?;
        self.private_event(crate::messenger::Received::GroupUpdated {
            group: g,
            title: String::new(),
        });
        Ok(true)
    }

    /// [`Self::read_group`]. If the group turns out to be closed to this device, an invitation
    /// back that came first, and was held until this was known, is taken up.
    pub(super) async fn sync_and_return(&mut self, g: Id, flush: bool) -> Result<Next> {
        tables(&self.store)?;
        // A change that can't go now is no reason not to read.
        let carried = if flush {
            Box::pin(self.carry_out(g)).await
        } else {
            Ok(())
        };
        let next = if carried.is_err() && !self.has_private_group(g)? {
            Next::Idle
        } else {
            self.read_group(g).await?
        };
        carried?;
        if (matches!(next, Next::Missed) || !self.has_private_group(g)?)
            && super::deferred::waiting(&self.store, g, self.local.device)?
        {
            for group in self.retry_private_invitations().await? {
                self.private_event(crate::messenger::Received::GroupUpdated {
                    group,
                    title: String::new(),
                });
            }
        }
        Ok(next)
    }

    /// Reads what is new and writes nothing: what waits to be sent goes at the next
    /// [`Self::refresh_private_group`]. Answers whether there was something.
    ///
    /// # Errors
    /// The network or the store.
    pub async fn look_at_private_group(&self, g: Id) -> Result<bool> {
        let before = Checkpoint::load(g, &self.store)?.checkpoint.seq;
        self.read_and_write(g, false).await?;
        Ok(!self.has_private_group(g)?
            || Checkpoint::load(g, &self.store)?.checkpoint.seq != before)
    }

    /// Reads what is new, and writes this phone's own messages in between.
    pub(super) async fn read_group(&self, g: Id) -> Result<Next> {
        self.read_and_write(g, true).await
    }

    async fn read_and_write(&self, g: Id, writes: bool) -> Result<Next> {
        tables(&self.store)?;
        let delivery = super::delivery::Delivery::native(g, &self.store, self.local.account)?;
        let net = Log(&self.net);
        let (mut submitted, mut refused) = (false, false);
        let mut dir = self.private_directory(g)?;
        let mut reads_on = false;
        // An invitation back that waits for this device to see that it was removed.
        let mut look = super::deferred::waiting(&self.store, g, self.local.device)?;
        for _ in 0..64 {
            let state = Checkpoint::load(g, &self.store)?;
            let cp = &state.checkpoint;
            let key = access(&state.provider, &state.group)?;
            if let Some(record) = net
                .record(
                    g,
                    cp.epoch,
                    cp.seq.checked_add(1).ok_or(Error::Verify)?,
                    &key,
                )
                .await?
            {
                if !std::mem::replace(&mut reads_on, true) {
                    self.no_gap(g)?;
                }
                if record.starts_with(ADD_RECORD) || record.starts_with(MEMBERS_RECORD) {
                    if !self.own_change(g, &record)?
                        && !self.apply_control(g, &state, &dir, &record)?
                    {
                        return Ok(Next::WaitingForGrant);
                    }
                    if !self.has_private_group(g)? {
                        return Ok(Next::Idle);
                    }
                    dir = self.private_directory(g)?;
                } else {
                    let (stamp, inner) = super::delivery::split_receipt(&record)?;
                    let event = delivery.apply_with(
                        inner,
                        |d, k| dir.resolve(d, k),
                        |tx, state, by, sealed| ask::keep(tx, state, &self.local, by, sealed),
                        |tx, author, id, class, body| {
                            self.receive_post(tx, g, author, id, class, (body, stamp))
                        },
                    )?;
                    self.private_event(event);
                }
                (submitted, refused) = (false, false);
                continue;
            }
            match self.empty_place(cp, &key, refused, look).await? {
                Empty::UpToDate => {}
                Empty::Written => continue,
                Empty::Missed => return Ok(Next::Missed),
            }
            look = false;
            if submitted {
                return Err(Error::Network);
            }
            // Catch up and permit removal, but never flush to a revoked device. Only the admins
            // can open a request.
            if !writes || (self.private_removal_pending(g)? && !delivery.asks()?) {
                return Ok(Next::Idle);
            }
            match delivery.next(&self.local, &self.mls_signer, now_ms() / 1000, |d, k| {
                dir.resolve(d, k)
            })? {
                Next::Send(a) => {
                    refused = !net.submit(g, &a).await?;
                    submitted = true;
                }
                Next::Expired(id) => delivery.fail_head(id)?,
                other => return Ok(other),
            }
        }
        Ok(Next::More)
    }
}

fn removal_indices(
    view: &Roster<'_>,
    dir: &Directory,
    local: &Local,
    accounts: &[Id],
) -> Result<Vec<openmls::prelude::LeafNodeIndex>> {
    if accounts.is_empty()
        || accounts.contains(&local.account)
        || accounts
            .iter()
            .any(|a| !dir.addresses().any(|(b, _)| &b == a))
    {
        return Err(Error::Verify);
    }
    let removed = view
        .leaves
        .iter()
        .filter_map(|(i, (_, a))| accounts.contains(a.as_bytes()).then_some(*i))
        .collect::<Vec<_>>();

    Ok(removed)
}

struct Trial {
    request: Vec<u8>,
    echo: [u8; 32],
    state: Advance,
    keys: Capabilities,
    dir: Directory,
    welcome: Option<Zeroizing<Vec<u8>>>,
    offer: Option<Offer>,
    recipe: Recipe,
}

impl Trial {
    /// `state` is the group after the change, still at the place before it.
    fn signed(
        mut state: Advance,
        dir: Directory,
        old: Capabilities,
        (joined, commit): (&[u8], &[u8]),
        welcome: Option<Zeroizing<Vec<u8>>>,
        offer: Option<Offer>,
        recipe: Recipe,
    ) -> Result<Self> {
        let before = &state.checkpoint;
        let keys = if welcome.is_some() {
            None
        } else {
            Some(Capabilities::generate()?)
        };
        let public = keys.as_ref().unwrap_or(&old).public();
        let body = match &keys {
            Some(new) => with_sealed(&keys::seal(&state, &dir, new, offer.as_ref())?, commit),
            None => with_sealed(joined, commit),
        }
        .ok_or(Error::Malformed)?;
        let hash = sha256(&[access(&state.provider, &state.group)?.as_slice()]);
        let link = offer.as_ref().zip(recipe.applicant());
        let class = if welcome.is_some() {
            Class::Add
        } else {
            Class::Members
        };
        let (request, echo) = sign_change(before, &old, class, &hash, &public, link, &body)?;
        let cp = &mut state.checkpoint;
        cp.seq = cp.seq.checked_add(1).ok_or(Error::Verify)?;
        cp.epoch = cp.epoch.checked_add(1).ok_or(Error::Verify)?;
        cp.rev = cp.rev.checked_add(1).ok_or(Error::Verify)?;
        cp.public = public;
        cp.read_hash = hash;
        Ok(Self {
            request,
            echo,
            state,
            keys: keys.unwrap_or(old),
            dir,
            welcome,
            offer,
            recipe,
        })
    }

    /// The same change of members, signed for the place after `before`.
    fn sign_again(&mut self, before: &Checkpoint, old: &Capabilities, body: &[u8]) -> Result<()> {
        let cp = &mut self.state.checkpoint;
        (self.request, self.echo) = sign_change(
            before,
            old,
            Class::Members,
            &cp.read_hash,
            &cp.public,
            None,
            body,
        )?;
        cp.seq = before.seq.checked_add(1).ok_or(Error::Verify)?;
        Ok(())
    }
}

/// The signed request for the place after `before`, and the name of the record it becomes.
fn sign_change(
    before: &Checkpoint,
    old: &Capabilities,
    class: Class,
    hash: &[u8; 32],
    public: &super::Public,
    link: Option<(&Offer, &Applicant)>,
    body: &[u8],
) -> Result<(Vec<u8>, [u8; 32])> {
    let (g, public) = (before.group, public.as_flattened());
    let seq = before.seq.checked_add(1).ok_or(Error::Verify)?;
    let mut input = statement(&g, before.epoch, before.rev, seq, class, body);
    input.extend(hash);
    input.extend(public);
    let sig = old.sign(class, &input)?;
    let rev = before.rev.to_be_bytes();
    let place = [before.epoch.to_be_bytes(), rev, before.seq.to_be_bytes()].concat();
    let (request, echo) = if class == Class::Add {
        let (kind, extra) = match link {
            Some((offer, a)) => (
                rpc::ADMIT,
                admission::admission(g, before.rev, old, offer, a, &input)?,
            ),
            None => (rpc::ADD, Vec::new()),
        };
        (
            rpc::encode(kind, g, &[&place, &sig, hash, public, &extra, body]),
            sha256(&[ADD_RECORD, &rev, hash, &sig, body]),
        )
    } else {
        let proof = old.countersign(&input)?;
        (
            rpc::encode(rpc::MEMBERS, g, &[&place, &sig, hash, public, &proof, body]),
            sha256(&[MEMBERS_RECORD, &rev, hash, &sig, &proof, public, body]),
        )
    };
    rpc::Frame::parse(&request).ok_or(Error::Malformed)?;
    Ok((request, echo))
}

fn roles_commit(
    state: &mut Advance,
    dir: &Directory,
    local: &Local,
    signer: &super::DeviceSigner,
    roles: &Roles,
) -> Result<Vec<u8>> {
    use songbird_groups::roles::{Change as Delta, authorize};
    let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
    let me = AccountId::from_bytes(local.account);
    if view.roles.role(&me) < Role::Admin || roles.links != view.roles.links {
        return Err(Error::Verify);
    }
    let mut delta = Delta::default();
    delta.before.extend(view.leaves.values().map(|(_, a)| *a));
    delta.after.clone_from(&delta.before);
    authorize(&me, &view.roles, roles, &delta).map_err(|_| Error::Verify)?;
    let ext = super::config_with(roles, &view.exclusions)?
        .group_context_extensions()
        .clone();
    let p = &state.provider;
    state.group.set_aad(vec![VERSION, Class::Members.code()]);
    let (commit, _, _) = state
        .group
        .commit_builder()
        .consume_proposal_store(false)
        .propose_group_context_extensions(ext)
        .map_err(|_| Error::Verify)?
        .load_psks(p.storage())
        .map_err(|_| Error::Verify)?
        .build(p.rand(), p.crypto(), signer, |_| true)
        .map_err(|_| Error::Verify)?
        .stage_commit(p)
        .map_err(|_| Error::Verify)?
        .into_messages();
    commit
        .tls_serialize_detached()
        .map_err(|_| Error::Malformed)
}

impl<N: Net> Messenger<N> {
    async fn add_packages(
        &mut self,
        accounts: &[Id],
        dir: &mut Directory,
    ) -> Result<Vec<openmls::prelude::KeyPackage>> {
        let mut packages = Vec::new();
        for a in accounts {
            if self.store.is_blocked(a)? {
                return Err(Error::Verify);
            }
            // An explicit repeat invitation can enroll a newly linked
            // device. Never replace or silently discard an existing leaf.
            let existing: std::collections::BTreeSet<_> = dir
                .addresses()
                .filter_map(|(account, d)| (account == *a).then_some(d))
                .collect();
            if !existing.is_empty() && *a != self.local.account {
                return Err(Error::Verify);
            }
            let list = self.devices_of(a, true).await?;
            let mut missing: std::collections::BTreeSet<_> = list.iter().map(|(d, _)| *d).collect();
            if missing.len() != list.len() || !existing.is_subset(&missing) || existing == missing {
                return Err(Error::Verify);
            }
            // The KeyPackage endpoint excludes the requesting device.
            if *a == self.local.account
                && (!existing.contains(&self.local.device) || !missing.remove(&self.local.device))
            {
                return Err(Error::Verify);
            }
            let kps = self.key_packages_of(a).await?;
            if missing.is_empty() || kps.len() != missing.len() {
                return Err(Error::KeysPending);
            }
            for kp in kps {
                let device = super::device(kp.leaf_node().credential())?;
                if !missing.remove(&device) {
                    return Err(Error::Verify);
                }
                if existing.contains(&device) {
                    continue;
                }
                let (_, ik) = list
                    .iter()
                    .find(|(d, _)| *d == device)
                    .ok_or(Error::Verify)?;
                dir.add(a, ik, &kp)?;
                packages.push(kp);
            }
        }
        Ok(packages)
    }

    /// The devices a change takes out.
    fn leaving(
        &self,
        view: &Roster<'_>,
        dir: &Directory,
        change: Change<'_>,
    ) -> Result<Vec<openmls::prelude::LeafNodeIndex>> {
        match change {
            Change::Retire(targets) => retirement::indices(view, targets),
            Change::Remove(accounts) => removal_indices(view, dir, &self.local, accounts),
            Change::Again(account) => Ok(view
                .leaves
                .iter()
                .filter(|(_, (d, a))| *a.as_bytes() == account && *d != self.local.device)
                .map(|(i, _)| *i)
                .collect()),
            _ => Err(Error::Verify),
        }
    }

    async fn trial(&mut self, g: Id, change: Change<'_>) -> Result<Trial> {
        let mut state = Checkpoint::load(g, &self.store)?;
        let mut dir = self.private_directory(g)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let old = view.load_grant(&self.local, state.checkpoint.public, &self.store)?;
        let me = AccountId::from_bytes(self.local.account);
        let mut welcome = None;
        let mut offer = Offer::load(&self.store, g)?;
        let mut recipe = Recipe::Same;
        let body = match change {
            Change::Link(link) => {
                offer = link.cloned();
                let links = link
                    .map(|o| (&o.link, o.approval))
                    .into_iter()
                    .collect::<Vec<_>>();
                super::joins::replace_links(
                    &mut state.group,
                    &state.provider,
                    &self.mls_signer,
                    &links,
                    |d, k| dir.resolve(d, k),
                )?
            }
            Change::Admit(a) => {
                let o = offer.as_ref().ok_or(Error::Verify)?;
                let (join, companions) = self.stage_applicant(&mut state, &mut dir, o, a).await?;
                welcome = Some(join.welcome);
                recipe = Recipe::Admit(a.clone(), companions);
                join.commit
            }
            Change::Roles(roles) => {
                roles_commit(&mut state, &dir, &self.local, &self.mls_signer, roles)?
            }
            Change::Retire(_) | Change::Remove(_) | Change::Again(_) => {
                let removed = self.leaving(&view, &dir, change)?;
                leaves::remove(
                    &mut state.group,
                    &state.provider,
                    &self.mls_signer,
                    &removed,
                    |d, k| dir.resolve(d, k),
                )?
            }
            Change::Refresh => leaves::refresh_admin(
                &mut state.group,
                &state.provider,
                &self.mls_signer,
                |d, k| dir.resolve(d, k),
            )?,
            Change::Prune(now) => leaves::prune(
                &mut state.group,
                &state.provider,
                &self.mls_signer,
                &self.store,
                now,
                |d, k| dir.resolve(d, k),
            )?,
            Change::Proposals(wires) => leaves::commit(
                &mut state.group,
                &state.provider,
                &self.mls_signer,
                wires,
                |d, k| dir.resolve(d, k),
            )?,
            Change::Add(accounts) => {
                if view.roles.role(&me) < view.roles.policy.add
                    || accounts.is_empty()
                    || accounts.len() > 256
                {
                    return Err(Error::Verify);
                }
                let packages = self.add_packages(accounts, &mut dir).await?;
                let (commit, w) = self.add_commit(&mut state, &packages)?;
                welcome = Some(w);
                recipe = Recipe::Add(packages);
                commit
            }
        };
        self.finish_trial((state, dir), old, &body, welcome, offer, recipe)
    }

    fn add_commit(
        &self,
        state: &mut Advance,
        packages: &[openmls::prelude::KeyPackage],
    ) -> Result<(Vec<u8>, Zeroizing<Vec<u8>>)> {
        state.group.set_aad(vec![VERSION, Class::Add.code()]);
        let (commit, w, _) = state
            .group
            .add_members(&state.provider, &self.mls_signer, packages)
            .map_err(|_| Error::Verify)?;
        let tls = |m: openmls::prelude::MlsMessageOut| {
            m.tls_serialize_detached().map_err(|_| Error::Malformed)
        };
        Ok((tls(commit)?, Zeroizing::new(tls(w)?)))
    }

    /// Applies the commit to the copy in `state` and signs it for the next place.
    fn finish_trial(
        &self,
        (mut state, mut dir): (Advance, Directory),
        old: Capabilities,
        commit: &[u8],
        welcome: Option<Zeroizing<Vec<u8>>>,
        offer: Option<Offer>,
        recipe: Recipe,
    ) -> Result<Trial> {
        let joined = match welcome {
            Some(_) => keys::seal_joined(&state, &dir)?,
            None => Vec::new(),
        };
        state
            .group
            .merge_pending_commit(&state.provider)
            .map_err(|_| Error::Verify)?;
        dir.retain_group(&state.group)?;
        Roster::verify(&state.group, |d, k| dir.resolve(d, k))?.issuer(&self.local)?;
        Trial::signed(state, dir, old, (&joined, commit), welcome, offer, recipe)
    }

    /// Changes the group's members, their roles or its link. On [`Error::Network`] the change is
    /// saved and goes on by itself.
    pub(crate) async fn change_private(&mut self, g: Id, change: Change<'_>) -> Result<()> {
        let initial = Checkpoint::load(g, &self.store)?.checkpoint;
        if !matches!(self.sync_and_return(g, false).await?, Next::Idle)
            || !self.has_private_group(g)?
        {
            return Err(Error::Verify);
        }
        // Never across a change of authority: what was asked for was for the group as it was.
        let cp = Checkpoint::load(g, &self.store)?.checkpoint;
        if (cp.epoch, cp.rev, cp.read_hash, cp.public)
            != (
                initial.epoch,
                initial.rev,
                initial.read_hash,
                initial.public,
            )
        {
            return Err(Error::Server(409));
        }
        if matches!(change, Change::Retire(_)) {
            if db(self.store.db_ref().query_row(
                "SELECT EXISTS(SELECT 1 FROM pg1_plan WHERE g=?1)",
                [g],
                |r| r.get::<_, bool>(0),
            ))? {
                return Err(Error::KeysPending);
            }
        } else if self.private_removal_pending(g)?
            || self.private_work()?.iter().any(|(group, _)| *group == g)
        {
            return Err(Error::KeysPending);
        }
        let trial = self.trial(g, change).await?;
        self.stage_trial(g, &trial).await?;
        self.left_waiting(crate::messenger::NETWORK_RETRY_MS);
        Box::pin(self.carry_out(g)).await
    }
}

/// The group has changed since `cp`: what was asked in it as it was is over.
fn forget_requests(store: &Store, tx: &rusqlite::Transaction<'_>, cp: &Checkpoint) -> Result<()> {
    for kind in [Kind::Proposal, Kind::Retire] {
        db(tx.execute(
            "DELETE FROM pg1_control WHERE g=?1 AND echo=?2",
            params![cp.group, kind.name(cp)],
        ))?;
    }
    Own::over(store, cp.group)
}

impl<N: Net> Messenger<N> {
    pub(crate) async fn private_depart(&mut self, g: Id) -> Result<()> {
        if self.private_gap(g)? == Some(Gap::Certain) {
            // Nobody can act on a request made with the group's old keys. Close the chat here:
            // the others drop a device they haven't heard from for 60 days.
            let state = Checkpoint::load(g, &self.store)?;
            return departed(&self.store, &state.checkpoint, self.local.account);
        }
        if !matches!(self.sync_and_return(g, false).await?, Next::Idle)
            || self.private_work()?.iter().any(|(id, _)| *id == g)
        {
            return Err(Error::Verify);
        }
        if !self.has_private_group(g)? {
            return Ok(());
        }
        self.propose_leaf(g, leaves::Action::Depart).await
    }

    /// Asks the admins to let this device go, or to take a new key for it.
    async fn propose_leaf(&mut self, g: Id, action: leaves::Action) -> Result<()> {
        let state = Checkpoint::load(g, &self.store)?;
        let dir = self.private_directory(g)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let leaves = action == leaves::Action::Depart;
        let admins = ask::admins(&view, &self.local);
        if !admins
            .iter()
            .any(|(a, _)| view.roles.role(&AccountId::from_bytes(*a)) == Role::Owner)
        {
            return Err(Error::Verify);
        }
        // The proposal is kept beside the group, which goes on without it.
        let mut own = Checkpoint::load(g, &self.store)?;
        let wire = leaves::propose(&mut own.group, &own.provider, &self.mls_signer, action)?;
        let marker = format!("pg1-leaving-{}", hex(&g));
        let read_hash = state.checkpoint.read_hash;
        let also = |store: &Store| {
            Own::save(store, &own, &wire)?;
            if leaves {
                store.put_secret(&marker, &read_hash)?;
            }
            Ok(())
        };
        if ask::may_write(&view, &self.local) {
            let to: Vec<Id> = admins.iter().map(|(_, d)| *d).collect();
            let sealed = ask::seal(&state, &to, Kind::Proposal, &wire)?;
            let delivery = super::delivery::Delivery::native(g, &self.store, self.local.account)?;
            let tx = db(self.store.db_ref().unchecked_transaction())?;
            also(&self.store)?;
            delivery.ask(&tx, &self.local, &state, &view, &sealed)?;
            db(tx.commit())?;
            self.left_waiting(crate::messenger::NETWORK_RETRY_MS);
            return self.read_group(g).await.map(|_| ());
        }
        let mut to = Vec::new();
        for (a, d) in admins {
            // Never fetch a stranger's keys for a key of one's own.
            if leaves || (self.sessions.has(&(a, d)) && !self.store.is_blocked(&a)?) {
                to.push((a, d));
            }
        }
        if to.is_empty() {
            return also(&self.store);
        }
        let mut body = b"PG1U".to_vec();
        body.extend(g);
        body.extend(Kind::Proposal.name(&state.checkpoint));
        body.extend(&wire);
        let invite = Invitation::prepare(&self.net, &body).await?.encode()?;
        for (a, d) in &to {
            let peers = self.store.devices(a)?;
            let ik = peers
                .into_iter()
                .find(|(id, _)| id == d)
                .ok_or(Error::Verify)?;
            self.ensure_sessions(a, &[ik]).await?;
        }
        let packets = to
            .into_iter()
            .map(|(account, device)| Packet {
                account,
                device,
                invite: invite.clone(),
            })
            .collect();
        self.seal_packets(g, packets, |store, tx| {
            db(tx.execute(
                "INSERT INTO pg1_plan(g,echo,made,expires) VALUES(?1,?2,?3,?4)",
                params![
                    g,
                    Kind::Proposal.name(&state.checkpoint),
                    now_ms(),
                    now_ms() / 1000 + KEPT
                ],
            ))?;
            also(store)
        })?;
        self.left_waiting(crate::messenger::NETWORK_RETRY_MS);
        Box::pin(self.carry_out(g)).await
    }

    /// Makes the changes that members asked for, as many at once as fit. Answers whether there
    /// was anything to do.
    async fn grant_requests(&mut self, state: &Advance) -> Result<bool> {
        let cp = &state.checkpoint;
        let (g, key) = (cp.group, Kind::Proposal.name(cp));
        let asked: Vec<(Id, Id, Vec<u8>)> = {
            let mut stmt = db(self.store.db_ref().prepare(
                "SELECT device,account,body FROM pg1_control WHERE g=?1 AND echo=?2
                 ORDER BY rowid LIMIT ?3",
            ))?;
            let rows = db(stmt.query_map(params![g, key, MAX_PROPOSALS], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            }))?;
            db(rows.collect())?
        };
        if asked.is_empty() {
            return Ok(false);
        }
        let dir = self.private_directory(g)?;
        let mut good: Vec<&[u8]> = Vec::new();
        for (device, account, wire) in &asked {
            let state = Checkpoint::load(g, &self.store)?;
            if check_proposal(state, &dir, &self.local, *device, *account, wire).is_ok() {
                good.push(wire);
            } else {
                db(self.store.db_ref().execute(
                    "DELETE FROM pg1_control WHERE g=?1 AND echo=?2 AND device=?3",
                    params![g, key, device],
                ))?;
            }
        }
        let Some(first) = good.first().copied() else {
            return Ok(true);
        };
        match self.change_private(g, Change::Proposals(&good)).await {
            // Each is fine, and not all of them together: the last two owners both leave.
            Err(Error::Verify) if good.len() > 1 && self.plan_is_free(g)? => {
                self.change_private(g, Change::Proposals(&[first])).await?;
            }
            other => other?,
        }
        Ok(true)
    }

    fn plan_is_free(&self, g: Id) -> Result<bool> {
        Ok(self.has_private_group(g)? && !self.private_work()?.iter().any(|(id, _)| *id == g))
    }

    /// Read one bounded batch, then handle a departure or key update.
    /// Only an administrator can publish the corresponding fresh permissions.
    pub async fn refresh_private_group(&mut self, g: Id) -> Result<bool> {
        let before = Checkpoint::load(g, &self.store)?.checkpoint;
        let gap = self.private_gap(g)?;
        let outcome = self.sync_and_return(g, false).await?;
        if !self.has_private_group(g)? {
            return Ok(true);
        }
        if matches!(outcome, Next::Missed) {
            // Joined again just now, or found out just now.
            return Ok(self.private_gap(g)? != gap);
        }
        let state = Checkpoint::load(g, &self.store)?;
        let cp = &state.checkpoint;
        let changed = before.seq != cp.seq;
        if !matches!(outcome, Next::Idle) {
            return Ok(changed);
        }
        if let Some(rotated) = self.process_retirements(&state).await? {
            return Ok(changed || rotated);
        }
        if let Some(leaving) = self.store.secret(&format!("pg1-leaving-{}", hex(&g)))? {
            if leaving.as_slice() != cp.read_hash {
                self.private_depart(g).await?;
            }
            return Ok(changed);
        }
        if self.finish_again(g).await? {
            return Ok(true);
        }
        if self.grant_requests(&state).await? || self.maintain_leaves(&state).await? {
            return Ok(true);
        }
        Ok(self.poll_applicants(g).await? || changed)
    }
}
fn check_proposal(
    mut state: Advance,
    dir: &Directory,
    local: &Local,
    d: Id,
    a: Id,
    wire: &[u8],
) -> Result<()> {
    use openmls::prelude::{Proposal, Sender};
    leaves::accept(&mut state.group, &state.provider, wire, |id, k| {
        dir.resolve(id, k)
    })?;
    let view = Roster::verify(&state.group, |id, k| dir.resolve(id, k))?;
    let q = state
        .group
        .pending_proposals()
        .next()
        .ok_or(Error::Verify)?;
    let Sender::Member(index) = q.sender() else {
        return Err(Error::Verify);
    };
    if !(matches!(q.proposal(),Proposal::Remove(r) if r.removed()==*index)
        || matches!(q.proposal(), Proposal::Update(_)))
        || view.leaves.get(index) != Some(&(d, AccountId::from_bytes(a)))
        || view.roles.role(&AccountId::from_bytes(local.account)) < Role::Admin
    {
        return Err(Error::Verify);
    }
    Ok(())
}

// Local journal codes only. Wire kinds are nonnegative. Older readers already
// use the generic change description for a journal code they don't recognize.
const LINK_UPDATED: i32 = -1;
const LINK_REVOKED: i32 = -2;

// Keep only changes observed by this device. Both paths call this inside
// the checkpoint transaction after verifying the winning control record.
impl<N: Net> Messenger<N> {
    fn log_private_transition(&self, before: &Advance, next: &Roster<'_>, actor: Id) -> Result<()> {
        use songbird_content::schema::group_update::Kind;
        use std::collections::BTreeSet;
        let g = before.checkpoint.group;
        let dir = self.private_directory(g)?;
        let prior = Roster::verify(&before.group, |d, k| dir.resolve(d, k))?;
        let accounts = |view: &Roster<'_>| {
            view.leaves
                .values()
                .map(|(_, a)| *a.as_bytes())
                .collect::<BTreeSet<_>>()
        };
        let old = accounts(&prior);
        let new = accounts(next);
        let (kind, people): (_, Vec<Id>) = if new.len() > old.len() {
            (Kind::MembersAdded, new.difference(&old).copied().collect())
        } else if new.len() < old.len() {
            (
                Kind::MembersRemoved,
                old.difference(&new).copied().collect(),
            )
        } else if prior.roles.explicit != next.roles.explicit {
            (
                Kind::RoleChanged,
                new.into_iter()
                    .filter(|a| {
                        let id = AccountId::from_bytes(*a);
                        prior.roles.role(&id) != next.roles.role(&id)
                    })
                    .collect(),
            )
        } else if prior.roles != next.roles {
            (Kind::SettingsChanged, vec![])
        } else {
            return Ok(());
        };
        let conn = self.store.db_ref();
        db(conn.execute(
            "INSERT INTO pg1_changes(g,epoch,at_ms,actor,kind,people) VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                g,
                before.checkpoint.epoch,
                now_ms(),
                actor,
                if kind == Kind::SettingsChanged && prior.roles.links != next.roles.links {
                    if next.roles.links.is_empty() {
                        LINK_REVOKED
                    } else {
                        LINK_UPDATED
                    }
                } else {
                    i32::from(kind)
                },
                people.as_flattened()
            ],
        ))?;
        db(conn.execute("DELETE FROM pg1_changes WHERE g=?1 AND epoch < (SELECT epoch FROM pg1_changes WHERE g=?1 ORDER BY epoch DESC LIMIT 1 OFFSET 255)",[g]))?;
        Ok(())
    }

    pub(crate) fn private_changes(&self, g: Id) -> Result<Vec<crate::mls::client::LoggedChange>> {
        use crate::mls::client::LoggedChange;
        tables(&self.store)?;
        let mut stmt = db(self.store.db_ref().prepare(
            "SELECT epoch,at_ms,actor,kind,people FROM pg1_changes WHERE g=?1 ORDER BY epoch",
        ))?;
        let entries = db(stmt.query_map([g], |r| {
            use crate::mls::client::LinkChange;
            use songbird_content::schema::group_update::Kind;
            let people: Vec<u8> = r.get(4)?;
            let (kind, link_change) = match r.get::<_, i32>(3)? {
                LINK_UPDATED => (Kind::SettingsChanged, Some(LinkChange::Updated)),
                LINK_REVOKED => (Kind::SettingsChanged, Some(LinkChange::Revoked)),
                code => (Kind::try_from(code).unwrap_or_default(), None),
            };
            Ok(LoggedChange {
                epoch: r.get(0)?,
                at_ms: r.get(1)?,
                actor: r.get(2)?,
                kind,
                link_change,
                subjects: people.as_chunks::<16>().0.to_vec(),
            })
        }))?;
        db(entries.collect())
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "synthetic phones"
)]
mod tests;
