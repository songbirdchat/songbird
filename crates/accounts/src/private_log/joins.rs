//! Anonymous, bounded version 1 link requests. Handles are single-use
//! registrations. No joiner's account, device or KeyPackage in cleartext.
use super::{
    Change, Class, Keys, Position, Registry, RegistryError, Result, ResultOfWrite, Value, bytes,
    hash, int, stale, var, verify,
};
use bytes::Bytes;
type Id = [u8; 16];

pub struct Link {
    pub handle: Id,
    pub sha: [u8; 32],
    pub expires: u64,
    pub max: u32,
    pub approval: bool,
}
impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Link(..)")
    }
}
impl Link {
    #[must_use]
    pub fn statement(&self, g: &Id, rev: u64) -> Vec<u8> {
        [
            b"pg1 register link\0".as_slice(),
            g,
            &rev.to_be_bytes(),
            &self.handle,
            &self.sha,
            &self.expires.to_be_bytes(),
            &self.max.to_be_bytes(),
            &[u8::from(self.approval)],
        ]
        .concat()
    }
}
pub struct Admission {
    pub handle: Id,
    pub request: [u8; 32],
    pub approval: Option<[u8; 64]>,
}
impl std::fmt::Debug for Admission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Admission(..)")
    }
}
#[must_use]
pub fn requests(g: &Id, rev: u64, key: &Id) -> Vec<u8> {
    [
        b"pg1 read requests\0".as_slice(),
        g,
        &rev.to_be_bytes(),
        &Keys::read_hash(key),
    ]
    .concat()
}
/// Empty change means decline. Approval binds the precise proposed transition.
#[must_use]
pub fn decision(g: &Id, rev: u64, a: &Admission, change: &[u8]) -> Vec<u8> {
    [
        b"pg1 decide request\0".as_slice(),
        g,
        &rev.to_be_bytes(),
        &a.handle,
        &a.request,
        &hash(change),
    ]
    .concat()
}
impl Registry {
    /// Register a bounded, expiring link with the current admin authority.
    /// # Errors
    /// Invalid limits, proof or revision, conflicting handle or unavailable storage.
    pub async fn private_link(&self, g: &Id, rev: u64, l: &Link, sig: &[u8; 64]) -> Result<()> {
        if l.max == 0 || l.sha == [0; 32] || i64::try_from(l.expires).is_err() {
            return Err(RegistryError::Shape);
        }
        let head = self.private_current(g).await?;
        if head.position.rev != rev {
            return Err(RegistryError::StaleEpoch);
        }
        verify(&head.keys.admin, &l.statement(g, rev), sig)?;
        let sql="BEGIN TRANSACTION;
          LET $h = (SELECT rev FROM ONLY pg1_head:[$g]);
          LET $now = time::unix(time::now());
          IF $h = NONE OR $h.rev != $v OR $exp <= $now OR $exp > $now + 31536000 { THROW 'songbird:stale' };
          LET $old = (SELECT grp,sha,max,approval,expires FROM ONLY pg1_link:[$link]);
          IF $old != NONE {
              IF $old.grp != $g OR $old.sha != $sha OR $old.max != $max OR $old.approval != $approval
                  OR $old.expires != time::from_unix($exp) { THROW 'songbird:stale' };
          } ELSE {
              DELETE pg1_link WHERE grp=$g AND (expires <= time::now() OR uses >= max) RETURN NONE;
              IF count((SELECT VALUE id FROM pg1_link WHERE grp=$g)) >= 16 { THROW 'songbird:stale' };
              CREATE pg1_link:[$link] SET grp=$g, sha=$sha, max=$max, uses=0, approval=$approval, expires=time::from_unix($exp) RETURN NONE;
          };
          UPDATE pg1_head:[$g] SET rev=$v RETURN NONE;
          COMMIT TRANSACTION;";
        self.retry(
            sql,
            || {
                vec![
                    var("g", bytes(g)),
                    var("v", int(rev)),
                    var("link", bytes(&l.handle)),
                    var("sha", bytes(&l.sha)),
                    var("max", int(u64::from(l.max))),
                    var("approval", Value::Bool(l.approval)),
                    var("exp", int(l.expires)),
                ]
            },
            stale,
            |_| Ok(()),
        )
        .await
    }

    /// Keep a retry of the same opaque request at its original deadline.
    /// # Errors
    /// Invalid bearer, expired or full link, malformed request or database failure.
    pub async fn private_request(&self, handle: &Id, auth: &[u8; 32], body: &[u8]) -> Result<()> {
        if !(100..=16384).contains(&body.len()) {
            return Err(RegistryError::Shape);
        }
        let sql="BEGIN TRANSACTION;
          LET $l = (SELECT grp,sha,uses,max,expires FROM ONLY pg1_link:[$link]);
          IF $l = NONE OR $l.sha != $bearer OR $l.uses >= $l.max OR $l.expires <= time::now() { THROW 'songbird:stale' };
          LET $g = $l.grp;
          LET $h = (SELECT rev FROM ONLY pg1_head:[$g]);
          IF $h = NONE { THROW 'songbird:stale' };
          IF !record::exists(pg1_request:[$link,$req]) {
            DELETE pg1_request WHERE grp=$g AND at <= time::now() - 7d RETURN NONE;
            IF count((SELECT VALUE id FROM pg1_request WHERE grp=$g)) >= 256 { THROW 'songbird:stale' };
            CREATE pg1_request:[$link,$req] SET grp=$g, body=$body, at=time::now() RETURN NONE;
          };
          UPDATE pg1_head:[$g] SET rev=$h.rev RETURN NONE;
          COMMIT TRANSACTION;";
        self.retry(
            sql,
            || {
                vec![
                    var("link", bytes(handle)),
                    var("bearer", bytes(&hash(auth))),
                    var("req", bytes(&hash(body))),
                    var("body", bytes(body)),
                ]
            },
            stale,
            |_| Ok(()),
        )
        .await
    }

    /// A sealed batch for current inviters. Limit the total to 4 MiB.
    /// # Errors
    /// Invalid read or Add authority, stale revision, or storage failure.
    pub async fn private_requests(
        &self,
        g: &Id,
        rev: u64,
        key: &Id,
        sig: &[u8; 64],
    ) -> Result<Vec<Bytes>> {
        let head = self
            .private_head(g, key)
            .await?
            .ok_or(RegistryError::NotFound)?;
        if head.position.rev != rev {
            return Err(RegistryError::StaleEpoch);
        }
        verify(&head.keys.add, &requests(g, rev, key), sig)?;
        let sql = "SELECT VALUE body FROM pg1_request WHERE grp=$g AND at > time::now() - 7d
          AND record::id(id)[0] IN (SELECT VALUE record::id(id)[0] FROM pg1_link WHERE grp=$g AND uses<max AND expires>time::now())
          AND (SELECT VALUE rev FROM pg1_head:[$g] WHERE access=$a) = [$v] LIMIT 256;";
        let v = self
            .db
            .query1(
                sql,
                vec![
                    var("g", bytes(g)),
                    var("v", int(rev)),
                    var("a", bytes(&head.keys.read)),
                ],
            )
            .await?;
        crate::rows(v)
            .iter()
            .map(|r| {
                r.as_bytes()
                    .filter(|b| b.len() <= 16384)
                    .cloned()
                    .ok_or(RegistryError::Shape)
            })
            .collect()
    }

    /// Decline one specific ciphertext. No account lookup or change to usage.
    /// # Errors
    /// Stale authority, absent signature, or unavailable storage.
    pub async fn private_decline(&self, g: &Id, rev: u64, a: &Admission) -> Result<()> {
        let head = self.private_current(g).await?;
        if head.position.rev != rev {
            return Err(RegistryError::StaleEpoch);
        }
        verify(
            &head.keys.admin,
            &decision(g, rev, a, &[]),
            a.approval.as_ref().ok_or(RegistryError::NotFound)?,
        )?;
        self.retry(
            "BEGIN TRANSACTION;
            LET $h = (SELECT rev FROM ONLY pg1_head:[$g]);
            IF $h = NONE OR $h.rev != $v { THROW 'songbird:stale' };
            DELETE pg1_request:[$link,$req] WHERE grp=$g RETURN NONE;
            UPDATE pg1_head:[$g] SET rev=$v RETURN NONE;
            COMMIT TRANSACTION;",
            || {
                vec![
                    var("g", bytes(g)),
                    var("v", int(rev)),
                    var("link", bytes(&a.handle)),
                    var("req", bytes(&a.request)),
                ]
            },
            stale,
            |_| Ok(()),
        )
        .await
    }
    /// Charge exactly one use in the same transaction that accepts the Add.
    /// # Errors
    /// Invalid signatures, concurrent change, unavailable link or storage.
    pub async fn private_admit(
        &self,
        g: &Id,
        pos: Position,
        change: &Change<'_>,
        sig: &[u8; 64],
        a: &Admission,
        member: &[u8; 64],
    ) -> Result<ResultOfWrite> {
        if change.class != Class::Add {
            return Err(RegistryError::Shape);
        }
        self.commit_private(g, pos, change, sig, None, Some((a, member)))
            .await
    }
}
