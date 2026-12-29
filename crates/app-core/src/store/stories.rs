//! A device-local inbox, outside message history, chat search and backups.
use super::{Store, arr16, db, ms, sql_ms};
use crate::Result;
use prost::Message as _;
use rusqlite::{OptionalExtension as _, params};
use songbird_content::schema::{Story, StoryResponse};

/// One authenticated frame in the local feed.
pub struct Frame {
    /// The author, from the envelope.
    pub author: [u8; 16],
    /// The message id.
    pub id: [u8; 16],
    /// The local display deadline.
    pub expires_ms: u64,
    /// Displayed on this device. Independent of sharing read receipts.
    pub seen: bool,
    /// A like sent from this device.
    pub liked: bool,
    /// The validated frame.
    pub post: Story,
}

/// The small pictures kept of posts, by author; empty for this account's own.
pub(super) const PICTURES: &str = "
CREATE TABLE IF NOT EXISTS story_pictures(author BLOB NOT NULL, id BLOB NOT NULL, jpeg BLOB NOT NULL,
    PRIMARY KEY(author,id));
CREATE TRIGGER IF NOT EXISTS story_picture_cleanup AFTER DELETE ON stories BEGIN
    DELETE FROM story_pictures WHERE author=OLD.author AND id=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS my_story_picture_cleanup AFTER DELETE ON my_stories BEGIN
    DELETE FROM story_pictures WHERE author=X'' AND id=OLD.id;
END;";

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
        db(tx.execute_batch(
            "DELETE FROM stories;DELETE FROM my_stories;DELETE FROM story_removed;",
        ))?;
        db(tx.commit())
    }

    // Only the messenger's authenticated self-device branch may call this.
    pub(crate) fn receive_own_story(
        &mut self,
        me: &[u8; 16],
        update: &songbird_content::schema::OwnStorySync,
        now: u64,
    ) -> Result<bool> {
        let start = self.story_start()?;
        let sent = update.sent_at_ms;
        let expires = sent.min(now).saturating_add(86_400_000);
        if start < 0 || sql_ms(sent) <= start || expires <= now || sent > now.saturating_add(60_000)
        {
            return Ok(false);
        }
        let id = arr16(&update.id)?;
        if update.deleted {
            let tx = db(self.db.transaction())?;
            let deleted = db(tx.execute("DELETE FROM my_stories WHERE id=?1", [&id]))?;
            Self::remember_story_removal(&tx, me, &id, now)?;
            db(tx.commit())?;
            return Ok(deleted != 0);
        }
        let post = update.post.as_ref().ok_or(crate::Error::Malformed)?;
        let tx = db(self.db.transaction())?;
        // Never overwrite cached bytes, receipt state or the first expiry on replay.
        let inserted = db(tx.execute(
            "INSERT OR IGNORE INTO my_stories(id,expires,post,media) SELECT ?1,?2,?3,X''
             WHERE NOT EXISTS (SELECT 1 FROM story_removed WHERE author=?4 AND id=?1)",
            params![id, sql_ms(expires), post.encode_to_vec(), me],
        ))?;
        // A device may link part-way through a fanout. Complete that snapshot
        // only for the same immutable post, preserving any received view marks.
        if inserted != 0
            || db(tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM my_stories WHERE id=?1 AND post=?2 AND expires>?3)",
                params![id, post.encode_to_vec(), sql_ms(now)],
                |r| r.get::<_, bool>(0),
            ))?
        {
            for peer in &update.audience {
                let peer = arr16(peer)?;
                if peer != *me {
                    db(tx.execute("INSERT OR IGNORE INTO story_audience(id,peer)
                      SELECT ?1,?2 WHERE NOT EXISTS (SELECT 1 FROM accounts WHERE account=?2 AND blocked=1) AND (SELECT COUNT(*) FROM story_audience WHERE id=?1)<64",params![id,peer]))?;
                    db(tx.execute(
                        "INSERT OR IGNORE INTO story_grants(id,peer,likes,replies)
                        SELECT id,peer,?3,?4 FROM story_audience WHERE id=?1 AND peer=?2",
                        params![
                            id,
                            peer,
                            post.allow_likes,
                            post.allow_replies && update.repliers.iter().any(|p| p == &peer)
                        ],
                    ))?;
                }
            }
            db(tx.execute("DELETE FROM my_stories WHERE rowid IN (SELECT rowid FROM my_stories ORDER BY expires DESC,rowid DESC LIMIT -1 OFFSET 24)",[]))?;
        }
        db(tx.commit())?;
        Ok(inserted != 0)
    }

    pub(crate) fn story_recipients(&self, id: &[u8; 16], now: u64) -> Result<Vec<Vec<u8>>> {
        Ok(self
            .story_people(id, now, false)?
            .iter()
            .map(|peer| peer.to_vec())
            .collect())
    }

    /// Cache a verified linked post only while the same attachment is live.
    /// # Errors
    /// Storage error or post removed during download.
    pub fn cache_story_media(&self, id: &[u8; 16], now: u64, media: &[u8]) -> Result<()> {
        if media.len() > 16_777_216
            || db(self.db.execute(
                "UPDATE my_stories SET media=?1 WHERE id=?2 AND expires>?3",
                params![media, id, sql_ms(now)],
            ))? != 1
        {
            return Err(crate::Error::Malformed);
        }
        Ok(())
    }

    pub(crate) fn receive_story(
        &mut self,
        author: &[u8; 16],
        id: &[u8; 16],
        sent: u64,
        now: u64,
        post: &Story,
    ) -> Result<bool> {
        let start = self.story_start()?;
        let expires = sent.min(now).saturating_add(86_400_000);
        if start < 0
            || sql_ms(sent) <= start
            || expires <= now
            || sent > now.saturating_add(60_000)
            || !self.is_accepted(author)?
            || self.is_blocked(author)?
        {
            return Ok(false);
        }
        let tx = db(self.db.transaction())?;
        let inserted = db(tx.execute(
            "INSERT OR IGNORE INTO stories(author,id,expires,post) SELECT ?1,?2,?3,?4
             WHERE NOT EXISTS (SELECT 1 FROM story_removed WHERE author=?1 AND id=?2)",
            params![author, id, sql_ms(expires), post.encode_to_vec()],
        ))?;
        db(tx.execute("DELETE FROM stories WHERE rowid IN (SELECT rowid FROM stories WHERE author=?1 ORDER BY expires DESC,rowid DESC LIMIT -1 OFFSET 24)",[author]))?;
        db(tx.execute("DELETE FROM stories WHERE rowid IN (SELECT rowid FROM stories ORDER BY expires DESC,rowid DESC LIMIT -1 OFFSET 512)",[]))?;
        db(tx.commit())?;
        Ok(inserted != 0)
    }

    /// Save a single copy after the first successful submission. Later submissions only
    /// extend its audience. Never resurrect a post deleted while sending.
    /// # Errors
    /// Storage failure or an unavailable post.
    pub fn record_story_send(
        &mut self,
        id: &[u8; 16],
        peer: &[u8; 16],
        first: Option<(&Story, &[u8])>,
        sent: u64,
        can_reply: bool,
    ) -> Result<()> {
        let tx = db(self.db.transaction())?;
        if let Some((post, media)) = first {
            db(tx.execute(
                "INSERT INTO my_stories VALUES(?1,?2,?3,?4)",
                params![
                    id,
                    sql_ms(sent.saturating_add(86_400_000)),
                    post.encode_to_vec(),
                    media
                ],
            ))?;
            db(tx.execute("DELETE FROM my_stories WHERE rowid IN (SELECT rowid FROM my_stories ORDER BY expires DESC,rowid DESC LIMIT -1 OFFSET 24)",[]))?;
        }
        let added = db(tx.execute(
            "INSERT INTO story_audience(id,peer) SELECT id,?2 FROM my_stories WHERE id=?1",
            params![id, peer],
        ))?;
        if added == 0 {
            return Err(crate::Error::Malformed);
        }
        let bytes: Vec<u8> = db(tx.query_row(
            "SELECT post FROM my_stories WHERE id=?1",
            [id],
            |r| r.get(0),
        ))?;
        let post = Story::decode(bytes.as_slice()).map_err(|_| crate::Error::Storage)?;
        db(tx.execute(
            "INSERT INTO story_grants(id,peer,likes,replies) VALUES(?1,?2,?3,?4)",
            params![id, peer, post.allow_likes, post.allow_replies && can_reply],
        ))?;
        db(tx.commit())
    }

    /// Owner metadata, without eagerly reading media.
    /// # Errors
    /// Storage or malformed data.
    pub fn my_stories(&self, author: [u8; 16], now: u64) -> Result<Vec<Frame>> {
        let mut st = db(self.db.prepare(
            "SELECT id,expires,post FROM my_stories WHERE expires>?1 ORDER BY expires,rowid",
        ))?;
        let rows = db(st.query_map([sql_ms(now)], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        }))?;
        rows.map(|row| {
            let (id, expires, bytes) = db(row)?;
            Ok(Frame {
                author,
                id: arr16(&id)?,
                expires_ms: ms(expires),
                seen: false,
                liked: false,
                post: Story::decode(bytes.as_slice()).map_err(|_| crate::Error::Storage)?,
            })
        })
        .collect()
    }

    /// Read only this device's own unexpired attachment.
    /// # Errors
    /// Missing, deleted or expired frame.
    pub fn my_story_media(&self, id: &[u8; 16], now: u64) -> Result<Vec<u8>> {
        db(self.db.query_row(
            "SELECT media FROM my_stories WHERE id=?1 AND expires>?2",
            params![id, sql_ms(now)],
            |r| r.get(0),
        ))
    }

    fn story_people(&self, id: &[u8; 16], now: u64, seen_only: bool) -> Result<Vec<[u8; 16]>> {
        let mut st=db(self.db.prepare("SELECT a.peer FROM story_audience a JOIN my_stories m ON a.id=m.id
            WHERE m.id=?1 AND m.expires>?2 AND (NOT ?3 OR a.seen IS NOT NULL) ORDER BY a.seen DESC,a.rowid"))?;
        let rows = db(st.query_map(params![id, sql_ms(now), seen_only], |r| {
            r.get::<_, Vec<u8>>(0)
        }))?;
        rows.map(|v| arr16(&db(v)?)).collect()
    }

    /// Viewers are authenticated accounts, once per frame across all devices.
    /// # Errors
    /// Storage.
    pub fn story_viewers(&self, id: &[u8; 16], now: u64) -> Result<Vec<[u8; 16]>> {
        self.story_people(id, now, true)
    }

    /// Remove locally first. Return only peers who received this exact post.
    /// # Errors
    /// Unknown or expired post, storage.
    pub fn remove_my_story(
        &mut self,
        me: &[u8; 16],
        id: &[u8; 16],
        now: u64,
    ) -> Result<Vec<[u8; 16]>> {
        let peers = self.story_people(id, now, false)?;
        let tx = db(self.db.transaction())?;
        if db(tx.execute(
            "DELETE FROM my_stories WHERE id=?1 AND expires>?2",
            params![id, sql_ms(now)],
        ))? == 0
        {
            return Err(crate::Error::Malformed);
        }
        Self::remember_story_removal(&tx, me, id, now)?;
        db(tx.commit())?;
        Ok(peers)
    }

    pub(crate) fn story_repliers(&self, id: &[u8; 16]) -> Result<Vec<Vec<u8>>> {
        let mut st = db(self
            .db
            .prepare("SELECT peer FROM story_grants WHERE id=?1 AND replies=1"))?;
        let rows = db(st.query_map([id], |r| r.get(0)))?;
        rows.map(db).collect()
    }

    pub(crate) fn allows_story_message(
        &self,
        peer: &[u8; 16],
        id: &[u8],
        now: u64,
    ) -> Result<bool> {
        if !self.stories_enabled()? || !self.is_accepted(peer)? || self.is_blocked(peer)? {
            return Ok(false);
        }
        db(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM story_grants g JOIN my_stories m USING(id)
            WHERE g.peer=?1 AND g.id=?2 AND g.replies=1 AND m.expires>?3)",
            params![peer, id, sql_ms(now)],
            |r| r.get(0),
        ))
    }

    pub(crate) fn receive_story_response(
        &self,
        peer: &[u8; 16],
        response: &StoryResponse,
        mid: &[u8; 16],
        sent: u64,
        now: u64,
    ) -> Result<bool> {
        if !self.stories_enabled()?
            || self.is_blocked(peer)?
            || !self.is_accepted(peer)?
            || sent > now.saturating_add(60_000)
        {
            return Ok(false);
        }
        let id = arr16(&response.id)?;
        // The sender never chooses their permission or the expiry.
        let changed = if let Some(like) = response.like {
            db(self.db.execute("UPDATE story_grants SET liked=?3,changed=?4 WHERE id=?1 AND peer=?2
                AND likes=1 AND changed<?4 AND EXISTS(SELECT 1 FROM my_stories WHERE id=?1 AND expires>?5)",
                params![id,peer,like,sql_ms(sent),sql_ms(now)]))?
        } else {
            db(self.db.execute(
                "INSERT OR IGNORE INTO story_replies(id,peer,mid,body)
                SELECT g.id,g.peer,?3,?4 FROM story_grants g JOIN my_stories m ON g.id=m.id
                WHERE g.id=?1 AND g.peer=?2 AND g.replies=1 AND m.expires>?5",
                params![id, peer, mid, response.text, sql_ms(now)],
            ))?
        };
        Ok(changed != 0)
    }

    /// Explicit responses only. An empty string denotes a like.
    /// # Errors
    /// Device storage failure.
    pub fn story_responses(&self, id: &[u8; 16], now: u64) -> Result<Vec<([u8; 16], String)>> {
        let mut st = db(self.db.prepare(
            "SELECT peer,body FROM (
            SELECT id,peer,'' AS body,0 AS position FROM story_grants WHERE id=?1 AND liked=1
            UNION ALL SELECT id,peer,body,rowid FROM story_replies WHERE id=?1
        ) JOIN my_stories USING(id) WHERE expires>?2 ORDER BY position DESC",
        ))?;
        let rows = db(st.query_map(params![id, sql_ms(now)], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get(1)?))
        }))?;
        rows.map(|row| {
            let (peer, text) = db(row)?;
            Ok((arr16(&peer)?, text))
        })
        .collect()
    }

    pub(crate) fn set_story_like(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        like: bool,
    ) -> Result<()> {
        db(self.db.execute(
            "UPDATE story_local SET liked=?3 WHERE author=?1 AND id=?2",
            params![author, id, like],
        ))?;
        Ok(())
    }

    /// Normal (0), opt-in alerts (1) or hidden (2).
    /// # Errors
    /// Storage or invalid mode.
    pub fn set_story_delivery(&mut self, author: &[u8; 16], mode: u8) -> Result<()> {
        if mode > 2 {
            return Err(crate::Error::Malformed);
        }
        let tx = db(self.db.transaction())?;
        db(tx.execute(
            "INSERT OR REPLACE INTO story_delivery VALUES(?1,?2)",
            params![author, mode],
        ))?;
        if mode != 1 {
            db(tx.execute("UPDATE story_local SET alert=0 WHERE author=?1", [author]))?;
        }
        db(tx.commit())
    }

    /// Local overrides only.
    /// # Errors
    /// Device storage failure.
    pub fn story_delivery(&self, mode: u8) -> Result<Vec<[u8; 16]>> {
        let mut st = db(self
            .db
            .prepare("SELECT author FROM story_delivery WHERE mode=?1"))?;
        let rows = db(st.query_map([mode], |r| r.get::<_, Vec<u8>>(0)))?;
        rows.map(|row| arr16(&db(row)?)).collect()
    }

    /// Coalesce live unseen posts once per author and consume their local alerts.
    /// # Errors
    /// Device storage failure.
    pub fn take_story_alerts(&mut self, now: u64) -> Result<Vec<[u8; 16]>> {
        let tx = db(self.db.transaction())?;
        let peers = {
            let mut st = db(tx.prepare(
                "SELECT DISTINCT author FROM story_local JOIN stories USING(author,id)
                 JOIN story_delivery USING(author)
                 WHERE mode=1 AND alert=1 AND opened=0 AND seen=0 AND expires>?1",
            ))?;
            let rows = db(st.query_map([sql_ms(now)], |r| r.get::<_, Vec<u8>>(0)))?;
            rows.map(|row| arr16(&db(row)?))
                .collect::<Result<Vec<_>>>()?
        };
        db(tx.execute("UPDATE story_local SET alert=0 WHERE alert=1", []))?;
        db(tx.commit())?;
        Ok(peers)
    }

    pub(crate) fn receive_story_view(
        &self,
        peer: &[u8; 16],
        id: &[u8; 16],
        now: u64,
    ) -> Result<()> {
        db(self.db.execute(
            "UPDATE story_audience SET seen=?3 WHERE peer=?1 AND id=?2 AND seen IS NULL
            AND EXISTS (SELECT 1 FROM my_stories WHERE id=?2 AND expires>?3)",
            params![peer, id, sql_ms(now)],
        ))?;
        Ok(())
    }

    pub(crate) fn retract_story(
        &mut self,
        author: &[u8; 16],
        id: &[u8; 16],
        now: u64,
    ) -> Result<bool> {
        if !self.stories_enabled()? || !self.is_accepted(author)? || self.is_blocked(author)? {
            return Ok(false);
        }
        let tx = db(self.db.transaction())?;
        let deleted = db(tx.execute(
            "DELETE FROM stories WHERE author=?1 AND id=?2",
            params![author, id],
        ))?;
        Self::remember_story_removal(&tx, author, id, now)?;
        db(tx.commit())?;
        Ok(deleted != 0)
    }

    fn remember_story_removal(
        tx: &rusqlite::Transaction<'_>,
        author: &[u8; 16],
        id: &[u8; 16],
        now: u64,
    ) -> Result<()> {
        // A deletion can precede its frame on another delivery stream.
        db(tx.execute(
            "INSERT OR IGNORE INTO story_removed VALUES(?1,?2,?3)",
            params![author, id, sql_ms(now.saturating_add(86_460_000))],
        ))?;
        db(tx.execute("DELETE FROM story_removed WHERE rowid IN (SELECT rowid FROM story_removed WHERE author=?1 ORDER BY rowid DESC LIMIT -1 OFFSET 48)",[author]))?;
        db(tx.execute("DELETE FROM story_removed WHERE rowid IN (SELECT rowid FROM story_removed ORDER BY rowid DESC LIMIT -1 OFFSET 1024)",[]))?;
        Ok(())
    }

    /// Remember local playback only for an unexpired incoming frame.
    /// # Errors
    /// Device storage failure.
    pub fn mark_story_opened(&self, author: &[u8; 16], id: &[u8; 16], now: u64) -> Result<()> {
        db(self.db.execute(
            "UPDATE stories SET opened=1 WHERE author=?1 AND id=?2 AND expires>?3 AND opened=0",
            params![author, id, sql_ms(now)],
        ))?;
        Ok(())
    }

    /// Keeps a small picture of a live post, for the line above an answer to it. It goes with
    /// the post. `author` is `None` for this account's own.
    /// # Errors
    /// Storage.
    pub fn keep_story_picture(
        &self,
        author: Option<&[u8; 16]>,
        id: &[u8; 16],
        jpeg: &[u8],
        now: u64,
    ) -> Result<()> {
        let live = if author.is_some() {
            "SELECT author,id FROM stories WHERE author=?1 AND id=?2 AND expires>?4"
        } else {
            "SELECT X'',id FROM my_stories WHERE id=?2 AND expires>?4"
        };
        let author: &[u8] = author.map_or(&[], |a| a);
        db(self.db.execute(
            &format!("INSERT OR REPLACE INTO story_pictures(author,id,jpeg) SELECT p.*,?3 FROM ({live}) p"),
            params![author, id, jpeg, sql_ms(now)],
        ))?;
        Ok(())
    }

    /// The picture kept of a post ([`Self::keep_story_picture`]).
    /// # Errors
    /// Storage.
    pub fn story_picture(
        &self,
        author: Option<&[u8; 16]>,
        id: &[u8; 16],
    ) -> Result<Option<Vec<u8>>> {
        let author: &[u8] = author.map_or(&[], |a| a);
        db(self
            .db
            .query_row(
                "SELECT jpeg FROM story_pictures WHERE author=?1 AND id=?2",
                params![author, id],
                |r| r.get(0),
            )
            .optional())
    }

    pub(crate) fn needs_story_view(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        now: u64,
    ) -> Result<bool> {
        db(self.db.query_row("SELECT EXISTS(SELECT 1 FROM stories WHERE author=?1 AND id=?2 AND expires>?3 AND seen=0)",params![author,id,sql_ms(now)],|r|r.get(0)))
    }

    pub(crate) fn mark_story_seen(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        db(self.db.execute(
            "UPDATE stories SET seen=1 WHERE author=?1 AND id=?2",
            params![author, id],
        ))?;
        Ok(())
    }

    /// Live frames only. Expiry is enforced here too, before scheduled cleanup.
    ///
    /// # Errors
    /// Storage.
    pub fn stories(&self, now: u64) -> Result<Vec<Frame>> {
        if !self.stories_enabled()? {
            return Ok(vec![]);
        }
        let mut st = db(self.db.prepare(
            "SELECT s.author,s.id,s.expires,s.post,(s.opened OR s.seen),COALESCE(l.liked,0)
             FROM stories s LEFT JOIN story_local l ON l.author=s.author AND l.id=s.id
             JOIN accounts a ON s.author=a.account
             WHERE s.expires>?1 AND a.accepted=1 AND a.blocked=0
             AND NOT EXISTS (SELECT 1 FROM story_delivery WHERE author=s.author AND mode=2)
             ORDER BY s.expires,s.rowid",
        ))?;
        let rows = db(st.query_map([sql_ms(now)], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Vec<u8>>(3)?,
                r.get::<_, bool>(4)?,
                r.get::<_, bool>(5)?,
            ))
        }))?;
        rows.map(|row| {
            let (author, id, at, bytes, seen, liked) = db(row)?;
            let post = Story::decode(bytes.as_slice()).map_err(|_| crate::Error::Storage)?;
            Ok(Frame {
                author: arr16(&author)?,
                id: arr16(&id)?,
                expires_ms: ms(at),
                seen,
                liked,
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
    fn responses_require_live_authorized_posts_and_do_not_create_views() -> Result<()> {
        let mut s = Store::memory(&[9; 32])?;
        let (one, two, other, id) = ([1; 16], [2; 16], [3; 16], [4; 16]);
        for peer in [one, two, other] {
            s.set_accepted(&peer)?;
        }
        let post = Story {
            text: "sky".into(),
            allow_likes: true,
            allow_replies: true,
            ..Story::default()
        };
        s.record_story_send(&id, &one, Some((&post, &[])), 100, true)?;
        s.record_story_send(&id, &two, None, 100, false)?;
        let reply = StoryResponse {
            id: id.to_vec(),
            text: "hi".into(),
            like: None,
        };
        let like = StoryResponse {
            id: id.to_vec(),
            text: String::new(),
            like: Some(true),
        };
        assert!(s.allows_story_message(&one, &id, 110)?);
        assert!(!s.allows_story_message(&two, &id, 110)?);
        assert!(!s.allows_story_message(&other, &id, 110)?);
        assert!(!s.allows_story_message(&one, &id, 86_400_100)?);
        let receive = |peer, r, now| s.receive_story_response(&peer, r, &[5; 16], 105, now);
        assert!(!receive(other, &like, 110)?);
        assert!(!receive(two, &reply, 110)?);
        assert!(!receive(one, &reply, 86_400_100)?);
        assert!(receive(one, &reply, 110)?);
        assert!(!receive(one, &reply, 110)?);
        assert!(receive(two, &like, 110)?);
        assert_eq!(s.story_responses(&id, 111)?.len(), 2);
        assert_eq!(s.story_viewers(&id, 111)?, Vec::<[u8; 16]>::new());
        assert_eq!(
            s.story_responses(&id, 86_400_100)?,
            Vec::<([u8; 16], String)>::new()
        );
        s.set_blocked(&one, true)?;
        assert_eq!(s.story_responses(&id, 111)?.len(), 1);
        s.remove_my_story(&[9; 16], &id, 112)?;
        assert_eq!(
            s.story_responses(&id, 113)?,
            Vec::<([u8; 16], String)>::new()
        );
        Ok(())
    }

    #[test]
    fn response_history_keeps_latest_replies_per_sender() -> Result<()> {
        let mut s = Store::memory(&[9; 32])?;
        let (peer, id) = ([1; 16], [4; 16]);
        s.set_accepted(&peer)?;
        let post = Story {
            text: "sky".into(),
            allow_replies: true,
            ..Story::default()
        };
        s.record_story_send(&id, &peer, Some((&post, &[])), 100, true)?;
        for i in 1..=33 {
            let r = StoryResponse {
                id: id.to_vec(),
                like: None,
                text: i.to_string(),
            };
            assert!(s.receive_story_response(&peer, &r, &[i; 16], 110, 110)?);
        }
        let responses = s.story_responses(&id, 112)?;
        assert_eq!(responses.len(), 32);
        assert_eq!(responses.first().map(|(_, text)| text.as_str()), Some("33"));
        assert_eq!(responses.last().map(|(_, text)| text.as_str()), Some("2"));
        Ok(())
    }

    #[test]
    fn disabled_interactions_and_unlikes_are_enforced_by_author() -> Result<()> {
        let mut s = Store::memory(&[9; 32])?;
        let (peer, id) = ([1; 16], [4; 16]);
        s.set_accepted(&peer)?;
        let mut post = Story {
            text: "sky".into(),
            ..Story::default()
        };
        let mut reaction = StoryResponse {
            id: id.to_vec(),
            like: Some(true),
            text: String::new(),
        };
        s.record_story_send(&id, &peer, Some((&post, &[])), 100, true)?;
        assert!(!s.receive_story_response(&peer, &reaction, &[2; 16], 110, 110)?);
        reaction.like = None;
        reaction.text = "hi".into();
        assert!(!s.receive_story_response(&peer, &reaction, &[3; 16], 111, 111)?);
        assert_eq!(
            s.story_responses(&id, 112)?,
            Vec::<([u8; 16], String)>::new()
        );
        post.allow_likes = true;
        let next = [5; 16];
        s.record_story_send(&next, &peer, Some((&post, &[])), 112, false)?;
        reaction.id = next.to_vec();
        reaction.text.clear();
        reaction.like = Some(true);
        assert!(s.receive_story_response(&peer, &reaction, &[4; 16], 113, 113)?);
        reaction.like = Some(false);
        assert!(s.receive_story_response(&peer, &reaction, &[5; 16], 114, 114)?);
        reaction.like = Some(true);
        assert!(!s.receive_story_response(&peer, &reaction, &[4; 16], 113, 115)?);
        assert_eq!(
            s.story_responses(&next, 116)?,
            Vec::<([u8; 16], String)>::new()
        );
        Ok(())
    }

    #[test]
    fn story_alerts_are_opt_in_consumed_once_and_cancelled_when_hidden() -> Result<()> {
        let mut s = Store::memory(&[9; 32])?;
        let peer = [1; 16];
        s.set_accepted(&peer)?;
        let post = Story {
            text: "sky".into(),
            ..Story::default()
        };
        s.receive_story(&peer, &[2; 16], 1, 1, &post)?;
        s.set_story_delivery(&peer, 1)?;
        assert_eq!(s.take_story_alerts(2)?, Vec::<[u8; 16]>::new());
        s.receive_story(&peer, &[3; 16], 3, 3, &post)?;
        assert_eq!(s.take_story_alerts(4)?, vec![peer]);
        assert_eq!(s.take_story_alerts(4)?, Vec::<[u8; 16]>::new());
        s.receive_story(&peer, &[4; 16], 5, 5, &post)?;
        s.set_story_delivery(&peer, 2)?;
        assert!(s.stories(6)?.is_empty());
        assert_eq!(s.take_story_alerts(6)?, Vec::<[u8; 16]>::new());
        s.set_story_delivery(&peer, 0)?;
        assert_eq!(s.stories(7)?.len(), 3);
        Ok(())
    }

    #[test]
    fn synced_posts_respect_expiry_opt_out_and_out_of_order_removals() -> Result<()> {
        let dir = tempfile::tempdir().map_err(|_| crate::Error::Storage)?;
        let mut s = Store::open(&dir.path().join("stories"), &[6; 32])?;
        let me = [1; 16];
        let id = [2; 16];
        let peer = [3; 16];
        let mut u = songbird_content::schema::OwnStorySync {
            id: id.to_vec(),
            sent_at_ms: 100,
            post: Some(Story {
                text: "sky".into(),
                ..Story::default()
            }),
            audience: vec![peer.to_vec()],
            deleted: false,
            repliers: vec![],
        };
        assert!(!s.receive_own_story(&me, &u, 86_400_100)?);
        assert!(s.my_stories(me, 101)?.is_empty());
        s.set_stories_enabled(false, 101)?;
        assert!(!s.receive_own_story(&me, &u, 102)?);
        s.set_stories_enabled(true, 103)?;
        assert!(!s.receive_own_story(&me, &u, 104)?);
        assert!(s.my_stories(me, 104)?.is_empty());
        u.sent_at_ms = 105;
        assert!(s.receive_own_story(&me, &u, 106)?);
        assert!(!s.receive_own_story(&me, &u, 106)?);
        u.audience.push(vec![9; 16]);
        assert!(!s.receive_own_story(&me, &u, 107)?);
        assert_eq!(s.story_recipients(&id, 107)?.len(), 2);
        assert_eq!(s.my_stories(me, 107)?.len(), 1);
        assert!(s.my_stories(me, 86_400_105)?.is_empty());
        let mut deletion = u.clone();
        deletion.deleted = true;
        deletion.post = None;
        deletion.audience.clear();
        assert!(s.receive_own_story(&me, &deletion, 108)?);
        assert!(!s.receive_own_story(&me, &u, 109)?);
        assert!(s.my_stories(me, 109)?.is_empty());
        deletion.id = vec![4; 16];
        u.id.clone_from(&deletion.id);
        assert!(!s.receive_own_story(&me, &deletion, 110)?);
        assert!(!s.receive_own_story(&me, &u, 111)?);
        assert!(s.my_stories(me, 111)?.is_empty());
        Ok(())
    }

    #[test]
    fn playback_is_local_per_frame_and_survives_an_upgrade() -> Result<()> {
        let dir = tempfile::tempdir().map_err(|_| crate::Error::Storage)?;
        let file = dir.path().join("feed");
        let key = [9; 32];
        let (one, two, first, next) = ([1; 16], [2; 16], [3; 16], [4; 16]);
        let post = Story {
            text: "sky".into(),
            ..Story::default()
        };
        {
            let mut s = Store::open(&file, &key)?;
            s.set_accepted(&one)?;
            s.set_accepted(&two)?;
            s.receive_story(&one, &first, 1, 1, &post)?;
            s.receive_story(&one, &next, 2, 2, &post)?;
            s.receive_story(&two, &next, 3, 3, &post)?;
            // An older device has a receipt marker only.
            s.mark_story_seen(&one, &first)?;
            db(s.db.execute_batch("ALTER TABLE stories DROP COLUMN opened"))?;
        }
        let flags = |s: &Store| -> Result<Vec<bool>> {
            Ok(s.stories(5)?.into_iter().map(|f| f.seen).collect())
        };
        {
            let s = Store::open(&file, &key)?;
            assert_eq!(flags(&s)?, [true, false, false]);
            s.mark_story_opened(&one, &next, 4)?;
            s.mark_story_opened(&one, &next, 5)?;
            assert!(s.needs_story_view(&one, &next, 5)?);
            assert_eq!(flags(&s)?, [true, true, false]);
        }
        let mut s = Store::open(&file, &key)?;
        assert_eq!(flags(&s)?, [true, true, false]);
        s.retract_story(&one, &next, 6)?;
        assert_eq!(flags(&s)?, [true, false]);
        s.set_stories_enabled(false, 7)?;
        s.set_stories_enabled(true, 8)?;
        s.receive_story(&one, &first, 9, 9, &post)?;
        assert!(!s.stories(10)?.into_iter().any(|f| f.seen));
        Ok(())
    }

    #[test]
    fn a_kept_picture_lives_exactly_as_long_as_its_post() -> Result<()> {
        let mut s = Store::memory(&[9; 32])?;
        let (me, peer, id) = ([9; 16], [1; 16], [4; 16]);
        s.set_accepted(&peer)?;
        let post = Story {
            text: "sky".into(),
            ..Story::default()
        };
        let both = |s: &Store| -> Result<_> {
            Ok((
                s.story_picture(Some(&peer), &id)?,
                s.story_picture(None, &id)?,
            ))
        };
        // No post: nothing to keep a picture of.
        s.keep_story_picture(Some(&peer), &id, b"theirs", 1)?;
        s.keep_story_picture(None, &id, b"mine", 1)?;
        assert_eq!(both(&s)?, (None, None));
        s.receive_story(&peer, &id, 1, 1, &post)?;
        s.record_story_send(&id, &peer, Some((&post, &[])), 1, false)?;
        s.keep_story_picture(Some(&peer), &id, b"theirs", 86_400_001)?;
        assert_eq!(both(&s)?, (None, None), "its day is over");
        for _ in 0..2 {
            s.keep_story_picture(Some(&peer), &id, b"theirs", 2)?;
            s.keep_story_picture(None, &id, b"mine", 2)?;
        }
        assert_eq!(
            both(&s)?,
            (Some(b"theirs".to_vec()), Some(b"mine".to_vec()))
        );
        s.remove_my_story(&me, &id, 3)?;
        assert_eq!(both(&s)?, (Some(b"theirs".to_vec()), None));
        s.set_blocked(&peer, true)?;
        assert_eq!(both(&s)?, (None, None));
        Ok(())
    }

    #[test]
    fn only_audience_can_view_and_only_author_can_remove() -> Result<()> {
        let mut s = Store::memory(&[9; 32])?;
        let (me, peer, other, id) = ([1; 16], [2; 16], [3; 16], [4; 16]);
        s.set_accepted(&peer)?;
        s.set_accepted(&other)?;
        let post = Story {
            text: "sky".into(),
            ..Story::default()
        };
        s.record_story_send(&id, &peer, Some((&post, b"bytes".as_slice())), 100, false)?;
        assert_eq!(s.my_stories(me, 101)?.len(), 1);
        assert_eq!(s.my_story_media(&id, 101)?, b"bytes");
        s.receive_story_view(&other, &id, 101)?;
        assert_eq!(s.story_viewers(&id, 102)?, Vec::<[u8; 16]>::new());
        for _ in 0..2 {
            s.receive_story_view(&peer, &id, 102)?;
        }
        assert_eq!(s.story_viewers(&id, 103)?, vec![peer]);
        assert!(s.receive_story(&peer, &id, 100, 103, &post)?);
        assert!(!s.retract_story(&other, &id, 103)?);
        assert_eq!(s.stories(103)?.len(), 1);
        assert!(s.retract_story(&peer, &id, 103)?);
        assert!(!s.receive_story(&peer, &id, 100, 104, &post)?);
        assert!(s.stories(104)?.is_empty());
        assert_eq!(s.remove_my_story(&[9; 16], &id, 105)?, vec![peer]);
        assert!(s.my_story_media(&id, 106).is_err());
        assert_eq!(s.story_viewers(&id, 106)?, Vec::<[u8; 16]>::new());
        s.record_story_send(&id, &peer, Some((&post, &[])), 200, false)?;
        assert!(s.my_stories(me, 86_400_200)?.is_empty());
        s.set_stories_enabled(false, 201)?;
        s.set_stories_enabled(true, 202)?;
        assert!(s.my_stories(me, 203)?.is_empty());
        Ok(())
    }

    #[test]
    fn stories_require_consent_and_expire_even_offline() -> Result<()> {
        let mut store = Store::memory(&[9; 32])?;
        let author = [1; 16];
        let post = Story {
            text: "hello".into(),
            ..Story::default()
        };
        let add = |s: &mut Store, t| s.receive_story(&author, &[2; 16], t, t, &post);
        assert!(!add(&mut store, 10)?);
        assert!(store.stories(10)?.is_empty());
        store.set_accepted(&author)?;
        assert!(add(&mut store, 10)?);
        assert!(!add(&mut store, 10)?);
        assert_eq!(store.stories(11)?.len(), 1);
        assert!(store.stories(86_400_010)?.is_empty());
        store.receive_story(&author, &[2; 16], 10, 86_400_010, &post)?;
        store.receive_story(&author, &[2; 16], u64::MAX, 86_400_010, &post)?;
        assert!(store.stories(86_400_010)?.is_empty());
        add(&mut store, 90_000_000)?;
        store.set_stories_enabled(false, 90_000_001)?;
        assert!(!add(&mut store, 90_000_002)?);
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
