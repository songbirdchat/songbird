//! Fixed, domain-separated role authorization for version 1 groups.
//! Never reuse a signed device request, a group access key or a role key across classes.
use crate::mls;
pub mod rpc;

pub const VERSION: u8 = 1;
/// Anonymous commitment in the authenticated data of a native post.
#[must_use]
pub fn post_commitment(msg: &[u8]) -> Option<&[u8; 32]> {
    let (_, aad) = mls::private_parts(msg).ok()?;
    aad.strip_prefix(&[VERSION, Class::Post.code()])?
        .try_into()
        .ok()
}

/// Only the server can put this class in a mailbox.
pub const WELCOME: &[u8; 8] = b"\xf5SBWEL\0\x01";
pub const MAX_SEALED: usize = 64 * 1024 - WELCOME.len();

#[must_use]
pub fn welcome(frame: &[u8]) -> Option<&[u8]> {
    frame
        .strip_prefix(WELCOME)
        .filter(|b| !b.is_empty() && b.len() <= MAX_SEALED)
}

pub const ADD_RECORD: &[u8; 4] = b"PG1A";
pub const MEMBERS_RECORD: &[u8; 4] = b"PG1M";
pub const POST_RECORD: &[u8; 4] = b"PG1P";
pub const EDIT_RECORD: &[u8; 4] = b"PG1E";
/// What someone who may not write asks the admins for.
pub const ASK_RECORD: &[u8; 4] = b"PG1R";
pub const VOID: &[u8] = b"songbird private group void v1\0";
pub const REPAIR: &[u8] = b"songbird private group repair v1\0";
pub const MAX_ENTRY: usize = 4 << 20;
pub const MAX_POST: usize = 256 << 10;
/// A request to the admins. Apps make every one the same length.
pub const MAX_ASK: usize = 24 << 10;
/// The public halves of a group's permission keys: post, edit, add, members, ask, admin.
pub const KEYS: usize = 6;
pub const KEYS_LEN: usize = KEYS * 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Post,
    Edit,
    Add,
    Members,
    /// The one entry that everyone in the group may write.
    Ask,
}
impl Class {
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Post => 1,
            Self::Edit => 2,
            Self::Add => 3,
            Self::Members => 4,
            Self::Ask => 5,
        }
    }
    #[must_use]
    pub const fn content_type(self) -> u8 {
        match self {
            Self::Post | Self::Edit | Self::Ask => mls::CONTENT_APPLICATION,
            Self::Add | Self::Members => 3,
        }
    }

    /// An Add may name the single registered link used for admission.
    /// A Members commit names only explicitly revoked handles. The signed
    /// MLS header never carries the identity of a removed member.
    #[must_use]
    pub fn handles(self, aad: &[u8]) -> Option<&[[u8; 16]]> {
        let rest = aad.strip_prefix(&[VERSION, self.code()])?;
        if self == Self::Post && rest.len() == 32 {
            return Some(&[]);
        }
        let limit = match self {
            Self::Members => 16,
            Self::Add => 1,
            _ => 0,
        };
        let (handles, tail) = rest.as_chunks::<16>();
        (tail.is_empty() && handles.len() <= limit && handles.is_sorted_by(|x, y| x < y))
            .then_some(handles)
    }

    /// Extract the signed handles from an already validated change.
    #[must_use]
    pub fn change_handles(self, body: &[u8]) -> Option<&[[u8; 16]]> {
        let body = split_sealed(body).map_or(body, |(_, change)| change);
        let commit = unbundle(body).map_or(body, |(_, commit)| commit);
        self.handles(mls::private_parts(commit).ok()?.1)
    }

    /// Check the visible MLS fields before signature verification. Recipients
    /// must still validate the actual MLS operation and the author's role.
    #[must_use]
    pub fn matches(self, group: &[u8; 16], epoch: u64, msg: &[u8]) -> bool {
        let limit = match self {
            Self::Post | Self::Edit => MAX_POST,
            Self::Ask => MAX_ASK,
            Self::Add | Self::Members => MAX_ENTRY,
        };
        if msg.len() > limit {
            return false;
        }
        let msg = match self {
            Class::Add | Class::Members if msg.starts_with(SEALED) => match split_sealed(msg) {
                Some((_, change)) => change,
                None => return false,
            },
            // Without new keys nobody could write in the group any more.
            Class::Members => return false,
            _ => msg,
        };
        let msg = if self == Class::Members && msg.starts_with(BUNDLE) {
            let Some((proposals, commit)) = unbundle(msg) else {
                return false;
            };
            let asked = |proposal: &&[u8]| {
                mls::private_parts(proposal).is_ok_and(|(p, aad)| {
                    p.group == *group
                        && p.epoch == epoch
                        && p.content_type == 2
                        && aad == [VERSION, self.code()]
                })
            };
            if !proposals.iter().all(asked) {
                return false;
            }
            commit
        } else {
            msg
        };
        mls::private_parts(msg).is_ok_and(|(p, aad)| {
            p.group == *group
                && p.epoch == epoch
                && p.content_type == self.content_type()
                && self.handles(aad).is_some()
        })
    }
}

/// What the members need to follow a change, sealed for them, goes in front of it: the devices
/// that an Add brings in, or the new permission keys of any other change. The service sees
/// their length and nothing else.
pub const SEALED: &[u8; 4] = b"PG1K";
pub const MAX_SEALED_KEYS: usize = 2 << 20;

#[must_use]
pub fn with_sealed(sealed: &[u8], change: &[u8]) -> Option<Vec<u8>> {
    let n = u32::try_from(sealed.len()).ok()?;
    let body = [SEALED.as_slice(), &n.to_be_bytes(), sealed, change].concat();
    split_sealed(&body).is_some().then_some(body)
}

/// The sealed part of a change, and the change.
#[must_use]
pub fn split_sealed(body: &[u8]) -> Option<(&[u8], &[u8])> {
    if body.len() > MAX_ENTRY {
        return None;
    }
    let (len, rest) = body.strip_prefix(SEALED)?.split_first_chunk()?;
    let n = usize::try_from(u32::from_be_bytes(*len)).ok()?;
    if !(1..=MAX_SEALED_KEYS).contains(&n) || n >= rest.len() {
        return None;
    }
    rest.split_at_checked(n)
}

/// The self-updates and departures that members asked for travel with the commit that makes
/// them. All of them are encrypted MLS messages under the same epoch.
pub const BUNDLE: &[u8; 4] = b"PG1B";
pub const MAX_PROPOSALS: usize = 32;

#[must_use]
pub fn bundle(proposals: &[&[u8]], commit: &[u8]) -> Option<Vec<u8>> {
    let mut out = BUNDLE.to_vec();
    out.push(u8::try_from(proposals.len()).ok()?);
    for p in proposals {
        out.extend(u32::try_from(p.len()).ok()?.to_be_bytes());
        out.extend(*p);
    }
    out.extend(commit);
    unbundle(&out).is_some().then_some(out)
}

/// The proposals, and the commit.
#[must_use]
pub fn unbundle(input: &[u8]) -> Option<(Vec<&[u8]>, &[u8])> {
    if input.len() > MAX_ENTRY {
        return None;
    }
    let (n, mut rest) = input.strip_prefix(BUNDLE)?.split_first()?;
    if !(1..=MAX_PROPOSALS).contains(&usize::from(*n)) {
        return None;
    }
    let mut proposals = Vec::with_capacity(usize::from(*n));
    for _ in 0..*n {
        let (len, body) = rest.split_first_chunk()?;
        let len = usize::try_from(u32::from_be_bytes(*len)).ok()?;
        if !(1..=MAX_POST).contains(&len) {
            return None;
        }
        let (proposal, more) = body.split_at_checked(len)?;
        proposals.push(proposal);
        rest = more;
    }
    (!rest.is_empty()).then_some((proposals, rest))
}

/// The signed input for one slot. All fields before the final payload are fixed width.
/// Pass only bounded, validated payloads. Revision fences voided changes.
#[must_use]
pub fn statement(
    group: &[u8; 16],
    epoch: u64,
    rev: u64,
    seq: u64,
    class: Class,
    body: &[u8],
) -> Vec<u8> {
    let mut out = b"songbird private group write\0".to_vec();
    out.extend([VERSION, class.code()]);
    out.extend(group);
    out.extend(epoch.to_be_bytes());
    out.extend(rev.to_be_bytes());
    out.extend(seq.to_be_bytes());
    out.extend(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_sorted_distinct_handles_on_the_declared_class() {
        let mut aad = vec![VERSION, Class::Members.code()];
        aad.extend([7; 16]);
        aad.extend([9; 16]);
        assert_eq!(Class::Members.handles(&aad).map(<[_]>::len), Some(2));
        assert!(Class::Post.handles(&aad).is_none());
        for len in [3, 17, 19, 33] {
            assert!(
                Class::Members
                    .handles(aad.get(..len).unwrap_or_default())
                    .is_none()
            );
        }
        aad.extend([9; 16]);
        assert!(Class::Members.handles(&aad).is_none());
        aad.truncate(18);
        aad.extend([6; 16]);
        assert!(Class::Members.handles(&aad).is_none());
        aad.splice(1..2, [Class::Add.code()]);
        assert!(Class::Add.handles(&aad).is_none());
    }
    #[test]
    fn proposal_bundles_are_bounded_and_require_both_frames() {
        for n in [0u32, 1, 32, 262_145, u32::MAX] {
            let bytes = [BUNDLE.as_slice(), &[1], &n.to_be_bytes(), &[0; 32]].concat();
            assert_eq!(unbundle(&bytes).is_some(), n == 1);
            assert!(!Class::Members.matches(&[1; 16], 0, &bytes));
            assert!(!Class::Add.matches(&[1; 16], 0, &bytes));
        }
        let all = [&b"one"[..], b"two", b"three"];
        let bytes = bundle(&all, b"commit").unwrap();
        assert_eq!(unbundle(&bytes), Some((all.to_vec(), &b"commit"[..])));
        for n in 0..bytes.len() - 5 {
            assert!(unbundle(&bytes[..n]).is_none());
        }
        assert!(bundle(&[], b"commit").is_none());
        assert!(bundle(&all, b"").is_none());
        assert!(bundle(&[&b"p"[..]; MAX_PROPOSALS], b"commit").is_some());
        assert!(bundle(&[&b"p"[..]; MAX_PROPOSALS + 1], b"commit").is_none());
    }

    #[test]
    fn a_change_of_members_brings_its_keys_and_an_add_may_bring_devices() {
        let commit = |class: Class| {
            let mut b = vec![0, 1, 0, 2, 16];
            b.extend([7; 16]);
            b.extend(3u64.to_be_bytes());
            b.extend([3, 2, VERSION, class.code(), 1, 1, 1, 2]);
            b
        };
        for (class, bare) in [(Class::Add, true), (Class::Members, false)] {
            let change = commit(class);
            assert_eq!(class.matches(&[7; 16], 3, &change), bare);
            let body = with_sealed(b"sealed", &change).unwrap();
            assert!(class.matches(&[7; 16], 3, &body));
            assert!(!class.matches(&[7; 16], 4, &body));
            assert_eq!(split_sealed(&body), Some((&b"sealed"[..], &change[..])));
            assert_eq!(class.change_handles(&body).map(<[_]>::len), Some(0));
            for n in 0..body.len() {
                assert!(!class.matches(&[7; 16], 3, &body[..n]));
            }
        }
        assert!(with_sealed(b"", b"change").is_none());
        assert!(with_sealed(b"sealed", b"").is_none());
        assert!(with_sealed(&vec![0; MAX_SEALED_KEYS + 1], b"change").is_none());
    }

    #[test]
    fn post_commitment_is_fixed_length_and_never_a_link() {
        let mut aad = vec![VERSION, Class::Post.code()];
        aad.extend([7; 32]);
        assert_eq!(Class::Post.handles(&aad), Some([].as_slice()));
        assert!(Class::Edit.handles(&aad).is_none());
        for len in 3..34 {
            assert!(Class::Post.handles(&aad[..len]).is_none());
        }
        aad.push(1);
        assert!(Class::Post.handles(&aad).is_none());
    }

    #[test]
    fn only_a_complete_private_message_for_this_group_epoch_and_class() {
        let mut b = vec![0, 1, 0, 2, 16];
        b.extend([7; 16]);
        b.extend(3u64.to_be_bytes());
        b.extend([1, 2, VERSION, 1, 1, 1, 1, 2]);
        assert!(Class::Post.matches(&[7; 16], 3, &b));
        assert!(!Class::Edit.matches(&[7; 16], 3, &b));
        assert!(!Class::Post.matches(&[1; 16], 3, &b));
        assert!(!Class::Post.matches(&[7; 16], 4, &b));
        for n in 0..b.len() {
            assert!(!Class::Post.matches(&[7; 16], 3, b.get(..n).unwrap_or_default()));
        }
        b.push(0);
        assert!(!Class::Post.matches(&[7; 16], 3, &b));
    }
}
