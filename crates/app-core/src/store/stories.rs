//! A device-local inbox, outside message history, chat search and backups.
use super::{Store, arr16, db, ms, sql_ms};
use crate::Result;
use prost::Message as _;
use rusqlite::params;
use songbird_content::schema::Story;

/// One authenticated frame in the local feed.
pub struct Frame {
    /// The author, from the envelope.
    pub author: [u8; 16],
    /// The message id.
    pub id: [u8; 16],
    /// The local display deadline.
    pub expires_ms: u64,
    /// The validated frame.
    pub post: Story,
}

impl Store {
    fn story_start(&self) -> Result<i64> {
        db(self.db.query_row(
            "SELECT COALESCE((SELECT start FROM story_pref WHERE id=1),0)",
            [],
            |r| r.get(0),
        ))
    }
    /// Is the feed available on this device?
    ///
    /// # Errors
    /// Storage.
    pub fn stories_enabled(&self) -> Result<bool> {
        Ok(self.story_start()? >= 0)
    }

    /// Drop all local frames on opt out. On return reject delayed posts from the gap.
    ///
    /// # Errors
    /// Storage.
    pub fn set_stories_enabled(&mut self, enabled: bool, now: u64) -> Result<()> {
        if enabled == self.stories_enabled()? {
            return Ok(());
        }
        let tx = db(self.db.transaction())?;
        db(tx.execute(
            "INSERT OR REPLACE INTO story_pref VALUES(1,?1)",
            [if enabled { sql_ms(now) } else { -1 }],
        ))?;
        db(tx.execute("DELETE FROM stories", []))?;
        db(tx.commit())
    }

    pub(crate) fn receive_story(
        &mut self,
        author: &[u8; 16],
        id: &[u8; 16],
        sent: u64,
        now: u64,
        post: &Story,
    ) -> Result<()> {
        let start = self.story_start()?;
        let expires = sent.min(now).saturating_add(86_400_000);
        if start < 0
            || sql_ms(sent) <= start
            || expires <= now
            || sent > now.saturating_add(60_000)
            || !self.is_accepted(author)?
            || self.is_blocked(author)?
        {
            return Ok(());
        }
        let tx = db(self.db.transaction())?;
        db(tx.execute(
            "INSERT OR IGNORE INTO stories VALUES(?1,?2,?3,?4)",
            params![author, id, sql_ms(expires), post.encode_to_vec()],
        ))?;
        db(tx.execute("DELETE FROM stories WHERE rowid IN (SELECT rowid FROM stories WHERE author=?1 ORDER BY expires DESC,rowid DESC LIMIT -1 OFFSET 24)",[author]))?;
        db(tx.execute("DELETE FROM stories WHERE rowid IN (SELECT rowid FROM stories ORDER BY expires DESC,rowid DESC LIMIT -1 OFFSET 512)",[]))?;
        db(tx.commit())
    }

    /// Live frames only. Expiry is enforced here too, before scheduled cleanup.
    ///
    /// # Errors
    /// Storage.
    pub fn stories(&self, now: u64) -> Result<Vec<Frame>> {
        if !self.stories_enabled()? {
            return Ok(vec![]);
        }
        let mut st=db(self.db.prepare("SELECT s.author,s.id,s.expires,s.post FROM stories s JOIN accounts a ON s.author=a.account WHERE s.expires>?1 AND a.accepted=1 AND a.blocked=0 ORDER BY s.expires,s.rowid"))?;
        let rows = db(st.query_map([sql_ms(now)], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Vec<u8>>(3)?,
            ))
        }))?;
        rows.map(|row| {
            let (author, id, at, bytes) = db(row)?;
            let post = Story::decode(bytes.as_slice()).map_err(|_| crate::Error::Storage)?;
            Ok(Frame {
                author: arr16(&author)?,
                id: arr16(&id)?,
                expires_ms: ms(at),
                post,
            })
        })
        .collect()
    }
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Frame(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stories_require_consent_and_expire_even_offline() -> Result<()> {
        let mut store = Store::memory(&[9; 32])?;
        let author = [1; 16];
        let post = Story {
            text: "hello".into(),
            ..Story::default()
        };
        let add = |s: &mut Store, t| s.receive_story(&author, &[2; 16], t, t, &post);
        add(&mut store, 10)?;
        assert!(store.stories(10)?.is_empty());
        store.set_accepted(&author)?;
        add(&mut store, 10)?;
        add(&mut store, 10)?;
        assert_eq!(store.stories(11)?.len(), 1);
        assert!(store.stories(86_400_010)?.is_empty());
        store.receive_story(&author, &[2; 16], 10, 86_400_010, &post)?;
        store.receive_story(&author, &[2; 16], u64::MAX, 86_400_010, &post)?;
        assert!(store.stories(86_400_010)?.is_empty());
        add(&mut store, 90_000_000)?;
        store.set_stories_enabled(false, 90_000_001)?;
        add(&mut store, 90_000_002)?;
        store.set_stories_enabled(true, 90_000_003)?;
        store.receive_story(&author, &[2; 16], 90_000_002, 90_000_004, &post)?;
        assert!(store.stories(90_000_004)?.is_empty());
        add(&mut store, 90_000_005)?;
        store.set_blocked(&author, true)?;
        store.set_blocked(&author, false)?;
        assert!(store.stories(90_000_006)?.is_empty());
        assert_eq!(store.chats()?.len(), 0);
        Ok(())
    }
}
