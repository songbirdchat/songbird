//! Missing-key consent is local and specific to the displayed batch. A
//! sealed packet alone is never permission to query the directory.
use super::{Error, Reader, Result, Zeroizing, directory::Directory, enroll};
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

/// Where an Add waits for its review: who made it, and the directory after it.
pub(super) fn review_name(g: Id) -> String {
    format!("pg1-review-{}", hex(&g))
}

fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

impl<N: Net> Messenger<N> {
    pub fn private_key_reviews(&self) -> Result<Vec<KeyReview>> {
        let conn = self.store.db_ref();
        let mut reviews = Vec::new();
        let mut keep = |review: Result<KeyReview>| match review {
            Ok(review) => {
                reviews.push(review);
                Ok(())
            }
            Err(Error::Verify | Error::Malformed) => Ok(()),
            Err(e) => Err(e),
        };
        if db(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='pg1_deferred')",
            [],
            |r| r.get::<_, bool>(0),
        ))? {
            let mut stmt = db(conn.prepare(
                "SELECT account,device,identity,body,expires FROM pg1_deferred
                 WHERE expires>?1 ORDER BY rowid",
            ))?;
            let mut rows = db(stmt.query([now_ms() / 1000]))?;
            while let Some(row) = db(rows.next())? {
                keep(self.invitation_review(row))?;
            }
        }
        for g in self.private_group_ids()? {
            if let Some(held) = self.store.secret(&review_name(g))? {
                keep(self.add_review(g, &held))?;
            }
        }
        for g in self.private_group_ids()? {
            self.link_reviews(g, &mut reviews)?;
        }
        Ok(reviews)
    }

    fn invitation_review(&self, row: &rusqlite::Row<'_>) -> Result<KeyReview> {
        let sender: Id = db(row.get(0))?;
        let device: Id = db(row.get(1))?;
        let identity: [u8; 32] = db(row.get(2))?;
        let body = Zeroizing::new(db(row.get::<_, Vec<u8>>(3))?);
        let expires: u64 = db(row.get(4))?;
        if self.store.is_blocked(&sender)?
            || !self.store.devices(&sender)?.contains(&(device, identity))
        {
            return Err(Error::Verify);
        }
        let (g, title, directory) = enroll::preview(&body, &self.store, &self.local)?;
        self.key_review(
            (g, title),
            (sender, device),
            directory,
            Some((expires, &body)),
        )
    }

    /// The group's next change is an Add of people whose device lists this device doesn't have.
    /// It is made, whoever made it: someone blocked too, or the group would stop here.
    fn add_review(&self, g: Id, held: &[u8]) -> Result<KeyReview> {
        let mut r = Reader::new(held);
        let by = (r.array()?, r.array()?);
        if !self.private_directory(g)?.addresses().any(|a| a == by) {
            return Err(Error::Verify);
        }
        self.key_review((g, &self.group_title(&g)?), by, r.rest(), None)
    }

    fn key_review(
        &self,
        (group, title): (Id, &str),
        by: (Id, Id),
        directory: &[u8],
        invitation: Option<(u64, &[u8])>,
    ) -> Result<KeyReview> {
        let accounts = Directory::missing(directory, &self.local, by, &self.store)?;
        if accounts.is_empty() {
            return Err(Error::Verify);
        }
        let (expires, body) = invitation.unwrap_or((0, directory));
        let token = hex(&sha256(&[
            b"pg1 local key review\0",
            &self.local.device,
            &group,
            &by.0,
            &by.1,
            &[u8::from(invitation.is_some())],
            &expires.to_be_bytes(),
            &sha256(&[body]),
            accounts.as_flattened(),
        ]));
        Ok(KeyReview {
            token,
            group,
            title: title.to_owned(),
            sender: by.0,
            invitation: invitation.is_some(),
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
