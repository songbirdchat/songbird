//! What a member asks the group's admins for: to leave, new keys for their device, or that a
//! lost device of theirs goes. Only an admin can change the group.
//!
//! It is written in the group's log like a message that wakes nobody, sealed to the devices of
//! the admins. So it reaches every admin, known to this person or not, and the others see that
//! something was asked, and not what. In a group where only admins write, the others have a key
//! that is good for this alone (`Class::Ask`). There the service sees that it is a request, so
//! each has the same length, whatever is asked and however many admins there are.
use super::{
    AccountId, Advance, BTreeMap, Checkpoint, Class, Error, GROUP_CIPHERSUITE, Local, Reader,
    Result, Role, Roster, Zeroizing, keys::own_key,
};
use crate::{
    crypto::{open as open_sealed, put_bytes32, random, seal as seal_with, sha256},
    messenger::{hex, now_ms},
    store::Store,
};
use openmls::prelude::OpenMlsProvider as _;
use openmls_traits::{crypto::OpenMlsCrypto as _, types::HpkeCiphertext};
use rusqlite::params;
use songbird_proto::private_group::MAX_ASK;

type Id = [u8; 16];
/// In front of a request, where a message has its own prefix.
pub(super) const ASK: &[u8; 4] = b"PG1Q";
const LABEL: &[u8] = b"songbird private request v1\0";
const KEM: usize = 1_120;
const TAG: usize = 16;
const PLACE: usize = 16 + KEM + 32 + TAG;
/// More of the admins' devices than this aren't written to: any one of them is enough.
const MOST: usize = 16;
/// What is asked is filled up to a multiple of this (bytes), so its length doesn't give it away.
const FILL: usize = 4_096;
/// The length of a request that the service can tell from a message. The rest of what it takes
/// is for the frame around it.
const LENGTH: usize = MAX_ASK - 1_024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// A proposal to leave, or with a new key for this device.
    Proposal,
    /// The signed device list of an account, without the devices that are to go.
    Retire,
}

impl Kind {
    const fn code(self) -> u8 {
        match self {
            Self::Proposal => 1,
            Self::Retire => 2,
        }
    }

    /// Where a request waits at an admin's. Only good for the group as it was then.
    pub(super) fn name(self, cp: &Checkpoint) -> [u8; 32] {
        let label: &[u8] = match self {
            Self::Proposal => b"songbird private departure v1\0",
            Self::Retire => b"songbird private device retirement v1\0",
        };
        sha256(&[label, &cp.group, &cp.read_hash])
    }
}

fn context(state: &Advance) -> Vec<u8> {
    let cp = &state.checkpoint;
    [LABEL, &cp.group, &cp.epoch.to_be_bytes()].concat()
}

fn info(d: &Id) -> Vec<u8> {
    [LABEL, d].concat()
}

/// The devices to write to if there are too many: one of each admin first, and others every time.
/// A request that found nobody finds someone else when the group changes and it is asked again.
fn some(to: &[(Id, Id)]) -> Result<Vec<Id>> {
    let mut drawn = Vec::with_capacity(to.len());
    for (account, device) in to {
        drawn.push((*random::<8>()?, account, *device));
    }
    drawn.sort_unstable();
    let mut seen = BTreeMap::new();
    let mut turns: Vec<(u32, Id)> = drawn
        .into_iter()
        .map(|(_, account, device)| {
            let turn = seen.entry(account).or_insert(0);
            *turn += 1;
            (*turn, device)
        })
        .collect();
    turns.sort_by_key(|(turn, _)| *turn);
    Ok(turns.into_iter().take(MOST).map(|(_, d)| d).collect())
}

/// Seals a request to the admins' devices in `to`, all of them in the group now, to be written
/// as `class`.
pub(super) fn seal(
    state: &Advance,
    to: &[(Id, Id)],
    (kind, class): (Kind, Class),
    body: &[u8],
) -> Result<Vec<u8>> {
    let to = some(to)?;
    let crypto = state.provider.crypto();
    let (key, aad) = (random::<32>()?, context(state));
    let mut places = Vec::new();
    let mut n = 0u16;
    for m in state.group.members() {
        let d = super::device(&m.credential)?;
        if !to.contains(&d) {
            continue;
        }
        let config = GROUP_CIPHERSUITE.hpke_config();
        let sealed = crypto
            .hpke_seal(config, &m.encryption_key, &info(&d), &aad, key.as_ref())
            .map_err(|_| Error::Verify)?;
        places.extend(d);
        places.extend(sealed.kem_output.as_slice());
        places.extend(sealed.ciphertext.as_slice());
        n += 1;
    }
    if n == 0 {
        return Err(Error::Verify);
    }
    let mut plain = Zeroizing::new(vec![kind.code()]);
    put_bytes32(&mut plain, body)?;
    let around = ASK.len() + 2 + places.len() + 12 + TAG;
    let length = if class == Class::Ask {
        LENGTH.saturating_sub(around)
    } else {
        plain.len().next_multiple_of(FILL)
    };
    if plain.len() > length {
        return Err(Error::Malformed);
    }
    plain.resize(length, 0);
    let nonce = *random::<12>()?;
    let mut out = ASK.to_vec();
    out.extend(n.to_be_bytes());
    out.extend(places);
    out.extend(nonce);
    out.extend(seal_with(&key, &nonce, &aad, &plain)?);
    Ok(out)
}

/// A request, if it is for this device.
fn open(state: &Advance, local: &Local, sealed: &[u8]) -> Result<(Kind, Zeroizing<Vec<u8>>)> {
    let mut r = Reader::new(sealed);
    if r.take(4)? != ASK {
        return Err(Error::Malformed);
    }
    let n = usize::from(r.u16()?);
    let places = r.take(n * PLACE)?;
    let place = places
        .as_chunks::<PLACE>()
        .0
        .iter()
        .find_map(|p| p.strip_prefix(&local.device))
        .ok_or(Error::Verify)?;
    let (kem, cipher) = place.split_at_checked(KEM).ok_or(Error::Malformed)?;
    let input = HpkeCiphertext {
        kem_output: kem.to_vec().into(),
        ciphertext: cipher.to_vec().into(),
    };
    let aad = context(state);
    let key = Zeroizing::new(
        state
            .provider
            .crypto()
            .hpke_open(
                GROUP_CIPHERSUITE.hpke_config(),
                &input,
                &own_key(state)?,
                &info(&local.device),
                &aad,
            )
            .map_err(|_| Error::Verify)?,
    );
    let key = key.as_slice().try_into().map_err(|_| Error::Malformed)?;
    let nonce = r.array()?;
    let plain = Zeroizing::new(open_sealed(key, &nonce, &aad, r.rest())?);
    let mut r = Reader::new(&plain);
    let code = r.u8()?;
    let kind = [Kind::Proposal, Kind::Retire]
        .into_iter()
        .find(|k| k.code() == code)
        .ok_or(Error::Malformed)?;
    Ok((kind, Zeroizing::new(r.bytes32(plain.len())?.to_vec())))
}

/// The devices of the other admins, in the order they come in the group.
pub(super) fn admins(view: &Roster<'_>, local: &Local) -> Vec<(Id, Id)> {
    view.leaves
        .values()
        .filter(|(d, a)| *d != local.device && view.roles.role(a) >= Role::Admin)
        .map(|(d, a)| (*a.as_bytes(), *d))
        .collect()
}

/// Keeps a request that came in the group's log, if this device can act on it. What can't be
/// read, or doesn't fit, is no reason to stop reading the log.
pub(super) fn keep(
    tx: &rusqlite::Transaction<'_>,
    state: &Advance,
    local: &Local,
    (account, device): (Id, Id),
    sealed: &[u8],
) -> Result<()> {
    let Ok((kind, body)) = open(state, local, sealed) else {
        return Ok(());
    };
    let expires = now_ms() / 1000 + super::admin::KEPT;
    let row = params![
        state.checkpoint.group,
        kind.name(&state.checkpoint),
        device,
        account,
        body.as_slice(),
        expires
    ];
    tx.execute(super::admin::KEEP, row)
        .map_err(|_| Error::Storage)?;
    Ok(())
}

/// An admin may already be answering what was asked before, so the last few are kept.
const REMEMBERED: usize = 3;

/// This device's own proposals, until the group changes: `OpenMLS` can't read back what it
/// wrote itself, and with an open proposal it would write nothing else. So the group with each
/// proposal is kept beside the group itself.
pub(super) struct Own {
    /// When the last was asked (Unix s).
    pub at: u64,
    pub made: Vec<Made>,
}

pub(super) struct Made {
    /// The group it was asked in.
    pub asked_in: [u8; 32],
    /// What was asked.
    wire: [u8; 32],
    /// The group with the open proposal.
    group: Zeroizing<Vec<u8>>,
}

pub(super) fn own_name(g: Id) -> String {
    format!("pg1-asked-{}", hex(&g))
}

impl Own {
    pub(super) fn load(store: &Store, g: Id) -> Result<Option<Self>> {
        let Some(data) = store.secret(&own_name(g))? else {
            return Ok(None);
        };
        let mut r = Reader::new(&data);
        let at = r.u64()?;
        let mut made = Vec::new();
        for _ in 0..r.u8()? {
            made.push(Made {
                asked_in: r.array()?,
                wire: r.array()?,
                group: Zeroizing::new(r.bytes32(data.len())?.to_vec()),
            });
        }
        r.finish()?;
        Ok(Some(Self { at, made }))
    }

    /// `state` has the open proposal `wire`.
    pub(super) fn save(store: &Store, state: &Advance, wire: &[u8]) -> Result<()> {
        let cp = &state.checkpoint;
        let mut made = Self::load(store, cp.group)?.map_or_else(Vec::new, |own| own.made);
        made.retain(|m| m.asked_in == cp.read_hash);
        made.push(Made {
            asked_in: cp.read_hash,
            wire: sha256(&[wire]),
            group: cp.encode(&state.provider)?,
        });
        let made = made.split_off(made.len().saturating_sub(REMEMBERED));
        let mut data = Zeroizing::new((now_ms() / 1000).to_be_bytes().to_vec());
        data.push(u8::try_from(made.len()).map_err(|_| Error::Storage)?);
        for m in &made {
            data.extend(m.asked_in);
            data.extend(m.wire);
            put_bytes32(&mut data, &m.group)?;
        }
        store.put_secret(&own_name(cp.group), &data)
    }

    /// The group has changed. Only when it was asked still matters.
    pub(super) fn over(store: &Store, g: Id) -> Result<()> {
        match Self::load(store, g)? {
            Some(own) if !own.made.is_empty() => {
                let at = [&own.at.to_be_bytes()[..], &[0]].concat();
                store.put_secret(&own_name(g), &at)
            }
            _ => Ok(()),
        }
    }

    /// The group with this device's proposal, if the change `record` is made of one.
    pub(super) fn in_change(
        store: &Store,
        cp: &Checkpoint,
        record: &[u8],
    ) -> Result<Option<Advance>> {
        let Some(own) = Self::load(store, cp.group)? else {
            return Ok(None);
        };
        if own.made.iter().all(|m| m.asked_in != cp.read_hash) {
            return Ok(None);
        }
        let answered: Vec<_> = cp.proposals(record)?.iter().map(|p| sha256(&[p])).collect();
        let mine = |m: &Made| m.asked_in == cp.read_hash && answered.contains(&m.wire);
        let Some(made) = own.made.into_iter().find(mine) else {
            return Ok(None);
        };
        let mut state = Checkpoint::decode(cp.group, &made.group)?;
        state.checkpoint.seq = cp.seq;
        Ok(Some(state))
    }
}

/// How this person asks: like they write, if they may, and else with the key everyone has.
pub(super) fn class(view: &Roster<'_>, local: &Local) -> Class {
    if view.roles.may_send(&AccountId::from_bytes(local.account)) {
        Class::Post
    } else {
        Class::Ask
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "synthetic phones"
)]
mod tests {
    use super::{
        super::world::{G, Phone, World, run},
        *,
    };

    fn at<T>(p: &Phone, f: impl FnOnce(&Advance, &Roster<'_>, &Local) -> T) -> T {
        p.with(|m| {
            let state = Checkpoint::load(G, &m.store).unwrap();
            let dir = m.private_directory(G).unwrap();
            let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k)).unwrap();
            f(&state, &view, &m.local)
        })
    }

    #[test]
    fn only_the_admins_can_open_a_request_and_only_in_the_group_as_it_was() {
        let w = World::group(4, 4);
        let [ana, bo, cy, di] = &w.phones[..] else {
            unreachable!()
        };
        let sealed = at(cy, |state, view, local| {
            let to = admins(view, local);
            assert_eq!(to.len(), 2);
            let retire = (Kind::Retire, class(view, local));
            seal(state, &to, retire, b"what was asked").unwrap()
        });
        for admin in [ana, bo] {
            let (kind, body) = at(admin, |s, _, local| open(s, local, &sealed)).unwrap();
            assert_eq!(kind, Kind::Retire);
            assert_eq!(body.as_slice(), b"what was asked");
        }
        assert!(at(di, |s, _, local| open(s, local, &sealed)).is_err());
        // Nor by looking in the place of an admin.
        let as_ana = |s: &Advance, _: &Roster<'_>, local: &Local| {
            let local = Local {
                account: ana.account,
                device: ana.device,
                identity: local.identity.clone(),
            };
            open(s, &local, &sealed)
        };
        assert!(at(di, as_ana).is_err());
        for byte in [5, 20, sealed.len() - 1] {
            let mut bad = sealed.clone();
            bad[byte] ^= 1;
            let opened = at(ana, |s, _, local| open(s, local, &bad));
            let other = at(bo, |s, _, local| open(s, local, &bad));
            assert!(opened.is_err() || other.is_err(), "byte {byte}");
        }
        ana.with(|m| run(m.set_role(&G, &di.account, Role::Moderator)))
            .unwrap();
        assert!(at(ana, |s, _, local| open(s, local, &sealed)).is_err());
    }

    /// The service can tell a reader's request from a message, and nothing else about it.
    #[test]
    fn a_readers_request_has_one_length() {
        let w = World::group(4, 4);
        let mut lengths = std::collections::BTreeSet::new();
        for count in [1, 2] {
            for (kind, body) in [
                (Kind::Proposal, 200),
                (Kind::Proposal, 2_500),
                (Kind::Retire, 1_500),
            ] {
                let (as_message, alone) = at(&w.phones[2], |state, view, local| {
                    let to = admins(view, local);
                    let sealed = |class| seal(state, &to[..count], (kind, class), &vec![7; body]);
                    (sealed(Class::Post).unwrap(), sealed(Class::Ask).unwrap())
                });
                lengths.insert(alone.len());
                // Nor can the other members tell what was asked by how long it is.
                let places = 4 + 2 + count * PLACE + 12 + TAG;
                assert_eq!(as_message.len(), places + FILL);
            }
        }
        assert_eq!(lengths.into_iter().collect::<Vec<_>>(), [LENGTH]);
        let too_long = at(&w.phones[2], |state, view, local| {
            let to = admins(view, local);
            seal(state, &to, (Kind::Retire, Class::Ask), &vec![7; LENGTH])
        });
        assert!(too_long.is_err());
    }

    #[test]
    fn with_many_admins_each_is_written_to_before_anyones_second_device() {
        let id = |n: u8| [n; 16];
        // Ten people with four devices each.
        let all: Vec<(Id, Id)> = (0..40).map(|n| (id(n / 4), id(n))).collect();
        let first = some(&all).unwrap();
        assert_eq!(first.len(), MOST);
        let people: std::collections::BTreeSet<u8> = first.iter().map(|d| d[0] / 4).collect();
        assert_eq!(people.len(), 10);
        assert!(
            (0..32).any(|_| some(&all).unwrap() != first),
            "always the same ones, who may all be gone"
        );
        // As many as there may be, at the longest, still fit.
        const { assert!(4 + 2 + MOST * PLACE + 12 + TAG + 1 + 4 + 4_000 < LENGTH) };
    }
}
