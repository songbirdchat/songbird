//! Missing-key consent is local and specific to the displayed batch. A
//! sealed packet alone is never permission to query the directory.
use super::{Error, Result, Zeroizing, directory::Directory, enroll};
use crate::{
    crypto::sha256,
    messenger::{Messenger, Net, hex, now_ms},
};

type Id = [u8; 16];

pub struct KeyReview {
    pub token: String,
    pub group: Id,
    pub title: String,
    pub sender: Id,
    pub invitation: bool,
    pub applicant: bool,
    pub accounts: Vec<Id>,
}
impl std::fmt::Debug for KeyReview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GroupKeyReview(..)")
    }
}

fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

impl<N: Net> Messenger<N> {
    pub fn private_key_reviews(&self) -> Result<Vec<KeyReview>> {
        let conn = self.store.db_ref();
        let mut reviews = Vec::new();
        for (table, sql) in [
            (
                "pg1_deferred",
                "SELECT account,device,identity,body,expires,NULL,NULL
             FROM pg1_deferred WHERE expires>?1 ORDER BY rowid",
            ),
            (
                "pg1_control",
                "SELECT account,device,NULL,body,expires,g,echo
             FROM pg1_control JOIN meta ON key='s.pg1-review-'||lower(hex(g)) AND value=echo
             WHERE expires>?1 ORDER BY pg1_control.rowid",
            ),
        ] {
            if !db(conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
                [table],
                |r| r.get::<_, bool>(0),
            ))? {
                continue;
            }
            let mut stmt = db(conn.prepare(sql))?;
            let mut rows = db(stmt.query([now_ms() / 1000]))?;
            while let Some(row) = db(rows.next())? {
                match self.inspect_review(row) {
                    Ok(review) => reviews.push(review),
                    Err(Error::Verify | Error::Malformed) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        for g in self.private_group_ids()? {
            self.link_reviews(g, &mut reviews)?;
        }
        Ok(reviews)
    }

    fn inspect_review(&self, row: &rusqlite::Row<'_>) -> Result<KeyReview> {
        let sender: Id = db(row.get(0))?;
        let device: Id = db(row.get(1))?;
        let identity: Option<[u8; 32]> = db(row.get(2))?;
        let body = Zeroizing::new(db(row.get::<_, Vec<u8>>(3))?);
        let expires: u64 = db(row.get(4))?;
        let group: Option<Id> = db(row.get(5))?;
        let echo: Option<[u8; 32]> = db(row.get(6))?;
        if self.store.is_blocked(&sender)? {
            return Err(Error::Verify);
        }
        let invitation = group.is_none();
        let (group, title, directory) = if let Some(g) = group {
            if !self.has_private_group(g)?
                || !self
                    .private_directory(g)?
                    .addresses()
                    .any(|a| a == (sender, device))
            {
                return Err(Error::Verify);
            }
            (g, self.group_title(&g)?, body.as_slice())
        } else {
            if !self
                .store
                .devices(&sender)?
                .contains(&(device, identity.ok_or(Error::Verify)?))
            {
                return Err(Error::Verify);
            }
            let (g, title, dir) = enroll::preview(&body, &self.store, &self.local)?;
            (g, title.to_owned(), dir)
        };
        let accounts = Directory::missing(directory, &self.local, (sender, device), &self.store)?;
        if accounts.is_empty() {
            return Err(Error::Verify);
        }
        let token = hex(&sha256(&[
            b"pg1 local key review\0",
            &self.local.device,
            &group,
            &sender,
            &device,
            &[u8::from(invitation)],
            &expires.to_be_bytes(),
            &echo.unwrap_or_default(),
            &sha256(&[&body]),
            accounts.as_flattened(),
        ]));
        Ok(KeyReview {
            token,
            group,
            title,
            sender,
            invitation,
            applicant: false,
            accounts,
        })
    }

    pub async fn request_private_keys(&mut self, token: &str) -> Result<()> {
        let review = self
            .private_key_reviews()?
            .into_iter()
            .find(|r| r.token == token)
            .ok_or(Error::Verify)?;
        if review.applicant {
            self.confirm_applicant(review.group, token).await?;
        }
        for account in &review.accounts {
            self.devices_of(account, true).await?;
        }
        // Run normal verification again. Never admit directly from a preview.
        if review.applicant {
            return Ok(());
        }
        if review.invitation {
            self.retry_private_invitations().await?;
        } else {
            self.refresh_private_group(review.group).await?;
        }
        if self.private_key_reviews()?.iter().any(|r| r.token == token) {
            return Err(Error::Verify);
        }
        Ok(())
    }
}
