//! Own-device read marks use the same local transaction as the badge and
//! message status. Keep only a reference, never a copy of the message.
use super::{MessageRow, Status, Store, db, ms, sql_ms};
use crate::Result;
use rusqlite::{OptionalExtension, params};
use songbird_content::{
    schema::{MessageRef, ReadMark, ReadSync},
    validate::MAX_BATCH,
};

impl Store {
    pub(crate) fn reads_waiting(&self) -> Result<bool> {
        db(self
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM linked_reads)", [], |r| {
                r.get(0)
            }))
    }

    pub(crate) fn next_reads(&self) -> Result<Option<(i64, ReadSync)>> {
        let mut stmt = db(self.db.prepare(
            "SELECT p.seq,m.author,m.id,p.at_ms FROM linked_reads p
             JOIN messages m ON m.rowid=p.message ORDER BY p.seq LIMIT ?1",
        ))?;
        let mut end = 0;
        let mut marks = Vec::new();
        let mut rows = db(stmt.query([MAX_BATCH]))?;
        while let Some(row) = db(rows.next())? {
            end = db(row.get(0))?;
            marks.push(ReadMark {
                message: Some(MessageRef {
                    author: db(row.get(1))?,
                    message_id: db(row.get(2))?,
                }),
                at_ms: ms(db(row.get(3))?),
            });
        }
        Ok((!marks.is_empty()).then_some((end, ReadSync { marks })))
    }

    pub(crate) fn finish_reads(&self, end: i64) -> Result<()> {
        db(self
            .db
            .execute("DELETE FROM linked_reads WHERE seq<=?1", [end]))
        .map(|_| ())
    }

    pub(super) fn enqueue_reads(&self, chat: &[u8; 16], me: &[u8; 16], now: u64) -> Result<()> {
        db(self.db.execute("INSERT OR IGNORE INTO linked_reads(message,at_ms)
            SELECT rowid,?3 FROM messages WHERE chat=?1 AND author!=?2 AND status<3 ORDER BY sent_ms,rowid",
            params![chat, me, sql_ms(now)]))?;
        Ok(())
    }

    /// A mark refers to one message only. Duplicate marks, an outgoing
    /// message, or a reference to a missing message cannot clear other badges.
    pub(crate) fn apply_reads(&mut self, me: &[u8; 16], read: &ReadSync) -> Result<bool> {
        let tx = db(self.db.transaction())?;
        let mut changed = false;
        {
            let mut mark = db(tx.prepare(
                "UPDATE messages SET status=3
                 WHERE author=?1 AND id=?2 AND status<3 RETURNING chat",
            ))?;
            let mut badge = db(tx.prepare("UPDATE chats SET unread=max(0,unread-1) WHERE id=?1"))?;
            for m in &read.marks {
                let Some(r) = &m.message else { continue };
                if r.author == me || r.author.len() != 16 || r.message_id.len() != 16 {
                    continue;
                }
                let chat: Option<Vec<u8>> = db(mark
                    .query_row(params![r.author, r.message_id], |row| row.get(0))
                    .optional())?;
                if let Some(chat) = chat {
                    db(badge.execute([chat]))?;
                    changed = true;
                }
            }
        }
        db(tx.commit())?;
        Ok(changed)
    }
}

// The other device delays its outgoing copies by up to one minute. A recipient
// can acknowledge delivery or read the original before that copy arrives.
// Cap storage at three batches, scoped to the authenticated peer and id.
const TRANSCRIPT_WINDOW_MS: u64 = 60_000;

impl Store {
    pub(crate) fn direct_receipts(
        &mut self,
        me: &[u8; 16],
        peer: &[u8; 16],
        ids: &[Vec<u8>],
        status: Status,
        now: u64,
    ) -> Result<Option<([u8; 16], Status)>> {
        let tx = db(self.db.unchecked_transaction())?;
        let mut last = None;
        let mut linked = None;
        {
            let mut query =
                db(tx.prepare("SELECT chat,status FROM messages WHERE author=?1 AND id=?2"))?;
            let mut remember = db(tx.prepare(
                "INSERT OR IGNORE INTO early_receipts(chat,id,level,at_ms) VALUES(?1,?2,?3,?4)",
            ))?;
            for raw in ids {
                let Ok(id) = <[u8; 16]>::try_from(raw.as_slice()) else {
                    continue;
                };
                let row: Option<(Vec<u8>, i64)> = db(query
                    .query_row(params![me, id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional())?;
                if let Some((chat, current)) = row {
                    if chat == peer {
                        self.receipt(me, &id, peer, status, now, 1)?;
                        last = Some((id, status.max(Status::from_i64(current))));
                    }
                } else if me != peer {
                    if linked.is_none() {
                        linked = Some(self.devices(me)?.len() > 1);
                    }
                    if linked == Some(true) {
                        db(remember.execute(params![peer, id, status.as_i64(), sql_ms(now)]))?;
                    }
                }
            }
        }
        if linked == Some(true) {
            self.prune_early_receipts(now)?;
        }
        db(tx.commit())?;
        Ok(last)
    }

    pub(super) fn prune_early_receipts(&self, now: u64) -> Result<()> {
        db(self.db.execute(
            "DELETE FROM early_receipts WHERE at_ms<?1 OR rowid <=
             (SELECT max(rowid) FROM early_receipts)-?2",
            params![
                sql_ms(now.saturating_sub(TRANSCRIPT_WINDOW_MS)),
                3 * MAX_BATCH
            ],
        ))?;
        Ok(())
    }

    /// The sent copy and any matching receipts commit together, including if
    /// the device was suspended between the two mailbox entries.
    pub(crate) fn insert_transcript(&mut self, row: &mut MessageRow) -> Result<bool> {
        let tx = db(self.db.unchecked_transaction())?;
        if !Self::write_message(&tx, row, false)? {
            return Ok(false);
        }
        {
            let mut stmt = db(tx.prepare(
                "SELECT level,at_ms FROM early_receipts WHERE chat=?1 AND id=?2 ORDER BY level",
            ))?;
            let mut receipts = db(stmt.query(params![row.chat, row.id]))?;
            while let Some(r) = db(receipts.next())? {
                let level = Status::from_i64(db(r.get(0))?);
                let at = ms(db(r.get(1))?);
                if row.stored_ms.abs_diff(at) <= TRANSCRIPT_WINDOW_MS {
                    self.receipt(&row.author, &row.id, &row.chat, level, at, 1)?;
                    row.status = row.status.max(level);
                }
            }
        }
        db(tx.execute(
            "DELETE FROM early_receipts WHERE chat=?1 AND id=?2",
            params![row.chat, row.id],
        ))?;
        db(tx.commit())?;
        Ok(true)
    }
}
