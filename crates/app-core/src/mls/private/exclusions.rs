//! Per-invitation exclusions inside the encrypted v3 MLS group context.
//! Never send tags or account identifiers in the log header. A new inviter
//! learns the same exclusions from the Welcome as an existing group member.
use super::{AccountId, BTreeMap, Error, Reader, Result, Roles};
use crate::crypto::{put_bytes32, sha256};
use openmls::prelude::{Extensions, GroupContext};
use songbird_groups::roles::ROLES_EXTENSION;
use std::collections::BTreeSet;

type Id = [u8; 16];
type Tag = [u8; 32];
const FORMAT: u8 = 3;
const LIMIT: usize = 1024;
const MAX_ROLES: usize = 20 * 1024;

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Exclusions(BTreeMap<Id, BTreeSet<Tag>>);

fn tag(group: &[u8], link: &Id, kind: u8, id: &Id) -> Tag {
    sha256(&[
        b"songbird private link exclusion v3\0",
        group,
        link,
        &[kind],
        id,
    ])
}

impl Exclusions {
    pub(super) fn read(exts: &Extensions<GroupContext>) -> Result<(Roles, Self)> {
        let raw = &exts.unknown(ROLES_EXTENSION).ok_or(Error::Verify)?.0;
        Self::decode(raw)
    }
    fn decode(raw: &[u8]) -> Result<(Roles, Self)> {
        let Some(input) = raw.strip_prefix(&[FORMAT]) else {
            return Ok((
                Roles::decode(raw).map_err(|_| Error::Verify)?,
                Self::default(),
            ));
        };
        let mut r = Reader::new(input);
        let roles = Roles::decode(r.bytes32(MAX_ROLES)?).map_err(|_| Error::Verify)?;
        let mut sets = BTreeMap::new();
        // One canonical count per link, in the same order as the roles map.
        for handle in roles.links.keys() {
            let n = usize::from(r.u16()?);
            if n > LIMIT {
                return Err(Error::Malformed);
            }
            if n == 0 {
                continue;
            }
            let mut tags = BTreeSet::new();
            for _ in 0..n {
                let next = r.array::<32>()?;
                if tags.last().is_some_and(|t| *t >= next) {
                    return Err(Error::Malformed);
                }
                tags.insert(next);
            }
            sets.insert(*handle, tags);
        }
        r.finish()?;
        if sets.is_empty() {
            return Err(Error::Malformed);
        }
        Ok((roles, Self(sets)))
    }

    pub(super) fn encode(&self, roles: &Roles) -> Result<Vec<u8>> {
        let encoded = roles.encode();
        if self.0.is_empty() {
            return Ok(encoded);
        }
        let mut out = vec![FORMAT];
        put_bytes32(&mut out, &encoded)?;
        for handle in roles.links.keys() {
            if let Some(tags) = self.0.get(handle) {
                out.extend(
                    u16::try_from(tags.len())
                        .map_err(|_| Error::Malformed)?
                        .to_be_bytes(),
                );
                for t in tags {
                    out.extend(t);
                }
            } else {
                out.extend(0u16.to_be_bytes());
            }
        }
        Ok(out)
    }

    pub(super) fn retain(&mut self, roles: &Roles) {
        self.0.retain(|h, _| roles.links.contains_key(h));
    }

    pub(super) fn remove(
        &mut self,
        group: &[u8],
        roles: &Roles,
        device: &Id,
        account: &AccountId,
        last: bool,
    ) {
        for h in roles.links.keys() {
            let tags = self.0.entry(*h).or_default();
            if tags.len() < LIMIT {
                let blocked = if last {
                    tag(group, h, 1, account.as_bytes())
                } else {
                    tag(group, h, 0, device)
                };
                tags.insert(blocked);
            }
        }
    }

    pub(super) fn denies(&self, group: &[u8], h: &Id, d: &Id, a: &AccountId) -> bool {
        // Fail closed on saturation. Never evict an older exclusion.
        self.0.get(h).is_some_and(|tags| {
            tags.len() >= LIMIT
                || tags.contains(&tag(group, h, 0, d))
                || tags.contains(&tag(group, h, 1, a.as_bytes()))
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "bounded synthetic exclusion fixtures")]
    use super::*;
    use crate::mls::Policy;
    #[test]
    fn full_link_blocks_admission_without_discarding_history() {
        let a = AccountId::from_bytes([1; 16]);
        let mut roles = Roles::new(a, Policy::GROUP);
        let [first, ..] = super::super::Capabilities::generate().unwrap().public();
        roles.links.insert([1; 16], first);
        let mut e = Exclusions::default();
        for n in 0..LIMIT {
            e.remove(
                &[8; 16],
                &roles,
                &u128::try_from(n).unwrap().to_be_bytes(),
                &a,
                false,
            );
        }
        let full = e.encode(&roles).unwrap();
        e.remove(&[8; 16], &roles, &[255; 16], &a, true);
        assert_eq!(e.encode(&roles).unwrap(), full);
        let (_, decoded) = Exclusions::decode(&full).unwrap();
        assert!(decoded.denies(&[8; 16], &[1; 16], &[255; 16], &a));
    }

    #[test]
    fn exclusions_are_canonical_and_apply_only_to_preexisting_handles() {
        let a = AccountId::from_bytes([7; 16]);
        let mut roles = Roles::new(AccountId::from_bytes([1; 16]), Policy::GROUP);
        let keys = super::super::Capabilities::generate().unwrap().public();
        let [first, second, ..] = keys;
        roles.links.insert([1; 16], first);
        let mut e = Exclusions::default();
        e.remove(&[8; 16], &roles, &[2; 16], &a, false);
        assert!(e.denies(&[8; 16], &[1; 16], &[2; 16], &a));
        assert!(!e.denies(&[8; 16], &[1; 16], &[3; 16], &a));
        e.remove(&[8; 16], &roles, &[3; 16], &a, true);
        roles.links.insert([2; 16], second);
        let mut wire = e.encode(&roles).unwrap();
        let (r, decoded) = Exclusions::decode(&wire).unwrap();
        assert!(decoded == e && r == roles);
        assert!(decoded.denies(&[8; 16], &[1; 16], &[5; 16], &a));
        assert!(!decoded.denies(&[8; 16], &[2; 16], &[5; 16], &a));
        for n in 0..wire.len() {
            assert!(Exclusions::decode(wire.split_at(n).0).is_err());
        }
        wire.push(0);
        assert!(Exclusions::decode(&wire).is_err());
        roles.links.remove(&[1; 16]);
        e.retain(&roles);
        assert_eq!(e.encode(&roles).unwrap(), roles.encode());
    }
}
