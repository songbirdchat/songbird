//! What everyone needs to follow a change of members travels inside the change itself.
//!
//! Nobody has to be reached for it: not a member who never accepted the one who changes the
//! group, and not a phone that is off. A phone that reads the change can follow it.
//!
//! - An Add carries the signed devices of the people it adds, sealed to the group as it was.
//! - Any other change carries new permission keys, sealed to the group as it is afterwards, so a
//!   removed device can't open them. What the least of the remaining members may do is there
//!   once. A device that may do more has a place of its own, sealed to its key in the group.
//!   The places are filled up with ones that nobody can open: their number says little about
//!   how many devices run the group.
use super::{
    Advance, Capabilities, Error, GROUP_CIPHERSUITE, Grant, Local, MlsGroup, Offer, Public, Reader,
    Result, Roster, Zeroizing, admission, device, directory::Directory,
};
use crate::{
    crypto::{open as open_sealed, random, seal as seal_with},
    mls::DeviceProvider,
};
use openmls::prelude::OpenMlsProvider as _;
use openmls_traits::{
    crypto::OpenMlsCrypto as _,
    types::{HpkeCiphertext, HpkePrivateKey},
};

type Id = [u8; 16];
const JOINED: &str = "songbird private joined devices v1";
const KEYS: &str = "songbird private permission keys v1";
/// The keys of one permission set, with the invite link for who may let people in.
const SET: usize = admission::OFFER + Capabilities::BODY;
/// The least number of places for devices that may do more than the others.
const PLACES: usize = 8;
const KEM: usize = 1_120;
const TAG: usize = 16;
const PLACE: usize = KEM + SET + TAG;

fn group_key(p: &DeviceProvider, group: &MlsGroup, label: &str) -> Result<Zeroizing<[u8; 32]>> {
    let key = Zeroizing::new(
        group
            .export_secret(p.crypto(), label, group.group_id().as_slice(), 32)
            .map_err(|_| Error::Verify)?,
    );
    Ok(Zeroizing::new(
        key.as_slice().try_into().map_err(|_| Error::Verify)?,
    ))
}

fn context(group: &MlsGroup, label: &str, public: Option<&Public>) -> Vec<u8> {
    let mut b = label.as_bytes().to_vec();
    b.push(0);
    b.extend(group.group_id().as_slice());
    b.extend(group.epoch().as_u64().to_be_bytes());
    b.extend(public.map_or(&[][..], |p| p.as_flattened()));
    b
}

/// Seals the devices of `dir` that `state`'s group doesn't have yet, for those it has.
pub(super) fn seal_joined(state: &Advance, dir: &Directory) -> Result<Vec<u8>> {
    let mut inside = std::collections::BTreeSet::new();
    for m in state.group.members() {
        inside.insert(device(&m.credential)?);
    }
    let rows = dir.rows(|d| !inside.contains(d));
    let nonce = *random::<12>()?;
    let key = group_key(&state.provider, &state.group, JOINED)?;
    let mut out = nonce.to_vec();
    out.extend(seal_with(
        &key,
        &nonce,
        &context(&state.group, JOINED, None),
        &rows,
    )?);
    Ok(out)
}

/// The directory after an Add, as its author has it. Nothing in it is verified.
pub(super) fn open_joined(
    state: &Advance,
    old: &Directory,
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    let (nonce, cipher) = sealed.split_first_chunk().ok_or(Error::Malformed)?;
    let key = group_key(&state.provider, &state.group, JOINED)?;
    let rows = Zeroizing::new(open_sealed(
        &key,
        nonce,
        &context(&state.group, JOINED, None),
        cipher,
    )?);
    old.with_rows(&rows)
}

fn set(
    keys: &Capabilities,
    grant: &Grant<'_>,
    offer: Option<&Offer>,
) -> Result<Zeroizing<Vec<u8>>> {
    let mut b = Zeroizing::new(Vec::with_capacity(SET));
    match offer {
        Some(o) if o.eligible(grant)? => b.extend_from_slice(&o.encode()),
        _ => b.extend([0; admission::OFFER]),
    }
    b.extend_from_slice(&keys.body(grant)?);
    if b.len() != SET {
        return Err(Error::Malformed);
    }
    Ok(b)
}

/// Seals `keys` for whoever is in the group of `next`, the group after the change.
pub(super) fn seal(
    next: &Advance,
    dir: &Directory,
    keys: &Capabilities,
    offer: Option<&Offer>,
) -> Result<Vec<u8>> {
    let (group, crypto) = (&next.group, next.provider.crypto());
    let public = keys.public();
    let view = Roster::verify(group, |d, k| dir.resolve(d, k))?;
    let least = view
        .leaves
        .values()
        .min_by_key(|(_, a)| view.roles.role(a))
        .ok_or(Error::Verify)?;
    let common = set(keys, &view.grant(least.0, public)?, offer)?;
    let config = || GROUP_CIPHERSUITE.hpke_config();
    let mut table = Vec::new();
    let mut places = Vec::new();
    for m in group.members() {
        let d = device(&m.credential)?;
        if m.index == group.own_leaf_index() {
            continue;
        }
        let own = set(keys, &view.grant(d, public)?, offer)?;
        if own == common {
            continue;
        }
        let aad = context(group, KEYS, Some(&public));
        let sealed = crypto
            .hpke_seal(config(), &m.encryption_key, &info(&d), &aad, &own)
            .map_err(|_| Error::Verify)?;
        table.extend(d);
        places.push(sealed);
    }
    let filled = u16::try_from(places.len()).map_err(|_| Error::Malformed)?;
    let all = places.len().next_power_of_two().max(PLACES);
    while places.len() < all {
        let nobody = crypto
            .derive_hpke_keypair(config(), random::<32>()?.as_ref())
            .map_err(|_| Error::Random)?;
        let aad = context(group, KEYS, Some(&public));
        let sealed = crypto
            .hpke_seal(config(), &nobody.public, &info(&[0; 16]), &aad, &[0; SET])
            .map_err(|_| Error::Verify)?;
        places.push(sealed);
    }
    let mut plain = common;
    plain.extend(filled.to_be_bytes());
    plain.extend(table);
    plain.resize(SET + 2 + 16 * all, 0);
    let nonce = *random::<12>()?;
    let key = group_key(&next.provider, group, KEYS)?;
    let mut out = nonce.to_vec();
    out.extend(seal_with(
        &key,
        &nonce,
        &context(group, KEYS, Some(&public)),
        &plain,
    )?);
    for p in places {
        out.extend(p.kem_output.as_slice());
        out.extend(p.ciphertext.as_slice());
    }
    Ok(out)
}

fn info(d: &Id) -> Vec<u8> {
    [KEYS.as_bytes(), b"\0", d].concat()
}

/// This device's keys in the group of `next`, the group after the change.
pub(super) fn open(
    next: &Advance,
    view: &Roster<'_>,
    local: &Local,
    sealed: &[u8],
) -> Result<(Capabilities, Option<Offer>)> {
    let (group, public) = (&next.group, next.checkpoint.public);
    let fixed = 12 + SET + 2 + TAG;
    let all = sealed.len().checked_sub(fixed).ok_or(Error::Malformed)? / (16 + PLACE);
    let mut r = Reader::new(sealed);
    let nonce = r.array::<12>()?;
    let cipher = r.take(SET + 2 + 16 * all + TAG)?;
    let places = r.rest();
    if places.len() != all * PLACE {
        return Err(Error::Malformed);
    }
    let aad = context(group, KEYS, Some(&public));
    let key = group_key(&next.provider, group, KEYS)?;
    let plain = Zeroizing::new(open_sealed(&key, &nonce, &aad, cipher)?);
    let mut r = Reader::new(&plain);
    let common = r.take(SET)?;
    let filled = usize::from(r.u16()?);
    let table = r.take(16 * filled)?;
    let own = table
        .as_chunks::<16>()
        .0
        .iter()
        .position(|d| *d == local.device);
    let mine = match own {
        None => Zeroizing::new(common.to_vec()),
        Some(i) => {
            let place = places
                .get(i * PLACE..(i + 1) * PLACE)
                .ok_or(Error::Malformed)?;
            let (kem, cipher) = place.split_at_checked(KEM).ok_or(Error::Malformed)?;
            let input = HpkeCiphertext {
                kem_output: kem.to_vec().into(),
                ciphertext: cipher.to_vec().into(),
            };
            let key = own_key(next)?;
            Zeroizing::new(
                next.provider
                    .crypto()
                    .hpke_open(
                        GROUP_CIPHERSUITE.hpke_config(),
                        &input,
                        &key,
                        &info(&local.device),
                        &aad,
                    )
                    .map_err(|_| Error::Verify)?,
            )
        }
    };
    let grant = view.grant(local.device, public)?;
    let (offer, body) = mine
        .split_at_checked(admission::OFFER)
        .ok_or(Error::Malformed)?;
    let offer = if offer.iter().all(|b| *b == 0) {
        None
    } else {
        Some(Offer::decode(offer, &grant)?)
    };
    Ok((Capabilities::open_body(&grant, body)?, offer))
}

/// The private half of this device's own key in the group.
pub(super) fn own_key(state: &Advance) -> Result<HpkePrivateKey> {
    let group = &state.group;
    let index = group.own_leaf_index();
    let public = group
        .members()
        .find(|m| m.index == index)
        .ok_or(Error::Verify)?
        .encryption_key;
    state.provider.tree_key(&public)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "synthetic phones"
)]
mod tests {
    use super::{
        super::{
            Checkpoint, Role,
            world::{G, Phone, World, run},
        },
        *,
    };

    /// Ana (owner), Bo (admin), Cy and Di. Ana removes Di, and nobody has read it yet.
    fn removed() -> (World, Vec<u8>) {
        let w = World::group(4, 4);
        let di = w.phones[3].account;
        w.phones[0]
            .with(|m| run(m.remove_members(&G, &[di])))
            .unwrap();
        let record = w.server.last();
        (w, record)
    }

    /// The group after `record`, as this phone gets there, with what the record brings along.
    fn after<T>(
        p: &Phone,
        record: &[u8],
        f: impl FnOnce(&Advance, &Roster<'_>, &Local, &[u8]) -> T,
    ) -> Result<T> {
        p.with(|m| {
            let state = Checkpoint::load(G, &m.store)?;
            let mut dir = m.private_directory(G)?;
            let sealed = state.checkpoint.sealed(record)?;
            let next = state
                .checkpoint
                .advance(&state.provider, record, |d, k| dir.resolve(d, k))?;
            dir.retain_group(&next.group)?;
            let view = Roster::verify(&next.group, |d, k| dir.resolve(d, k))?;
            Ok(f(&next, &view, &m.local, sealed))
        })
    }

    /// Which of the five keys a phone gets.
    fn seeds(p: &Phone, record: &[u8]) -> [bool; songbird_proto::private_group::KEYS] {
        after(p, record, |next, view, local, sealed| {
            let (keys, _) = open(next, view, local, sealed).unwrap();
            std::array::from_fn(|i| keys.secrets[i].is_some())
        })
        .unwrap()
    }

    #[test]
    fn everyone_gets_the_keys_for_what_they_may_do() {
        let (w, record) = removed();
        let (bo, cy) = (seeds(&w.phones[1], &record), seeds(&w.phones[2], &record));
        assert!(bo.iter().zip(&cy).all(|(admin, member)| admin >= member));
        assert!(bo.iter().filter(|b| **b).count() > cy.iter().filter(|b| **b).count());
    }

    #[test]
    fn whoever_was_removed_opens_nothing() {
        let (w, record) = removed();
        let di = &w.phones[3];
        assert!(after(di, &record, |_, _, _, _| ()).is_err());
        // Nor with the keys of the group as it was.
        di.with(|m| {
            let state = Checkpoint::load(G, &m.store).unwrap();
            let dir = m.private_directory(G).unwrap();
            let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k)).unwrap();
            let sealed = state.checkpoint.sealed(&record).unwrap();
            assert!(open(&state, &view, &m.local, sealed).is_err());
        });
    }

    #[test]
    fn a_member_cant_open_the_place_of_an_admin() {
        let (w, record) = removed();
        let (bo, cy) = (&w.phones[1], &w.phones[2]);
        let (account, device) = (bo.account, bo.device);
        after(cy, &record, |next, view, local, sealed| {
            let as_bo = Local {
                account,
                device,
                identity: local.identity.clone(),
            };
            assert!(open(next, view, &as_bo, sealed).is_err());
        })
        .unwrap();
    }

    #[test]
    fn nothing_in_it_can_be_changed() {
        let (w, record) = removed();
        after(&w.phones[1], &record, |next, view, local, sealed| {
            open(next, view, local, sealed).unwrap();
            // Bo runs the group: his place is the first one, after the common part.
            let places = sealed.len() - PLACES * PLACE;
            for at in [0, 12, places - 1, places, places + KEM, places + PLACE - 1] {
                let mut bad = sealed.to_vec();
                bad[at] ^= 1;
                assert!(open(next, view, local, &bad).is_err(), "byte {at}");
            }
            for n in [0, 12, places, sealed.len() - 1] {
                assert!(open(next, view, local, &sealed[..n]).is_err(), "{n} bytes");
            }
        })
        .unwrap();
    }

    /// The service sees how long it is. That says nothing about who runs a small group.
    #[test]
    fn the_length_is_the_same_for_one_admin_and_for_five() {
        let w = World::group(6, 6);
        let mut lengths = Vec::new();
        for i in 1..6 {
            let who = w.phones[i].account;
            w.phones[0]
                .with(|m| run(m.set_role(&G, &who, Role::Moderator)))
                .unwrap();
            let record = w.server.last();
            lengths.push(after(&w.phones[5], &record, |_, _, _, s| s.len()).unwrap());
            w.settle();
        }
        assert!(lengths.iter().all(|n| *n == lengths[0]), "{lengths:?}");
    }
}
