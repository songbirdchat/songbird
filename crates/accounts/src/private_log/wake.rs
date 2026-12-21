//! One bounded set of randomized, sealed registrations per group. No device index.
//! The oldest registration sets the deadline for the entire set. A new registration
//! must never extend another device's retention.
use super::{Keys, Registry, RegistryError, Result, bytes, hash, int, stale, var};

/// AAD for the existing push-token sealer. A void can reuse an epoch, never a revision.
#[must_use]
pub fn context(group: &[u8; 16], rev: u64) -> [u8; 32] {
    let mut label = b"songbird private group wake v1\0".to_vec();
    label.extend(group);
    label.extend(rev.to_be_bytes());
    hash(&label)
}

impl Registry {
    /// Register an already sealed handle under a current read capability.
    ///
    /// # Errors
    /// Malformed, stale, unauthorized, full or unavailable.
    pub async fn private_wake(
        &self,
        g: &[u8; 16],
        rev: u64,
        key: &[u8; 16],
        handle: &[u8],
    ) -> Result<()> {
        // Version, ephemeral key, nonce, tag and a bounded encoded registration.
        if !(65..=4160).contains(&handle.len())
            || handle.first() != Some(&1)
            || i64::try_from(rev).is_err()
        {
            return Err(RegistryError::Shape);
        }
        let sql = "BEGIN TRANSACTION;
            LET $h = (SELECT rev, access FROM ONLY pg1_head:[$g]);
            IF $h = NONE OR $h.rev != $v OR $h.access != $a { THROW 'songbird:stale' };
            LET $w = (SELECT handles, rev, at FROM ONLY pg1_wake:[$g]);
            IF $w = NONE OR $w.rev != $v OR $w.at <= time::now() - 30d {
                UPSERT pg1_wake:[$g] SET rev=$v, handles=[$b], at=time::now() RETURN NONE;
            } ELSE IF $b NOT IN $w.handles {
                IF array::len($w.handles) >= 1024 { THROW 'songbird:stale' };
                UPDATE pg1_wake:[$g] SET handles=array::append(handles,$b) RETURN NONE;
            };
            UPDATE pg1_head:[$g] SET rev=$v RETURN NONE;
            COMMIT TRANSACTION;";
        self.retry(
            sql,
            || {
                vec![
                    var("g", bytes(g)),
                    var("v", int(rev)),
                    var("a", bytes(&Keys::read_hash(key))),
                    var("b", bytes(handle)),
                ]
            },
            stale,
            |_| Ok(()),
        )
        .await
    }

    /// Internal wake dispatcher only. Never return the set to a client.
    ///
    /// # Errors
    /// Malformed revision, corrupt row or database error.
    pub async fn private_wakes(&self, g: &[u8; 16], rev: u64) -> Result<Vec<bytes::Bytes>> {
        if i64::try_from(rev).is_err() {
            return Err(RegistryError::Shape);
        }
        let v = self
            .db
            .query1(
                "SELECT handles FROM pg1_wake:[$g] WHERE rev=$v AND at > time::now() - 30d;",
                vec![var("g", bytes(g)), var("v", int(rev))],
            )
            .await?;
        let rows = crate::rows(v);
        let Some(row) = rows.first() else {
            return Ok(Vec::new());
        };
        row.get("handles")
            .and_then(songbird_surreal::Value::as_array)
            .filter(|a| a.len() <= 1024)
            .ok_or(RegistryError::Shape)?
            .iter()
            .map(|v| v.as_bytes().cloned().ok_or(RegistryError::Shape))
            .collect()
    }
}
