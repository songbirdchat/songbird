//! An admin can replace a rejected add with a corrective MLS commit. The
//! replacement certifies the exact range of quarantined slots. The old
//! branch stays readable under its own keys until the original expiry.
use super::{
    Change, Class, Keys, Position, Registry, RegistryError, Result, ResultOfWrite, bytes, hash,
    int, stale, var, verify, wake,
};
use bytes::Bytes;
use songbird_proto::private_group::REPAIR;

use songbird_proto::private_group::{
    ADD_RECORD as ADD, ASK_RECORD, EDIT_RECORD, KEYS_LEN, MEMBERS_RECORD, POST_RECORD,
};
const HEADER: usize = 4 + 8 + 32 + 64;

// Retain the signed add, including its proposed read hash, so a dispute can
// prove that the *same* role authority still governs the original slot.
pub(super) fn encode(
    change: &Change<'_>,
    pos: Position,
    signature: &[u8; 64],
    admin: Option<&[u8; 64]>,
) -> Vec<u8> {
    let mut entry = Vec::new();
    entry.extend(if change.class == Class::Add {
        ADD
    } else {
        MEMBERS_RECORD
    });
    entry.extend(pos.rev.to_be_bytes());
    entry.extend(change.next.read);
    entry.extend(signature);
    if let Some(admin) = admin {
        entry.extend(admin);
        entry.extend(change.next.roles());
    }
    entry.extend(change.body);
    entry
}

pub(super) fn payload(entry: Bytes) -> Result<Bytes> {
    let entry = if let Ok((_, body)) = songbird_proto::envelope::Stamp::split(&entry) {
        entry.slice_ref(body)
    } else {
        entry
    };
    let n = if entry.starts_with(ADD) {
        HEADER
    } else if entry.starts_with(MEMBERS_RECORD) {
        HEADER + 64 + KEYS_LEN
    } else if [POST_RECORD, EDIT_RECORD, ASK_RECORD]
        .iter()
        .any(|tag| entry.starts_with(*tag))
    {
        4 + 64
    } else {
        return Ok(entry);
    };
    if entry.len() <= n {
        return Err(RegistryError::Shape);
    }
    Ok(entry.slice(n..))
}

fn field<const N: usize>(r: &mut &[u8]) -> Result<[u8; N]> {
    let (a, b) = r.split_first_chunk().ok_or(RegistryError::Shape)?;
    *r = b;
    Ok(*a)
}

/// Issued only after checking the original add against the current role keys.
#[derive(Clone, Copy)]
pub struct RepairTarget {
    group: [u8; 16],
    epoch: u64,
    seq: u64,
    previous: [u8; 32],
    original: [u8; 32],
    head: Position,
    winner: [u8; 32],
}

impl RepairTarget {
    /// A correction signs the original slot, observed head, new keys and
    /// complete encrypted membership commit. No unbounded tail scanning.
    ///
    /// # Errors
    /// Wrong group, class, key reuse or malformed commit.
    pub fn statement(&self, g: &[u8; 16], change: &Change<'_>) -> Result<Vec<u8>> {
        if self.group != *g
            || change.class != Class::Members
            || change.next.read == self.previous
            || !Class::Members.matches(g, self.epoch, change.body)
            || self.head.rev >= i64::MAX.unsigned_abs()
        {
            return Err(RegistryError::Shape);
        }
        change.next.validate()?;
        let mut out = REPAIR.to_vec();
        out.extend(g);
        for n in [
            self.epoch,
            self.seq,
            self.head.epoch,
            self.head.rev,
            self.head.seq,
        ] {
            out.extend(n.to_be_bytes());
        }
        out.extend(self.previous);
        out.extend(self.original);
        out.extend(self.winner);
        out.extend(change.next.read);
        out.extend(change.next.roles());
        out.extend(change.body);
        Ok(out)
    }
}

impl Registry {
    /// Authenticate a disputed add with the preceding read capability.
    /// No later membership-key rotation can be crossed.
    ///
    /// # Errors
    /// Malformed data or database failure.
    pub async fn private_repair_target(
        &self,
        g: &[u8; 16],
        epoch: u64,
        seq: u64,
        key: &[u8; 16],
    ) -> Result<Option<RepairTarget>> {
        let Some(raw) = self.private_record(g, epoch, seq, key).await? else {
            return Ok(None);
        };
        let Some(mut body) = raw.strip_prefix(ADD) else {
            return Ok(None);
        };
        let head = self.private_current(g).await?;
        if head.position.epoch <= epoch || head.position.seq < seq {
            return Ok(None);
        }
        let rev = u64::from_be_bytes(field(&mut body)?);
        let next = Keys {
            read: field(&mut body)?,
            ..head.keys
        };
        let signature = field(&mut body)?;
        let add = Change {
            class: Class::Add,
            next,
            body,
        };
        let input = add.statement(
            g,
            Position {
                epoch,
                rev,
                seq: seq.checked_sub(1).ok_or(RegistryError::Shape)?,
            },
        )?;
        if verify(&head.keys.add, &input, &signature).is_err() {
            return Ok(None);
        }
        Ok(Some(RepairTarget {
            group: *g,
            epoch,
            seq,
            previous: Keys::read_hash(key),
            original: hash(body),
            head: head.position,
            winner: head.winner,
        }))
    }

    /// Atomically put a signed correction at the disputed slot. The next
    /// write follows the old high-water mark, never the disputed sequence.
    ///
    /// # Errors
    /// Stale head, expired slot, invalid proofs or storage failure.
    pub async fn private_repair(
        &self,
        g: &[u8; 16],
        target: RepairTarget,
        change: &Change<'_>,
        members: &[u8; 64],
        admin: &[u8; 64],
    ) -> Result<ResultOfWrite> {
        let mut record = target.statement(g, change)?;
        let proof = super::Proof {
            input: &record,
            signature: members,
            admin: Some(admin),
        };
        let winner = proof.fingerprint();
        let head = self.private_current(g).await?;
        if head.winner == winner && head.position.rev == target.head.rev + 1 {
            return Ok(ResultOfWrite::Replay);
        }
        if head.position != target.head || head.winner != target.winner {
            return Err(RegistryError::StaleEpoch);
        }
        change.check(&head.keys, &proof)?;
        let revoked = change.revoked()?;
        record.extend(members);
        record.extend(admin);
        let sql = concat!(
            "BEGIN TRANSACTION;
            LET $h = (SELECT epoch,rev,seq,last FROM ONLY pg1_head:[$g]);
            IF $h = NONE OR $h.epoch != $e OR $h.rev != $v OR $h.seq != $s OR $h.last != $w { THROW 'songbird:stale' };
            LET $ent = (SELECT access,epoch,at FROM ONLY pg1_entry:[$g,$slot]);
            IF $ent = NONE OR $ent.access != $a OR $ent.epoch != $old OR $ent.at <= time::now() - 30d { THROW 'songbird:stale' };
            UPDATE pg1_entry:[$g,$slot] SET body=$b RETURN NONE;
            ",
            wake::last_wake!(),
            "
            IF array::len($revoked) > 0 {
                DELETE pg1_link WHERE grp=$g AND record::id(id)[0] IN $revoked RETURN NONE;
                DELETE pg1_request WHERE grp=$g AND record::id(id)[0] IN $revoked RETURN NONE;
            };
            UPDATE pg1_head:[$g] SET epoch=$old+1, rev+=1, access=$next, roles=$roles, last=$winner RETURN NONE;
            COMMIT TRANSACTION;"
        );
        self.retry(
            sql,
            || {
                vec![
                    var("g", bytes(g)),
                    var("e", int(target.head.epoch)),
                    var("v", int(target.head.rev)),
                    var("s", int(target.head.seq)),
                    var("w", bytes(&target.winner)),
                    var("slot", int(target.seq)),
                    var("revoked", revoked.clone()),
                    var("a", bytes(&target.previous)),
                    var("old", int(target.epoch)),
                    var("b", bytes(&record)),
                    var("next", bytes(&change.next.read)),
                    var("roles", bytes(&change.next.roles())),
                    var("winner", bytes(&winner)),
                    var("bind", wake::bind(g, target.head.rev)),
                ]
            },
            stale,
            |_| Ok(ResultOfWrite::Stored),
        )
        .await
    }
}
impl std::fmt::Debug for RepairTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RepairTarget([redacted])")
    }
}
