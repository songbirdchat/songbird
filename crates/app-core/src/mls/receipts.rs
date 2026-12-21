//! Receipts in groups (PROTOCOL §5.6).
//!
//! A member's delivered, read and played receipts for a group's messages go **into the group**,
//! as one MLS message (sealed under the group access key), never pairwise to the
//! message's author: receipts converging on one account right after a sealed group message
//! would name its author to the server (Brigham and Hopper, "No safety in numbers", 2023,
//! arXiv 2305.09799), which hides. Inside, each author's receipts are sealed to that
//! author's devices with a one-time X25519 key, so the other members see only that a receipt
//! went, as they would see any group message.
//!
//! - **Small groups only** (`songbird_groups::tiers`): above 32 people every receipt would be
//!   fanned out to over a thousand devices; there, and in channels, none are sent.
//! - **Kept until sent**: queued in the store as the message is saved (or read, or played) and
//! sent with the 1:1 receipts of  (soon after a delivery, on connecting, each minute);
//!   one group message carries everything waiting for that group.

use std::collections::BTreeSet;

use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use prost::Message as _;
use songbird_content::schema::{
    Content, GroupReceipt, GroupReceiptBatch, ReceiptMessage, SealedReceipts, content::Body,
    receipt_message::Kind,
};
use songbird_groups::tiers::{self, Tier};
use zeroize::Zeroizing;

use crate::crypto::{X25519Pair, hkdf, random};
use crate::messenger::{Messenger, Net, Received, now_ms};
use crate::store::Status;
use crate::{Error, Result};

/// The label of a part's key.
const INFO: &[u8] = b"songbird.v1/group-receipt";
/// The most receipts one group message carries; the rest go in the next.
const PER_MESSAGE: usize = 256;

impl<N: Net> Messenger<N> {
    /// The receipt rule for this device in group `gid` (`None`: not a group of this device's).
    /// A group whose accounts aren't all named yet counts its devices: never fewer people.
    pub(crate) fn group_receipt_rule(&self, gid: &[u8; 16]) -> Option<tiers::Receipts> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid).ok()? {
            let (roles, devices) = self.private_members(*gid).ok()?;
            let people = devices.into_values().collect::<BTreeSet<_>>().len();
            return Some(tiers::receipts(Tier::of(&roles.policy, people)));
        }
        let group = self.load_group(gid).ok()?;
        let people = match self.group_accounts(gid) {
            Ok(Some(accounts)) => accounts.len(),
            _ => group.members().count(),
        };
        let tier = match songbird_groups::ds::roles_in(group.extensions()) {
            Ok(roles) => Tier::of(&roles.policy, people),
            Err(_) if people <= tiers::SMALL_GROUP => Tier::Small,
            Err(_) => Tier::Large,
        };
        Some(tiers::receipts(tier))
    }

    /// Whether members of group `gid` send each other receipts: small groups only, never a
    /// channel.
    pub fn group_sends_receipts(&self, gid: &[u8; 16]) -> bool {
        self.group_receipt_rule(gid).is_some_and(|r| r.delivered)
    }

    /// Keeps a receipt for `author`'s message `id` in group `gid`, to go with
    /// [`Self::flush_receipts`], when the group's tier sends that kind (none for this account's
    /// own messages).
    pub(crate) fn queue_group_receipt(
        &self,
        gid: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
        kind: Kind,
    ) -> Result<()> {
        if *author == self.local.account {
            return Ok(());
        }
        let Some(rule) = self.group_receipt_rule(gid) else {
            return Ok(());
        };
        let sends = match kind {
            Kind::Delivered => rule.delivered,
            Kind::Read | Kind::Played => rule.read,
            Kind::Unspecified => false,
        };
        if !sends {
            return Ok(());
        }
        let mut pending = self.waiting_group_receipts()?;
        queue::push(
            &mut pending,
            queue::Entry {
                group: *gid,
                author: *author,
                id: *id,
                kind,
            },
        );
        self.store.put_secret(queue::KEY, &queue::encode(&pending))
    }

    fn waiting_group_receipts(&self) -> Result<Vec<queue::Entry>> {
        Ok(queue::decode(
            self.store
                .secret(queue::KEY)?
                .as_ref()
                .map(|v| v.as_slice()),
        ))
    }

    /// Whether group receipts wait to go.
    pub(crate) fn group_receipts_waiting(&self) -> Result<bool> {
        Ok(!self.waiting_group_receipts()?.is_empty())
    }

    /// Sends the group receipts waiting: one group message per group (more past
    /// [`PER_MESSAGE`]). Those for a group this device left, or the server refused, are dropped;
    /// a network failure keeps the rest for the next call.
    pub(crate) async fn flush_group_receipts(&mut self) -> Result<()> {
        let mut pending = self.waiting_group_receipts()?;
        let mut result = Ok(());
        while let Some(gid) = pending.first().map(|e| e.group) {
            let batch: Vec<queue::Entry> = pending
                .iter()
                .filter(|e| e.group == gid)
                .take(PER_MESSAGE)
                .copied()
                .collect();
            match self.send_group_receipts(&gid, &batch).await {
                Err(Error::Network) => {
                    result = Err(Error::Network);
                    break;
                }
                Err(e) => log::info!("group receipts were dropped: {e}"),
                Ok(()) => {}
            }
            pending.retain(|e| !batch.contains(e));
            self.store
                .put_secret(queue::KEY, &queue::encode(&pending))?;
        }
        result
    }

    /// One group message with `entries`' receipts, each author's part sealed to their devices.
    async fn send_group_receipts(
        &mut self,
        gid: &[u8; 16],
        entries: &[queue::Entry],
    ) -> Result<()> {
        let devices: BTreeSet<[u8; 16]> = self.group_devices(gid)?.into_iter().collect();
        let owners = self.member_accounts(gid, &devices).await?;
        let ephemeral = X25519Pair::generate()?;
        let mut parts = Vec::new();
        let authors: BTreeSet<[u8; 16]> = entries.iter().map(|e| e.author).collect();
        for author in authors {
            let plain = Zeroizing::new(batch_of(entries, &author).encode_to_vec());
            let keys = self.store.devices(&author)?;
            for (device, identity) in keys {
                if owners.get(&device) != Some(&author) {
                    continue;
                }
                let key = part_key(&ephemeral, &identity, gid, &self.local.account, &device)?;
                parts.push(SealedReceipts {
                    device: device.to_vec(),
                    sealed: seal(&key, &plain)?,
                });
            }
        }
        // Every author gone from the group: nobody to tell.
        if parts.is_empty() {
            return Ok(());
        }
        parts.truncate(songbird_content::validate::MAX_RECEIPT_PARTS);
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: random::<16>()?.to_vec(),
            sent_at_ms: now_ms(),
            body: Some(Body::GroupReceipt(GroupReceipt {
                group_id: gid.to_vec(),
                ephemeral: ephemeral.public().to_vec(),
                parts,
            })),
        };
        self.send_group_silent(gid, content).await
    }

    /// A member's receipts, from group `gid` (`from`: the account MLS names as the sender):
    /// the part sealed to this device, if any, applied to this account's messages in that
    /// group. Answers the last message whose status it moved.
    pub(crate) async fn apply_group_receipt(
        &mut self,
        gid: &[u8; 16],
        from: &[u8; 16],
        g: &GroupReceipt,
    ) -> Result<Received> {
        if self.group_accounts(gid)?.is_none() {
            let _ = self.name_group_members(gid).await;
        }
        self.record_group_receipt(gid, from, g)
    }

    pub(crate) fn record_group_receipt(
        &self,
        gid: &[u8; 16],
        from: &[u8; 16],
        g: &GroupReceipt,
    ) -> Result<Received> {
        if g.group_id.as_slice() != gid.as_slice() || *from == self.local.account {
            return Ok(Received::Nothing);
        }
        let Some(part) = g
            .parts
            .iter()
            .find(|p| p.device.as_slice() == self.local.device.as_slice())
        else {
            return Ok(Received::Nothing);
        };
        let Ok(ephemeral) = <[u8; 32]>::try_from(g.ephemeral.as_slice()) else {
            return Ok(Received::Nothing);
        };
        let Ok(key) = open_key(
            &self.local.identity,
            &ephemeral,
            gid,
            from,
            &self.local.device,
        ) else {
            return Ok(Received::Nothing);
        };
        let Some(batch) = open(&key, &part.sealed)
            .and_then(|b| GroupReceiptBatch::decode(b.as_slice()).ok())
            .filter(|b| songbird_content::validate::group_receipt_batch(b).is_ok())
        else {
            dropped!("a group receipt that doesn't open");
            return Ok(Received::Nothing);
        };
        let members = self.group_accounts(gid)?.unwrap_or_default();
        let me = self.local.account;
        let mut last = Received::Nothing;
        for r in &batch.receipts {
            let status = match Kind::try_from(r.kind) {
                Ok(Kind::Delivered) => Status::Delivered,
                Ok(Kind::Read) => Status::Read,
                Ok(Kind::Played) => Status::Played,
                _ => continue,
            };
            for id in &r.message_ids {
                let Ok(id) = <[u8; 16]>::try_from(id.as_slice()) else {
                    continue;
                };
                // Only this account's messages in this group.
                let chat = self.store.message(&me, &id)?.map(|m| m.chat);
                if chat != Some(*gid) {
                    continue;
                }
                self.store
                    .group_receipt(&me, &id, from, status, now_ms(), &members)?;
                if let Some(m) = self.store.message(&me, &id)? {
                    last = Received::Status {
                        id,
                        status: m.status,
                    };
                }
            }
        }
        Ok(last)
    }

    /// After the group's members changed: this account's recent messages there stop waiting
    /// for anyone who left (PROTOCOL §5.6).
    pub(crate) fn settle_group(&self, gid: &[u8; 16]) -> Result<()> {
        let Some(members) = self.group_accounts(gid)? else {
            return Ok(());
        };
        let me = self.local.account;
        for id in self.store.unsettled(gid, &me, 200)? {
            self.store.settle_group_message(&me, &id, &members)?;
        }
        Ok(())
    }
}

/// One author's receipts in `entries`, a receipt per kind.
fn batch_of(entries: &[queue::Entry], author: &[u8; 16]) -> GroupReceiptBatch {
    let receipts = [Kind::Delivered, Kind::Read, Kind::Played]
        .into_iter()
        .filter_map(|kind| {
            let ids: Vec<Vec<u8>> = entries
                .iter()
                .filter(|e| e.author == *author && e.kind == kind)
                .map(|e| e.id.to_vec())
                .collect();
            (!ids.is_empty()).then(|| ReceiptMessage {
                kind: kind.into(),
                group_id: Vec::new(),
                message_ids: ids,
                up_to: Vec::new(),
            })
        })
        .collect();
    GroupReceiptBatch { receipts }
}

/// A part's key, sealing: `HKDF(X25519(ephemeral, identity), INFO | group | sender | device |
/// ephemeral)`.
fn part_key(
    ephemeral: &X25519Pair,
    identity: &[u8; 32],
    gid: &[u8; 16],
    sender: &[u8; 16],
    device: &[u8; 16],
) -> Result<Zeroizing<[u8; 32]>> {
    let shared = ephemeral.dh(identity)?;
    derive(&shared, gid, sender, device, &ephemeral.public())
}

/// The same key, opening, with this device's identity.
fn open_key(
    identity: &X25519Pair,
    ephemeral: &[u8; 32],
    gid: &[u8; 16],
    sender: &[u8; 16],
    device: &[u8; 16],
) -> Result<Zeroizing<[u8; 32]>> {
    let shared = identity.dh(ephemeral)?;
    derive(&shared, gid, sender, device, ephemeral)
}

fn derive(
    shared: &[u8; 32],
    gid: &[u8; 16],
    sender: &[u8; 16],
    device: &[u8; 16],
    ephemeral: &[u8; 32],
) -> Result<Zeroizing<[u8; 32]>> {
    let mut key = Zeroizing::new([0u8; 32]);
    hkdf(
        &[],
        shared,
        &[INFO, gid, sender, device, ephemeral],
        key.as_mut_slice(),
    )?;
    Ok(key)
}

/// Each key seals once (a new ephemeral per message, a device per key): the nonce is zero.
fn seal(key: &[u8; 32], plain: &[u8]) -> Result<Vec<u8>> {
    let k =
        LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).map_err(|_| Error::Malformed)?);
    let mut out = plain.to_vec();
    k.seal_in_place_append_tag(
        Nonce::assume_unique_for_key([0; 12]),
        Aad::empty(),
        &mut out,
    )
    .map_err(|_| Error::Malformed)?;
    Ok(out)
}

fn open(key: &[u8; 32], sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let k = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).ok()?);
    let mut buf = Zeroizing::new(sealed.to_vec());
    let n = k
        .open_in_place(
            Nonce::assume_unique_for_key([0; 12]),
            Aad::empty(),
            &mut buf,
        )
        .ok()?
        .len();
    buf.truncate(n);
    Some(buf)
}

/// Group receipts waiting to go, kept in the store: each a group, an author, a message
/// id and a kind, 49 bytes, oldest first.
mod queue {
    use songbird_content::schema::receipt_message::Kind;

    /// Where they're kept.
    pub(super) const KEY: &str = "core.pending_group_receipts";
    /// The most kept: past this the oldest go unsent.
    pub(super) const MAX: usize = 4096;
    const LEN: usize = 49;

    /// One receipt waiting.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) struct Entry {
        pub(super) group: [u8; 16],
        pub(super) author: [u8; 16],
        pub(super) id: [u8; 16],
        pub(super) kind: Kind,
    }

    pub(super) fn decode(bytes: Option<&[u8]>) -> Vec<Entry> {
        bytes
            .unwrap_or_default()
            .as_chunks::<LEN>()
            .0
            .iter()
            .filter_map(|c| {
                let (group, rest) = c.split_first_chunk::<16>()?;
                let (author, rest) = rest.split_first_chunk::<16>()?;
                let (id, rest) = rest.split_first_chunk::<16>()?;
                let kind = Kind::try_from(i32::from(*rest.first()?)).ok()?;
                Some(Entry {
                    group: *group,
                    author: *author,
                    id: *id,
                    kind,
                })
            })
            .collect()
    }

    pub(super) fn encode(entries: &[Entry]) -> Vec<u8> {
        let mut out = Vec::with_capacity(entries.len() * LEN);
        for e in entries {
            out.extend_from_slice(&e.group);
            out.extend_from_slice(&e.author);
            out.extend_from_slice(&e.id);
            out.push(u8::try_from(i32::from(e.kind)).unwrap_or(0));
        }
        out
    }

    /// Adds one, once; the oldest go past [`MAX`].
    pub(super) fn push(entries: &mut Vec<Entry>, e: Entry) {
        if entries.contains(&e) {
            return;
        }
        entries.push(e);
        if entries.len() > MAX {
            let over = entries.len() - MAX;
            entries.drain(..over);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn entry(n: u8, kind: Kind) -> Entry {
            Entry {
                group: [1; 16],
                author: [2; 16],
                id: [n; 16],
                kind,
            }
        }

        #[test]
        fn group_receipts_round_trip_once_each_and_bounded() {
            let mut q = Vec::new();
            push(&mut q, entry(1, Kind::Delivered));
            push(&mut q, entry(1, Kind::Delivered));
            push(&mut q, entry(1, Kind::Read));
            assert_eq!(q.len(), 2, "a read is its own receipt, a repeat isn't");
            assert_eq!(decode(Some(&encode(&q))), q);
            assert_eq!(decode(None), Vec::new());
            for n in 0..(MAX + 3) {
                let mut e = entry(0, Kind::Delivered);
                e.id[..4].copy_from_slice(&u32::try_from(n).unwrap().to_le_bytes());
                push(&mut q, e);
            }
            assert_eq!(q.len(), MAX);
            assert!(!q.contains(&entry(1, Kind::Read)), "the oldest went");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_authors_device_opens_its_part() {
        let author = X25519Pair::generate().unwrap();
        let other = X25519Pair::generate().unwrap();
        let eph = X25519Pair::generate().unwrap();
        let (gid, sender, device) = ([1; 16], [2; 16], [3; 16]);
        let key = part_key(&eph, &author.public(), &gid, &sender, &device).unwrap();
        let sealed = seal(&key, b"receipts").unwrap();
        let k = open_key(&author, &eph.public(), &gid, &sender, &device).unwrap();
        assert_eq!(open(&k, &sealed).unwrap().as_slice(), b"receipts");
        // Another member's device can't.
        let k = open_key(&other, &eph.public(), &gid, &sender, &device).unwrap();
        assert!(open(&k, &sealed).is_none());
        // Bound to its sender: another member can't pass it off as theirs.
        let k = open_key(&author, &eph.public(), &gid, &[9; 16], &device).unwrap();
        assert!(open(&k, &sealed).is_none());
        // And to its group.
        let k = open_key(&author, &eph.public(), &[8; 16], &sender, &device).unwrap();
        assert!(open(&k, &sealed).is_none());
    }

    #[test]
    fn a_batch_names_each_kind_once_for_its_author() {
        let e = |author: u8, id: u8, kind| queue::Entry {
            group: [1; 16],
            author: [author; 16],
            id: [id; 16],
            kind,
        };
        let entries = [
            e(2, 1, Kind::Delivered),
            e(2, 2, Kind::Delivered),
            e(2, 1, Kind::Read),
            e(3, 4, Kind::Delivered),
        ];
        let b = batch_of(&entries, &[2; 16]);
        assert_eq!(b.receipts.len(), 2);
        assert_eq!(b.receipts[0].message_ids, vec![vec![1; 16], vec![2; 16]]);
        assert_eq!(b.receipts[1].kind, i32::from(Kind::Read));
        assert!(songbird_content::validate::group_receipt_batch(&b).is_ok());
    }
}
