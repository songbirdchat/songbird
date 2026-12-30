//! Separate version 1 log. No device index, roster, tree or reader cursor.
//! The HTTP boundary is responsible for admitting a new group.
mod repair;
mod rpc;
pub use repair::RepairTarget;
pub mod wake;
use crate::{Registry, RegistryError, bytes, id32, int, u64_of, var};
use aws_lc_rs::digest::{SHA256, digest};
use bytes::Bytes;
use songbird_proto::private_group::{ASK_RECORD, Class, EDIT_RECORD, KEYS, POST_RECORD, statement};
use songbird_surreal::Value;

type Result<T> = std::result::Result<T, RegistryError>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub epoch: u64,
    pub rev: u64,
    pub seq: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    /// Hash only. A read request presents the original bearer capability.
    pub read: [u8; 32],
    pub post: [u8; 32],
    pub edit: [u8; 32],
    pub add: [u8; 32],
    pub members: [u8; 32],
    /// Everyone in the group has this one: it can only ask the admins for something.
    pub ask: [u8; 32],
    pub admin: [u8; 32],
}

fn hash(input: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    out.copy_from_slice(digest(&SHA256, input).as_ref());
    out
}

impl Keys {
    #[must_use]
    pub fn read_hash(key: &[u8; 16]) -> [u8; 32] {
        hash(key)
    }

    const fn public(&self) -> [[u8; 32]; KEYS] {
        [
            self.post,
            self.edit,
            self.add,
            self.members,
            self.ask,
            self.admin,
        ]
    }

    fn roles(&self) -> Vec<u8> {
        self.public().concat()
    }

    fn validate(&self) -> Result<()> {
        let keys = self.public();
        if self.read == [0; 32] || keys.contains(&self.read) {
            return Err(RegistryError::Shape);
        }
        for (i, key) in keys.iter().enumerate() {
            if !songbird_keys::ed25519_public_key_ok(key) || keys.iter().take(i).any(|k| k == key) {
                return Err(RegistryError::Shape);
            }
        }
        Ok(())
    }
}

pub struct Head {
    pub position: Position,
    pub keys: Keys,
    pub winner: [u8; 32],
}

impl Head {
    fn parse(v: &Value) -> Result<Option<Self>> {
        if matches!(v, Value::Null) {
            return Ok(None);
        }
        let num = |name| v.get(name).and_then(u64_of).ok_or(RegistryError::Shape);
        let id = |name| v.get(name).and_then(id32).ok_or(RegistryError::Shape);
        let roles = v
            .get("roles")
            .and_then(Value::as_bytes)
            .ok_or(RegistryError::Shape)?;
        let ([post, edit, add, members, ask, admin], []) = roles.as_chunks::<32>() else {
            return Err(RegistryError::Shape);
        };
        let keys = Keys {
            read: id("access")?,
            post: *post,
            edit: *edit,
            add: *add,
            members: *members,
            ask: *ask,
            admin: *admin,
        };
        keys.validate()?;
        Ok(Some(Self {
            position: Position {
                epoch: num("epoch")?,
                seq: num("seq")?,
                rev: num("rev")?,
            },
            keys,
            winner: id("last")?,
        }))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResultOfWrite {
    Stored,
    Replay,
}

fn stale(k: &str) -> Option<RegistryError> {
    match k {
        "Thrown:stale" => Some(RegistryError::StaleEpoch),
        s if s.contains("AlreadyExists") => Some(RegistryError::Exists),
        _ => None,
    }
}

impl Registry {
    /// Store the initial public capabilities for an admitted version 1 group.
    ///
    /// # Errors
    /// Malformed keys, duplicate group or unavailable database.
    pub async fn new_private_group(&self, g: &[u8; 16], k: &Keys) -> Result<()> {
        k.validate()?;
        let sql = "CREATE pg1_head:[$g] SET epoch=0, seq=0, rev=0, access=$a,
                   roles=$r, last=$z RETURN NONE;";
        self.retry(
            sql,
            || {
                vec![
                    var("g", bytes(g)),
                    var("a", bytes(&k.read)),
                    var("r", bytes(&k.roles())),
                    var("z", bytes(&[0; 32])),
                ]
            },
            stale,
            |_| Ok(()),
        )
        .await
    }

    /// Missing and unauthorized groups have the same reply.
    ///
    /// # Errors
    /// Invalid stored state or database error.
    pub async fn private_head(&self, g: &[u8; 16], key: &[u8; 16]) -> Result<Option<Head>> {
        let v = self
            .db
            .query1(
                "SELECT epoch, seq, rev, access, roles, last FROM pg1_head:[$g] WHERE access=$a;",
                vec![var("g", bytes(g)), var("a", bytes(&Keys::read_hash(key)))],
            )
            .await?;
        let list = crate::rows(v);
        list.first().map_or(Ok(None), Head::parse)
    }

    /// One exact slot. Old capabilities can fetch only their own epoch, including
    /// its closing commit. Expiry is enforced even if the sweep has not run.
    ///
    /// # Errors
    /// An out-of-range slot or database error.
    pub async fn private_entry(
        &self,
        g: &[u8; 16],
        epoch: u64,
        seq: u64,
        key: &[u8; 16],
    ) -> Result<Option<Bytes>> {
        self.private_record(g, epoch, seq, key)
            .await?
            .map(repair::payload)
            .transpose()
    }

    /// Return the complete signed record for client-side verification.
    ///
    /// # Errors
    /// Malformed position or unavailable store.
    pub async fn private_record(
        &self,
        g: &[u8; 16],
        epoch: u64,
        seq: u64,
        key: &[u8; 16],
    ) -> Result<Option<Bytes>> {
        if seq == 0 || i64::try_from(seq).is_err() || i64::try_from(epoch).is_err() {
            return Err(RegistryError::Shape);
        }
        let sql = "SELECT VALUE body FROM pg1_entry:[$g,$s]
                   WHERE epoch=$e AND access=$a AND at > time::now() - 30d;";
        let v = self
            .db
            .query1(
                sql,
                vec![
                    var("g", bytes(g)),
                    var("s", int(seq)),
                    var("e", int(epoch)),
                    var("a", bytes(&Keys::read_hash(key))),
                ],
            )
            .await?;
        Ok(crate::rows(v).first().and_then(Value::as_bytes).cloned())
    }

    async fn private_current(&self, g: &[u8; 16]) -> Result<Head> {
        let row = self
            .db
            .query1(
                "SELECT epoch, seq, rev, access, roles, last FROM ONLY pg1_head:[$g];",
                vec![var("g", bytes(g))],
            )
            .await?;
        Head::parse(&row)?.ok_or(RegistryError::NotFound)
    }

    /// Append an authorized post at exactly the next global sequence. The
    /// epoch and revision are compared again inside the write transaction.
    ///
    /// # Errors
    /// Invalid class or signature, stale position or database error.
    pub async fn private_post(
        &self,
        g: &[u8; 16],
        pos: Position,
        body: &[u8],
        signature: &[u8; 64],
    ) -> Result<ResultOfWrite> {
        self.private_write(g, pos, Class::Post, body, signature, None)
            .await
    }

    /// Append an encrypted group edit under the current edit authority.
    ///
    /// # Errors
    /// Invalid class or signature, stale position or database error.
    pub async fn private_edit(
        &self,
        g: &[u8; 16],
        pos: Position,
        body: &[u8],
        signature: &[u8; 64],
    ) -> Result<ResultOfWrite> {
        self.private_write(g, pos, Class::Edit, body, signature, None)
            .await
    }

    /// Append a request to the admins, signed with the key everyone in the group has.
    ///
    /// # Errors
    /// Invalid class or signature, stale position or database error.
    pub async fn private_ask(
        &self,
        g: &[u8; 16],
        pos: Position,
        body: &[u8],
        signature: &[u8; 64],
    ) -> Result<ResultOfWrite> {
        self.private_write(g, pos, Class::Ask, body, signature, None)
            .await
    }

    async fn private_write(
        &self,
        g: &[u8; 16],
        pos: Position,
        class: Class,
        body: &[u8],
        signature: &[u8; 64],
        stamp: Option<songbird_proto::envelope::Stamp>,
    ) -> Result<ResultOfWrite> {
        if !class.matches(g, pos.epoch, body) || pos.seq >= i64::MAX.unsigned_abs() {
            return Err(RegistryError::Shape);
        }
        let head = self.private_current(g).await?;
        if (head.position.epoch, head.position.rev) != (pos.epoch, pos.rev) {
            return Err(RegistryError::StaleEpoch);
        }
        let seq = pos.seq + 1;
        let signed = statement(g, pos.epoch, pos.rev, seq, class, body);
        let (public, tag) = match class {
            Class::Post => (&head.keys.post, POST_RECORD),
            Class::Edit => (&head.keys.edit, EDIT_RECORD),
            Class::Ask => (&head.keys.ask, ASK_RECORD),
            Class::Add | Class::Members => return Err(RegistryError::Shape),
        };
        verify(public, &signed, signature)?;
        let signed_entry = [tag.as_slice(), signature.as_slice(), body].concat();
        let stamped = stamp.map(|s| s.prepend(&signed_entry));
        let entry = stamped.as_deref().unwrap_or(&signed_entry);
        let sql = "BEGIN TRANSACTION;
             LET $h = (SELECT epoch, rev, seq FROM ONLY pg1_head:[$g]);
             IF $h = NONE OR $h.epoch != $e OR $h.rev != $v OR $h.seq != $prev { THROW 'songbird:stale' };
             CREATE pg1_entry:[$g,$s] SET epoch=$e, access=$a, body=$b, at=time::now() RETURN NONE;
             UPDATE pg1_head:[$g] SET seq=$s RETURN NONE;
             COMMIT TRANSACTION;";
        let result = self
            .retry(
                sql,
                || {
                    vec![
                        var("g", bytes(g)),
                        var("e", int(pos.epoch)),
                        var("v", int(pos.rev)),
                        var("s", int(seq)),
                        var("prev", int(pos.seq)),
                        var("a", bytes(&head.keys.read)),
                        var("b", bytes(entry)),
                    ]
                },
                stale,
                |_| Ok(ResultOfWrite::Stored),
            )
            .await;
        if matches!(
            result,
            Err(RegistryError::StaleEpoch | RegistryError::Exists)
        ) {
            // The first successful insert fixes the stamp time and key. Never
            // replace it on retry, even after the service rotates keys.
            let query = "SELECT VALUE body FROM pg1_entry:[$g,$s]
                         WHERE epoch=$e AND access=$a AND at > time::now() - 30d;";
            let v = self
                .db
                .query1(
                    query,
                    vec![
                        var("g", bytes(g)),
                        var("s", int(seq)),
                        var("e", int(pos.epoch)),
                        var("a", bytes(&head.keys.read)),
                    ],
                )
                .await?;
            let saved = crate::rows(v);
            if saved.first().and_then(Value::as_bytes).is_some_and(|b| {
                if stamp.is_some() {
                    songbird_proto::envelope::Stamp::split(b).is_ok_and(|(_, r)| r == signed_entry)
                } else {
                    b.as_ref() == entry
                }
            }) {
                return Ok(ResultOfWrite::Replay);
            }
            return Err(RegistryError::StaleEpoch);
        }
        result
    }

    /// Remove expired encrypted entries, including their old read hashes, and have phones
    /// renew addresses that are about to expire.
    ///
    /// # Errors
    /// Database unavailable.
    pub async fn purge_private_groups(&self) -> Result<()> {
        self.db
            .exec("DELETE pg1_request WHERE at <= time::now() - 7d; DELETE pg1_link WHERE expires <= time::now(); DELETE pg1_entry WHERE at <= time::now() - 30d; DELETE pg1_wake WHERE at <= time::now() - 30d; DELETE pg1_last WHERE at <= time::now() - 7d;", vec![])
            .await?;
        self.renew_private_wakes().await
    }
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys([redacted])")
    }
}
impl std::fmt::Debug for Head {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Head([redacted])")
    }
}

/// A proposed epoch transition. Role public keys cannot change on an ordinary add.
#[derive(Clone, Copy)]
pub struct Change<'a> {
    pub class: Class,
    pub next: Keys,
    pub body: &'a [u8],
}
impl std::fmt::Debug for Change<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Change([redacted])")
    }
}

impl Change<'_> {
    /// Signed by the appropriate current role, and by the current admin for
    /// any change beyond ordinary additions. Bind every successor key.
    ///
    /// # Errors
    /// Unexpected MLS header, oversized payload, invalid keys or position.
    pub fn statement(&self, g: &[u8; 16], pos: Position) -> Result<Vec<u8>> {
        if !matches!(self.class, Class::Add | Class::Members)
            || !self.class.matches(g, pos.epoch, self.body)
            || [pos.epoch, pos.rev, pos.seq]
                .iter()
                .any(|&v| v >= i64::MAX.unsigned_abs())
        {
            return Err(RegistryError::Shape);
        }
        self.next.validate()?;
        let mut msg = statement(g, pos.epoch, pos.rev, pos.seq + 1, self.class, self.body);
        msg.extend(self.next.read);
        msg.extend(self.next.roles());
        Ok(msg)
    }

    fn revoked(&self) -> Result<Value> {
        let removed = if self.class == Class::Members {
            self.class
                .change_handles(self.body)
                .ok_or(RegistryError::Shape)?
        } else {
            &[]
        };
        Ok(Value::Array(removed.iter().map(|h| bytes(h)).collect()))
    }

    fn check(&self, current: &Keys, proof: &Proof<'_>) -> Result<()> {
        if self.next.read == current.read {
            return Err(RegistryError::Shape);
        }
        let role = match self.class {
            Class::Add if self.next.roles() == current.roles() && proof.admin.is_none() => {
                current.add
            }
            Class::Members => {
                let old = current.public();
                if self.next.public().iter().any(|k| old.contains(k)) {
                    return Err(RegistryError::Shape);
                }
                let admin = proof.admin.ok_or(RegistryError::NotFound)?;
                verify(&current.admin, proof.input, admin)?;
                current.members
            }
            _ => return Err(RegistryError::Shape),
        };
        verify(&role, proof.input, proof.signature)
    }
}

struct Proof<'a> {
    input: &'a [u8],
    signature: &'a [u8; 64],
    admin: Option<&'a [u8; 64]>,
}
impl Proof<'_> {
    fn winner(
        &self,
        g: &[u8; 16],
        rev: u64,
        admission: Option<(&joins::Admission, &[u8; 64])>,
    ) -> [u8; 32] {
        if let Some((a, proof2)) = admission {
            hash(
                &[
                    self.fingerprint().as_slice(),
                    &joins::decision(g, rev, a, self.input),
                    proof2,
                    a.approval.as_ref().map_or(&[][..], |s| s.as_slice()),
                ]
                .concat(),
            )
        } else {
            self.fingerprint()
        }
    }

    fn fingerprint(&self) -> [u8; 32] {
        let mut state = aws_lc_rs::digest::Context::new(&SHA256);
        state.update(&hash(self.input));
        state.update(self.signature);
        if let Some(admin) = self.admin {
            state.update(admin);
        }
        let mut out = [0; 32];
        out.copy_from_slice(state.finish().as_ref());
        out
    }
}
fn verify(key: &[u8; 32], input: &[u8], signature: &[u8; 64]) -> Result<()> {
    if songbird_keys::ed25519_verify(key, input, signature) {
        Ok(())
    } else {
        Err(RegistryError::NotFound)
    }
}

/// Order the commit, move the addresses of the revision it ends to their last wake-up, and
/// publish the next epoch's keys: all or nothing.
const COMMIT: &str = concat!(
    "BEGIN TRANSACTION;
             LET $h = (SELECT epoch, rev, seq FROM ONLY pg1_head:[$g]);
             IF $h = NONE OR $h.epoch != $e OR $h.rev != $v OR $h.seq != $prev { THROW 'songbird:stale' };
             IF $join {
                LET $l = (SELECT grp,max,uses,approval,expires FROM ONLY pg1_link:[$link]);
                LET $q = (SELECT grp,at FROM ONLY pg1_request:[$link,$req]);
                IF $l = NONE OR $l.grp != $g OR $l.uses >= $l.max OR $l.expires <= time::now()
                  OR ($l.approval AND !$approved) OR $q = NONE OR $q.grp != $g OR $q.at <= time::now() - 7d { THROW 'songbird:stale' };
                UPDATE pg1_link:[$link] SET uses+=1 RETURN NONE;
                IF $l.uses + 1 >= $l.max {
                    DELETE pg1_request WHERE grp=$g AND record::id(id)[0]=$link RETURN NONE;
                } ELSE {
                    DELETE pg1_request:[$link,$req] RETURN NONE;
                };
             };
             IF array::len($revoked) > 0 {
                DELETE pg1_link WHERE grp=$g AND record::id(id)[0] IN $revoked RETURN NONE;
                DELETE pg1_request WHERE grp=$g AND record::id(id)[0] IN $revoked RETURN NONE;
             };
             CREATE pg1_entry:[$g,$s] SET epoch=$e, access=$a, body=$b, at=time::now() RETURN NONE;
             ",
    wake::last_wake!(),
    "
             UPDATE pg1_head:[$g] SET epoch+=1, rev+=1, seq=$s, access=$next, roles=$roles, last=$winner RETURN NONE;
             COMMIT TRANSACTION;"
);

impl Registry {
    /// Order an encrypted commit and publish the next epoch's capabilities atomically.
    /// The closing commit remains readable with the old epoch's read key only.
    ///
    /// # Errors
    /// Invalid permissions, malformed data, competing writer or database unavailable.
    pub async fn private_commit(
        &self,
        g: &[u8; 16],
        pos: Position,
        change: &Change<'_>,
        signature: &[u8; 64],
        admin: Option<&[u8; 64]>,
    ) -> Result<ResultOfWrite> {
        self.commit_private(g, pos, change, signature, admin, None)
            .await
    }

    async fn commit_private(
        &self,
        g: &[u8; 16],
        pos: Position,
        change: &Change<'_>,
        signature: &[u8; 64],
        admin: Option<&[u8; 64]>,
        admission: Option<(&joins::Admission, &[u8; 64])>,
    ) -> Result<ResultOfWrite> {
        let input = change.statement(g, pos)?;
        let proof = Proof {
            input: &input,
            signature,
            admin,
        };
        let winner = proof.winner(g, pos.rev, admission);
        let head = self.private_current(g).await?;
        if head.position != pos {
            return replay(&head, pos, &winner);
        }
        change.check(&head.keys, &proof)?;
        let handles = change
            .class
            .change_handles(change.body)
            .ok_or(RegistryError::Shape)?;
        if change.class == Class::Add && admission.map(|(a, _)| &a.handle) != handles.first() {
            return Err(RegistryError::Shape);
        }
        let mut link = [0; 16];
        let mut request = [0; 32];
        let mut approved = false;
        if let Some((a, member)) = admission {
            verify(
                &head.keys.add,
                &joins::decision(g, pos.rev, a, &input),
                member,
            )?;
            link = a.handle;
            request = a.request;
            if let Some(sig) = &a.approval {
                verify(
                    &head.keys.admin,
                    &joins::decision(g, pos.rev, a, &input),
                    sig,
                )?;
                approved = true;
            }
        }
        let revoked = change.revoked()?;
        let roles = change.next.roles();
        let entry = repair::encode(change, pos, signature, admin);
        let result = self
            .retry(
                COMMIT,
                || {
                    vec![
                        var("join", Value::Bool(admission.is_some())),
                        var("link", bytes(&link)),
                        var("req", bytes(&request)),
                        var("approved", Value::Bool(approved)),
                        var("revoked", revoked.clone()),
                        var("g", bytes(g)),
                        var("e", int(pos.epoch)),
                        var("v", int(pos.rev)),
                        var("prev", int(pos.seq)),
                        var("s", int(pos.seq + 1)),
                        var("a", bytes(&head.keys.read)),
                        var("b", bytes(&entry)),
                        var("next", bytes(&change.next.read)),
                        var("roles", bytes(&roles)),
                        var("winner", bytes(&winner)),
                        var("bind", wake::bind(g, pos.rev)),
                    ]
                },
                stale,
                |_| Ok(ResultOfWrite::Stored),
            )
            .await;
        match result {
            Err(RegistryError::StaleEpoch | RegistryError::Exists) => {
                replay(&self.private_current(g).await?, pos, &winner)
            }
            other => other,
        }
    }
}

fn replay(head: &Head, pos: Position, winner: &[u8; 32]) -> Result<ResultOfWrite> {
    if head.position.epoch == pos.epoch + 1 && head.winner == *winner {
        Ok(ResultOfWrite::Replay)
    } else {
        Err(RegistryError::StaleEpoch)
    }
}

/// A specific unconsumed add. A void never rewinds the sequence or revision.
/// Limited to the tip until clients have a verified recovery path for later writes.
#[derive(Clone, Copy)]
pub struct VoidTarget {
    pos: Position,
    winner: [u8; 32],
    previous: [u8; 32],
}
impl std::fmt::Debug for VoidTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VoidTarget([redacted])")
    }
}
impl VoidTarget {
    #[must_use]
    pub fn statement(&self, g: &[u8; 16]) -> Vec<u8> {
        let mut out = songbird_proto::private_group::VOID.to_vec();
        out.extend(g);
        out.extend(self.pos.epoch.to_be_bytes());
        out.extend(self.pos.rev.to_be_bytes());
        out.extend(self.pos.seq.to_be_bytes());
        out.extend(self.winner);
        out.extend(self.previous);
        out
    }
}
impl Registry {
    /// Look up the latest addition using the preceding epoch's read capability.
    /// This also works when the submitted new read hash is wrong.
    ///
    /// # Errors
    /// Malformed position or database error.
    pub async fn private_void_target(
        &self,
        g: &[u8; 16],
        epoch: u64,
        seq: u64,
        key: &[u8; 16],
    ) -> Result<Option<VoidTarget>> {
        let Some(body) = self.private_entry(g, epoch, seq, key).await? else {
            return Ok(None);
        };
        if !Class::Add.matches(g, epoch, &body) {
            return Ok(None);
        }
        let head = self.private_current(g).await?;
        if head.position.seq != seq || head.position.epoch != epoch + 1 {
            return Ok(None);
        }
        Ok(Some(VoidTarget {
            pos: head.position,
            winner: head.winner,
            previous: Keys::read_hash(key),
        }))
    }

    /// Replace the disputed addition with a signed void at the same slot.
    /// Only the unchanged admin key can do this. Never roll back past a post.
    ///
    /// # Errors
    /// Missing authorization, stale target, expired entry or database failure.
    pub async fn private_void(
        &self,
        g: &[u8; 16],
        v: VoidTarget,
        signature: &[u8; 64],
    ) -> Result<()> {
        let head = self.private_current(g).await?;
        if head.position != v.pos || head.winner != v.winner || v.pos.rev >= i64::MAX.unsigned_abs()
        {
            return Err(RegistryError::StaleEpoch);
        }
        let mut record = v.statement(g);
        verify(&head.keys.admin, &record, signature)?;
        record.extend(signature);
        let sql = concat!(
            "BEGIN TRANSACTION;
             LET $h = (SELECT epoch, rev, seq, last FROM ONLY pg1_head:[$g]);
             IF $h = NONE OR $h.epoch != $e OR $h.rev != $v OR $h.seq != $s OR $h.last != $w { THROW 'songbird:stale' };
             LET $ent = (SELECT access, epoch, at FROM ONLY pg1_entry:[$g,$s]);
             IF $ent = NONE OR $ent.access != $a OR $ent.epoch != $e - 1 OR $ent.at <= time::now() - 30d { THROW 'songbird:stale' };
             UPDATE pg1_entry:[$g,$s] SET body=$b RETURN NONE;
             ",
            wake::last_wake!(),
            "
             UPDATE pg1_head:[$g] SET epoch-=1, rev+=1, access=$a, last=$z RETURN NONE;
             COMMIT TRANSACTION;"
        );
        self.retry(
            sql,
            || {
                vec![
                    var("g", bytes(g)),
                    var("e", int(v.pos.epoch)),
                    var("v", int(v.pos.rev)),
                    var("s", int(v.pos.seq)),
                    var("w", bytes(&v.winner)),
                    var("a", bytes(&v.previous)),
                    var("b", bytes(&record)),
                    var("z", bytes(&[0; 32])),
                    var("bind", wake::bind(g, v.pos.rev)),
                ]
            },
            stale,
            |_| Ok(()),
        )
        .await
    }
}
pub mod joins;

impl Registry {
    /// Refuse startup while any prelaunch group data or delivery work remains.
    /// # Errors
    /// Any database failure.
    pub async fn legacy_groups_empty(&self) -> Result<bool> {
        // SurrealDB rejects reads of nonexistent tables. A fresh database
        // should never need to create the retired schema just to check it.
        let info = self.db.query1("INFO FOR DB;", vec![]).await?;
        let tables = info.get("tables").ok_or(RegistryError::Shape)?;
        if tables.get("pg1_head").is_none() {
            return Err(RegistryError::Shape);
        }
        // Only these fixed names enter the query, never values from INFO.
        let mut checks = Vec::new();
        for table in [
            "pg_head",
            "pg_entry",
            "pg_link",
            "pg_request",
            "pg_wake",
            "grp",
            "grp_log",
            "grp_prune",
            "grp_fanout",
            "grp_link",
            "grp_req",
            "cmty",
            "cmty_grp",
        ] {
            if tables.get(table).is_some() {
                checks.push(format!("count(SELECT id FROM {table} LIMIT 1)=0"));
            }
        }
        if tables.get("gavatar").is_some() {
            checks.push("count(SELECT id FROM gavatar WHERE replaced_at=NONE LIMIT 1)=0".into());
        }
        if checks.is_empty() {
            return Ok(true);
        }
        let query = format!("RETURN {};", checks.join(" AND "));
        match self.db.query1(&query, vec![]).await? {
            Value::Bool(empty) => Ok(empty),
            _ => Err(RegistryError::Shape),
        }
    }
}
