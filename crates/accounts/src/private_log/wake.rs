//! One bounded set of randomized, sealed push addresses per group. No device index.
//!
//! - The oldest address sets the deadline for the whole set: a new one never extends another
//!   device's retention.
//! - An address is bound to one revision of its group. A change of members ends the set: in the
//!   change's own transaction it moves to [`Wakes`] owed one last wake-up, after which each
//!   phone reads the change and registers again. A crash or an unreachable job queue between the
//!   two therefore loses nothing.
//! - The set ends the same way 25 days after its oldest address, before the 30 days are up.
use super::{Keys, Registry, RegistryError, Result, bytes, int, stale, var};
use bytes::Bytes;
use songbird_keys::push_token::wake_context;
use songbird_proto::private_group::rpc::ADDRESS_LEN;
use songbird_surreal::Value;

const _: () = assert!(
    ADDRESS_LEN == songbird_keys::push_token::WAKE_SEALED,
    "the request carries the sealed address as it is"
);

/// Most addresses one group holds.
const MOST: usize = 1024;

/// Ends the current set inside a transaction with `$g` and `$bind` (the set's own binding).
macro_rules! last_wake {
    () => {
        "LET $set = (SELECT handles FROM ONLY pg1_wake:[$g]);
             IF $set != NONE {
                CREATE pg1_last:[$bind] SET handles=$set.handles, at=time::now() RETURN NONE;
                DELETE pg1_wake:[$g] RETURN NONE;
             };"
    };
}
pub(super) use last_wake;

/// What the current set of `g` at `rev` is bound to, for [`last_wake`].
pub(super) fn bind(g: &[u8; 16], rev: u64) -> Value {
    bytes(&wake_context(g, rev))
}

/// Addresses to wake, and what each is bound to. Nothing here names a group or a device.
#[derive(Clone, PartialEq, Eq)]
pub struct Wakes {
    /// The binding the push service opens every address under.
    pub bind: [u8; 32],
    /// The sealed addresses.
    pub addresses: Vec<Bytes>,
}

impl std::fmt::Debug for Wakes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Wakes([redacted])")
    }
}

fn addresses(row: &Value) -> Result<Vec<Bytes>> {
    row.get("handles")
        .and_then(Value::as_array)
        .filter(|a| a.len() <= MOST)
        .ok_or(RegistryError::Shape)?
        .iter()
        .map(|v| v.as_bytes().cloned().ok_or(RegistryError::Shape))
        .collect()
}

impl Registry {
    /// Registers an already sealed address under a current read capability. The same bytes
    /// again change nothing, so a device repeats a request whose answer it lost.
    ///
    /// # Errors
    /// Malformed, stale, unauthorized, full or unavailable.
    pub async fn private_wake(
        &self,
        g: &[u8; 16],
        rev: u64,
        key: &[u8; 16],
        address: &[u8],
    ) -> Result<()> {
        if address.len() != ADDRESS_LEN
            || address.first() != Some(&1)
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
                    var("b", bytes(address)),
                ]
            },
            stale,
            |_| Ok(()),
        )
        .await
    }

    /// Whom a new entry of `g` wakes. Internal wake dispatcher only: never return the set to a
    /// client.
    ///
    /// # Errors
    /// Corrupt row or database error.
    pub async fn private_wakes(&self, g: &[u8; 16]) -> Result<Option<Wakes>> {
        let v = self
            .db
            .query1(
                "SELECT handles, rev FROM pg1_wake:[$g] WHERE at > time::now() - 30d;",
                vec![var("g", bytes(g))],
            )
            .await?;
        let rows = crate::rows(v);
        let Some(row) = rows.first() else {
            return Ok(None);
        };
        let rev = row
            .get("rev")
            .and_then(crate::u64_of)
            .ok_or(RegistryError::Shape)?;
        Ok(Some(Wakes {
            bind: wake_context(g, rev),
            addresses: addresses(row)?,
        }))
    }

    /// Sets that ended and are owed their last wake-up, oldest first.
    ///
    /// # Errors
    /// Corrupt row or database error.
    pub async fn last_wakes(&self, limit: u32) -> Result<Vec<Wakes>> {
        let v = self
            .db
            .query1(
                "SELECT record::id(id)[0] AS bind, handles, at FROM pg1_last
                 ORDER BY at LIMIT $n;",
                vec![var("n", int(limit.into()))],
            )
            .await?;
        crate::rows(v)
            .iter()
            .map(|row| {
                Ok(Wakes {
                    bind: row
                        .get("bind")
                        .and_then(crate::id32)
                        .ok_or(RegistryError::Shape)?,
                    addresses: addresses(row)?,
                })
            })
            .collect()
    }

    /// Forgets a set once its last wake-ups are in the job queue.
    ///
    /// # Errors
    /// Database error; the set is sent again later.
    pub async fn last_wakes_sent(&self, bind: &[u8; 32]) -> Result<()> {
        self.db
            .exec(
                "DELETE pg1_last:[$bind] RETURN NONE;",
                vec![var("bind", bytes(bind))],
            )
            .await?;
        Ok(())
    }

    /// Ends the sets older than 25 days with a last wake-up, so that every phone registers
    /// again before the 30 days are up.
    ///
    /// # Errors
    /// Corrupt row or database error.
    pub(super) async fn renew_private_wakes(&self) -> Result<()> {
        loop {
            let v = self
                .db
                .query1(
                    "SELECT record::id(id)[0] AS g, rev FROM pg1_wake
                     WHERE at <= time::now() - 25d LIMIT 64;",
                    vec![],
                )
                .await?;
            let rows = crate::rows(v);
            if rows.is_empty() {
                return Ok(());
            }
            for row in rows {
                let (Some(g), Some(rev)) = (
                    row.get("g").and_then(Value::as_bytes).cloned(),
                    row.get("rev").and_then(crate::u64_of),
                ) else {
                    return Err(RegistryError::Shape);
                };
                let g: [u8; 16] = g.as_ref().try_into().map_err(|_| RegistryError::Shape)?;
                // A change of members since the read has already ended this set.
                let sql = concat!(
                    "BEGIN TRANSACTION;
                     LET $old = (SELECT rev, at FROM ONLY pg1_wake:[$g]);
                     IF $old != NONE AND $old.rev = $v AND $old.at <= time::now() - 25d {
                     ",
                    last_wake!(),
                    "
                     };
                     COMMIT TRANSACTION;"
                );
                self.retry(
                    sql,
                    || {
                        vec![
                            var("g", bytes(&g)),
                            var("v", int(rev)),
                            var("bind", bind(&g, rev)),
                        ]
                    },
                    stale,
                    |_| Ok(()),
                )
                .await?;
            }
        }
    }
}
