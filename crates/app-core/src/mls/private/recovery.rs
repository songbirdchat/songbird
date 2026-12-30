//! Check the correction against the last locally verified slot. Never let a
//! server-supplied cursor select the checkpoint or skip unverified entries.
use super::{Class, Error, Public, Reader, Result};
use songbird_keys::ed25519_verify;
use songbird_proto::private_group::{KEYS, MAX_ENTRY, REPAIR};

pub struct Checkpoint {
    pub group: [u8; 16],
    pub epoch: u64,
    pub rev: u64,
    pub seq: u64,
    pub read_hash: [u8; 32],
    pub public: Public,
}
impl std::fmt::Debug for Checkpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Checkpoint([redacted])")
    }
}

/// The signed range is a quarantine instruction. Merge only after checking
/// the MLS operation, its sender and the staged exporter's read hash.
pub struct Correction<'a> {
    pub through: u64,
    pub rev: u64,
    pub original: [u8; 32],
    pub commit: &'a [u8],
    pub read_hash: [u8; 32],
    pub public: Public,
}
impl std::fmt::Debug for Correction<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Correction([redacted])")
    }
}

impl Checkpoint {
    pub fn repair<'a>(&self, record: &'a [u8]) -> Result<Correction<'a>> {
        if record.len() > MAX_ENTRY + 1024 {
            return Err(Error::Malformed);
        }
        let (input, proofs) = record
            .split_at_checked(record.len().checked_sub(128).ok_or(Error::Malformed)?)
            .ok_or(Error::Malformed)?;
        let mut r = Reader::new(input);
        if r.take(REPAIR.len())? != REPAIR
            || r.array()? != self.group
            || r.u64()? != self.epoch
            || r.u64()? != self.seq.checked_add(1).ok_or(Error::Verify)?
            || r.u64()? <= self.epoch
        {
            return Err(Error::Verify);
        }
        let rev = r.u64()?.checked_add(1).ok_or(Error::Verify)?;
        let through = r.u64()?;
        if rev <= self.rev
            || through <= self.seq
            || through > i64::MAX.unsigned_abs()
            || rev > i64::MAX.unsigned_abs()
            || r.array()? != self.read_hash
        {
            return Err(Error::Verify);
        }
        let original = r.array()?;
        r.take(32)?; // registry winner, covered by both signatures
        let read_hash = r.array()?;
        if read_hash == self.read_hash || read_hash == [0; 32] {
            return Err(Error::Verify);
        }
        let mut public = [[0; 32]; KEYS];
        for key in &mut public {
            *key = r.array()?;
        }
        let commit = r.rest();
        let [_, _, _, members, _, admin] = self.public;
        let mut signatures = Reader::new(proofs);
        if !Class::Members.matches(&self.group, self.epoch, commit)
            || !ed25519_verify(&members, input, &signatures.array()?)
            || !ed25519_verify(&admin, input, &signatures.array()?)
        {
            return Err(Error::Verify);
        }
        for (i, key) in public.iter().enumerate() {
            if self.public.contains(key)
                || public.iter().take(i).any(|p| p == key)
                || !songbird_keys::ed25519_public_key_ok(key)
            {
                return Err(Error::Verify);
            }
        }
        Ok(Correction {
            through,
            rev,
            original,
            commit,
            read_hash,
            public,
        })
    }
}

use crate::{crypto::sha256, mls::DeviceProvider, store::Store};
use openmls::prelude::{
    GroupId, MlsGroup, MlsMessageIn, ProcessedMessageContent, tls_codec::Deserialize as _,
};
use openmls_traits::OpenMlsProvider as _;
use songbird_proto::private_group::{
    ADD_RECORD, ASK_RECORD, EDIT_RECORD, MEMBERS_RECORD, POST_RECORD, VOID, split_sealed,
    statement, unbundle,
};
use songbird_types::AccountId;
use zeroize::Zeroizing;

/// A verified independent copy. Save this state and the application event
/// before acknowledging. Never swap in a failed trial's ratchet state.
pub struct Advance {
    pub provider: DeviceProvider,
    pub group: MlsGroup,
    pub checkpoint: Checkpoint,
    pub(super) sender: Option<[u8; 16]>,
    pub event: Option<(Class, Zeroizing<Vec<u8>>)>,
}
impl std::fmt::Debug for Advance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Advance([redacted])")
    }
}

struct Transition<'a> {
    /// The commit, with the proposal it refers to if it has one.
    record: &'a [u8],
    /// What the members need to follow it. Empty in the Add that makes a group.
    sealed: &'a [u8],
    class: Class,
    next: Checkpoint,
}

fn public_keys(r: &mut Reader<'_>, old: &Public) -> Result<Public> {
    let mut keys = [[0; 32]; KEYS];
    for key in &mut keys {
        *key = r.array()?;
    }
    for (i, key) in keys.iter().enumerate() {
        if old.contains(key)
            || keys.iter().take(i).any(|p| p == key)
            || !songbird_keys::ed25519_public_key_ok(key)
        {
            return Err(Error::Verify);
        }
    }
    Ok(keys)
}

impl Checkpoint {
    pub(super) fn verify_echo(&self, record: &[u8]) -> Result<()> {
        self.transition(record).map(|_| ())
    }
    /// What the change `record` brings along for the members.
    pub(super) fn sealed<'a>(&self, record: &'a [u8]) -> Result<&'a [u8]> {
        Ok(self.transition(record)?.sealed)
    }
    /// What members asked for, that the change `record` does.
    pub(super) fn proposals<'a>(&self, record: &'a [u8]) -> Result<Vec<&'a [u8]>> {
        let change = self.transition(record)?.record;
        Ok(unbundle(change).map_or_else(Vec::new, |(proposals, _)| proposals))
    }
    /// The device that made the change `record`. Only its signature is checked, not the change.
    pub(super) fn author(&self, current: &DeviceProvider, record: &[u8]) -> Result<[u8; 16]> {
        let t = self.transition(record)?;
        let provider = DeviceProvider::restore(&current.snapshot()?)?;
        let mut group = self.checked_group(&provider)?;
        let wire = MlsMessageIn::tls_deserialize_exact(t.record)
            .map_err(|_| Error::Malformed)?
            .try_into_protocol_message()
            .map_err(|_| Error::Malformed)?;
        let processed = group
            .process_message(&provider, wire)
            .map_err(|_| Error::Verify)?;
        super::device(processed.credential())
    }
    fn transition<'a>(&self, record: &'a [u8]) -> Result<Transition<'a>> {
        let seq = self.seq.checked_add(1).ok_or(Error::Verify)?;
        let epoch = self.epoch.checked_add(1).ok_or(Error::Verify)?;
        if record.starts_with(REPAIR) {
            let c = self.repair(record)?;
            let (sealed, change) = split_sealed(c.commit).ok_or(Error::Malformed)?;
            return Ok(Transition {
                record: change,
                sealed,
                class: Class::Members,
                next: Self {
                    group: self.group,
                    epoch,
                    rev: c.rev,
                    seq: c.through,
                    read_hash: c.read_hash,
                    public: c.public,
                },
            });
        }
        let mut r = Reader::new(record);
        let class = match r.take(4)? {
            x if x == ADD_RECORD => Class::Add,
            x if x == MEMBERS_RECORD => Class::Members,
            x if x == POST_RECORD => Class::Post,
            x if x == EDIT_RECORD => Class::Edit,
            x if x == ASK_RECORD => Class::Ask,
            _ => return Err(Error::Malformed),
        };
        let [post, edit, add, members, ask, admin] = self.public;
        let mut next = Self { seq, ..*self };
        let membership = matches!(class, Class::Add | Class::Members);
        if membership {
            if r.u64()? != self.rev {
                return Err(Error::Verify);
            }
            next.epoch = epoch;
            next.rev = self.rev.checked_add(1).ok_or(Error::Verify)?;
            next.read_hash = r.array()?;
            if next.read_hash == self.read_hash {
                return Err(Error::Verify);
            }
        }
        let signature = r.array()?;
        let approval = if class == Class::Members {
            let proof = r.array()?;
            next.public = public_keys(&mut r, &self.public)?;
            Some(proof)
        } else {
            None
        };
        let body = r.rest();
        if !class.matches(&self.group, self.epoch, body) {
            return Err(Error::Verify);
        }
        let mut input = statement(&self.group, self.epoch, self.rev, seq, class, body);
        if membership {
            input.extend(next.read_hash);
            input.extend(next.public.as_flattened());
        }
        let key = match class {
            Class::Post => post,
            Class::Edit => edit,
            Class::Add => add,
            Class::Members => members,
            Class::Ask => ask,
        };
        if !ed25519_verify(&key, &input, &signature)
            || approval.is_some_and(|s| !ed25519_verify(&admin, &input, &s))
        {
            return Err(Error::Verify);
        }
        let (sealed, record) = match class {
            Class::Add | Class::Members => split_sealed(body).unwrap_or((&[], body)),
            _ => (&[][..], body),
        };
        Ok(Transition {
            record,
            sealed,
            class,
            next,
        })
    }

    fn void(&self, record: &[u8]) -> Result<Self> {
        let mut r = Reader::new(record);
        let seq = self.seq.checked_add(1).ok_or(Error::Verify)?;
        let rev = self.rev.checked_add(1).ok_or(Error::Verify)?;
        if r.take(VOID.len())? != VOID
            || r.array()? != self.group
            || r.u64()? != self.epoch.checked_add(1).ok_or(Error::Verify)?
            || r.u64()? != rev
            || r.u64()? != seq
        {
            return Err(Error::Verify);
        }
        r.take(32)?;
        if r.array()? != self.read_hash {
            return Err(Error::Verify);
        }
        let signature = r.array()?;
        r.finish()?;
        let [.., admin] = self.public;
        let input = record
            .get(..record.len().saturating_sub(64))
            .ok_or(Error::Malformed)?;
        if !ed25519_verify(&admin, input, &signature) {
            return Err(Error::Verify);
        }
        Ok(Self {
            seq,
            rev: rev.checked_add(1).ok_or(Error::Verify)?,
            ..*self
        })
    }

    fn checked_group(&self, provider: &DeviceProvider) -> Result<MlsGroup> {
        let group = MlsGroup::load(provider.storage(), &GroupId::from_slice(&self.group))
            .map_err(|_| Error::Storage)?
            .ok_or(Error::Storage)?;
        if group.epoch().as_u64() != self.epoch
            || group.pending_commit().is_some()
            || !group.is_active()
        {
            return Err(Error::Verify);
        }
        let read = Zeroizing::new(
            group
                .export_secret(
                    provider.crypto(),
                    "songbird private group read v1",
                    &self.group,
                    16,
                )
                .map_err(|_| Error::Verify)?,
        );
        if self.read_hash != sha256(&[&read]) {
            return Err(Error::Verify);
        }
        Ok(group)
    }

    // Process the referenced proposals before their commit. The author of one already
    // has the exact proposal in local storage and cannot decrypt its own frame.
    fn process(
        provider: &DeviceProvider,
        group: &mut MlsGroup,
        t: &Transition<'_>,
        resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
    ) -> Result<openmls::prelude::ProcessedMessage> {
        let (proposals, frame) = unbundle(t.record).unwrap_or((Vec::new(), t.record));
        let mut asked = std::collections::BTreeSet::new();
        for proposal in proposals {
            let reference = super::leaves::reference(group, provider, proposal, &resolve)?;
            if !asked.insert(reference) {
                return Err(Error::Verify);
            }
        }
        let wire = MlsMessageIn::tls_deserialize_exact(frame)
            .map_err(|_| Error::Malformed)?
            .try_into_protocol_message()
            .map_err(|_| Error::Malformed)?;
        let processed = group
            .process_message(provider, wire)
            .map_err(|_| Error::Verify)?;
        super::Roster::verify(group, &resolve)?.authorize(t.class, &processed, &resolve)?;
        if let ProcessedMessageContent::StagedCommitMessage(c) = processed.content() {
            // Exactly those that came along.
            for q in c.queued_proposals() {
                if q.sender() != processed.sender()
                    && !asked.remove(q.proposal_reference_ref().as_slice())
                {
                    return Err(Error::Verify);
                }
            }
            if !asked.is_empty() {
                return Err(Error::Verify);
            }
        }
        Ok(processed)
    }

    /// A deletion flow must collect a verified removal for every local group
    /// before erasing the corresponding provider and revoking the device.
    pub fn departed(
        &self,
        current: &DeviceProvider,
        record: &[u8],
        resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
    ) -> Result<()> {
        if record.len() > MAX_ENTRY + 1024 {
            return Err(Error::Malformed);
        }
        let t = self.transition(record)?;
        let provider = DeviceProvider::restore(&current.snapshot()?)?;
        let mut group = self.checked_group(&provider)?;
        let processed = Self::process(&provider, &mut group, &t, resolve)?;
        match processed.content() {
            ProcessedMessageContent::StagedCommitMessage(c) if c.self_removed() => Ok(()),
            _ => Err(Error::Verify),
        }
    }

    /// Validate one received slot on a copy. Missing records require retry
    /// or re-invitation, never an unverified jump to the service head.
    pub fn advance(
        &self,
        current: &DeviceProvider,
        record: &[u8],
        resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
    ) -> Result<Advance> {
        if record.is_empty() || record.len() > MAX_ENTRY + 1024 {
            return Err(Error::Malformed);
        }
        let provider = DeviceProvider::restore(&current.snapshot()?)?;
        let mut group = self.checked_group(&provider)?;
        if record.starts_with(VOID) {
            return Ok(Advance {
                provider,
                group,
                checkpoint: self.void(record)?,
                sender: None,
                event: None,
            });
        }
        let t = self.transition(record)?;
        let processed = match Self::process(&provider, &mut group, &t, &resolve) {
            // Everyone in the group has the key for this, so what is wrong with it must not
            // keep anyone from reading on. It changes nothing: go past it, with the group as
            // it was.
            Err(_) if t.class == Class::Ask => {
                let provider = DeviceProvider::restore(&current.snapshot()?)?;
                let group = self.checked_group(&provider)?;
                return Ok(Advance {
                    provider,
                    group,
                    checkpoint: t.next,
                    sender: None,
                    event: None,
                });
            }
            other => other?,
        };
        let sender = Some(super::device(processed.credential())?);
        let event = match processed.into_content() {
            ProcessedMessageContent::StagedCommitMessage(c) => {
                if c.self_removed() {
                    return Err(Error::Verify);
                }
                group
                    .merge_staged_commit(&provider, *c)
                    .map_err(|_| Error::Verify)?;
                t.next.checked_group(&provider)?;
                super::Roster::verify(&group, resolve)?;
                None
            }
            ProcessedMessageContent::ApplicationMessage(m) => {
                Some((t.class, Zeroizing::new(m.into_bytes())))
            }
            _ => return Err(Error::Verify),
        };
        Ok(Advance {
            provider,
            group,
            checkpoint: t.next,
            sender,
            event,
        })
    }

    pub(super) fn store_key(group: [u8; 16]) -> String {
        // Only used as a key inside SQLCipher.
        format!("pg1-{:032x}", u128::from_be_bytes(group))
    }

    /// One encrypted local record for the provider and its verified cursor.
    /// The provider belongs exclusively to this isolated group.
    pub fn save(&self, provider: &DeviceProvider, store: &Store) -> Result<()> {
        store.put_secret(&Self::store_key(self.group), &self.encode(provider)?)
    }

    pub(super) fn encode(&self, provider: &DeviceProvider) -> Result<Zeroizing<Vec<u8>>> {
        self.checked_group(provider)?;
        let mut data = Zeroizing::new(vec![songbird_proto::private_group::VERSION]);
        data.extend(self.group);
        data.extend(self.epoch.to_be_bytes());
        data.extend(self.rev.to_be_bytes());
        data.extend(self.seq.to_be_bytes());
        data.extend(self.read_hash);
        data.extend(self.public.as_flattened());
        data.extend_from_slice(&provider.snapshot()?);
        Ok(data)
    }

    pub fn load(group: [u8; 16], store: &Store) -> Result<Advance> {
        let data = store
            .secret(&Self::store_key(group))?
            .ok_or(Error::Storage)?;
        Self::decode(group, &data)
    }

    pub(crate) fn decode(group: [u8; 16], data: &[u8]) -> Result<Advance> {
        let mut r = Reader::new(data);
        if r.u8()? != songbird_proto::private_group::VERSION || r.array()? != group {
            return Err(Error::Storage);
        }
        let checkpoint = Self {
            group,
            epoch: r.u64()?,
            rev: r.u64()?,
            seq: r.u64()?,
            read_hash: r.array()?,
            public: public_keys(&mut r, &[[0; 32]; KEYS])?,
        };
        let provider = DeviceProvider::restore(r.rest())?;
        let group = checkpoint.checked_group(&provider)?;
        Ok(Advance {
            provider,
            group,
            checkpoint,
            sender: None,
            event: None,
        })
    }
}
