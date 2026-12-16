//! Stickers kept on this device (D-0328): favorites and recents with their artwork, and the
//! packs being made (drafts) with each sticker in them.

use rusqlite::{OptionalExtension, params};
use zeroize::Zeroizing;

use songbird_content::pack::Kind;

use super::{Store, db};
use crate::stickers::{Draft, DraftItem, MAX_SAVED_ART, Published, Saved, SavedList, StickerKey};
use crate::{Error, Result};

/// Separates a sticker's emoji in one column (never inside an emoji).
const EMOJI_SEPARATOR: char = '\u{1f}';

fn list_code(list: SavedList) -> i64 {
    match list {
        SavedList::Favorites => 1,
        SavedList::Recent => 2,
    }
}

fn join(emoji: &[String]) -> String {
    emoji.join(&EMOJI_SEPARATOR.to_string())
}

fn split(joined: &str) -> Vec<String> {
    joined
        .split(EMOJI_SEPARATOR)
        .filter(|e| !e.is_empty())
        .map(str::to_owned)
        .collect()
}

fn id16(b: &[u8]) -> Result<[u8; 16]> {
    <[u8; 16]>::try_from(b).map_err(|_| Error::Storage)
}

fn u32_of(n: i64) -> u32 {
    u32::try_from(n).unwrap_or_default()
}

fn u64_of(n: i64) -> u64 {
    u64::try_from(n).unwrap_or_default()
}

fn i64_of(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// One row of `saved_stickers`, as read.
type SavedRow = (
    Vec<u8>,
    i64,
    Vec<u8>,
    Vec<u8>,
    String,
    String,
    String,
    bool,
    i64,
    bool,
);

impl Store {
    /// Keeps a sticker in a list, newest first; saving it again moves it to the front and keeps
    /// its artwork unless `art` brings new bytes.
    ///
    /// # Errors
    /// [`Error::Malformed`] for artwork over [`MAX_SAVED_ART`]; the store's.
    pub fn save_sticker(&self, list: SavedList, saved: &Saved, art: Option<&[u8]>) -> Result<()> {
        if art.is_some_and(|a| a.len() > MAX_SAVED_ART) {
            return Err(Error::Malformed);
        }
        let k = &saved.key;
        db(self.db.execute(
            "INSERT INTO saved_stickers (list, pack, object, art, pack_key, emoji, description,
                 content_type, bytes, at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (list, pack, object, art) DO UPDATE SET pack_key = ?5, emoji = ?6,
                 description = ?7, content_type = ?8, bytes = COALESCE(?9, bytes), at_ms = ?10",
            params![
                list_code(list),
                &k.pack[..],
                i64::from(k.object),
                &k.art[..],
                &saved.pack_key[..],
                saved.emoji,
                saved.description,
                saved.content_type,
                art,
                i64_of(saved.at_ms),
            ],
        ))
        .map(|_| ())
    }

    /// Takes a sticker out of a list.
    pub fn unsave_sticker(&self, list: SavedList, key: &StickerKey) -> Result<()> {
        db(self.db.execute(
            "DELETE FROM saved_stickers WHERE list = ?1 AND pack = ?2 AND object = ?3 AND art = ?4",
            params![
                list_code(list),
                &key.pack[..],
                i64::from(key.object),
                &key.art[..]
            ],
        ))
        .map(|_| ())
    }

    /// A list, newest first.
    pub fn saved_stickers(&self, list: SavedList) -> Result<Vec<Saved>> {
        let mut st = db(self.db.prepare(
            "SELECT pack, object, art, pack_key, emoji, description, content_type,
                 bytes IS NOT NULL, at_ms, sound IS NOT NULL
             FROM saved_stickers WHERE list = ?1 ORDER BY at_ms DESC, rowid DESC",
        ))?;
        let rows = db(
            st.query_map([list_code(list)], |r| -> rusqlite::Result<SavedRow> {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                ))
            }),
        )?;
        let mut out = Vec::new();
        for row in rows {
            let (pack, object, art, key, emoji, description, content_type, has_art, at, has_sound) =
                db(row)?;
            out.push(Saved {
                key: StickerKey {
                    pack: id16(&pack)?,
                    object: u32_of(object),
                    art: id16(&art)?,
                },
                pack_key: Zeroizing::new(<[u8; 32]>::try_from(key).map_err(|_| Error::Storage)?),
                emoji,
                description,
                content_type,
                has_art,
                has_sound,
                at_ms: u64_of(at),
            });
        }
        Ok(out)
    }

    /// Whether a sticker is in a list.
    pub fn is_saved_sticker(&self, list: SavedList, key: &StickerKey) -> Result<bool> {
        db(self
            .db
            .query_row(
                "SELECT 1 FROM saved_stickers
                 WHERE list = ?1 AND pack = ?2 AND object = ?3 AND art = ?4",
                params![
                    list_code(list),
                    &key.pack[..],
                    i64::from(key.object),
                    &key.art[..]
                ],
                |_| Ok(()),
            )
            .optional())
        .map(|r| r.is_some())
    }

    /// A saved sticker's artwork, from whichever list holds it.
    pub fn saved_sticker_art(&self, key: &StickerKey) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let b: Option<Vec<u8>> = db(self
            .db
            .query_row(
                "SELECT bytes FROM saved_stickers
                 WHERE pack = ?1 AND object = ?2 AND art = ?3 AND bytes IS NOT NULL LIMIT 1",
                params![&key.pack[..], i64::from(key.object), &key.art[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(b.map(Zeroizing::new))
    }

    /// Gives every saved copy of a sticker its artwork (fetched after a favorite synced in).
    ///
    /// # Errors
    /// [`Error::Malformed`] for artwork over [`MAX_SAVED_ART`]; the store's.
    pub fn set_saved_sticker_art(&self, key: &StickerKey, art: &[u8]) -> Result<()> {
        if art.len() > MAX_SAVED_ART {
            return Err(Error::Malformed);
        }
        db(self.db.execute(
            "UPDATE saved_stickers SET bytes = ?4 WHERE pack = ?1 AND object = ?2 AND art = ?3",
            params![&key.pack[..], i64::from(key.object), &key.art[..], art],
        ))
        .map(|_| ())
    }

    /// Gives every saved copy of a sticker its sound (D-0329).
    ///
    /// # Errors
    /// [`Error::Malformed`] for a sound over [`crate::sticker_sound::MAX_SOUND`]; the store's.
    pub fn set_saved_sticker_sound(&self, key: &StickerKey, sound: &[u8]) -> Result<()> {
        if sound.len() > crate::sticker_sound::MAX_SOUND {
            return Err(Error::Malformed);
        }
        db(self.db.execute(
            "UPDATE saved_stickers SET sound = ?4 WHERE pack = ?1 AND object = ?2 AND art = ?3",
            params![&key.pack[..], i64::from(key.object), &key.art[..], sound],
        ))
        .map(|_| ())
    }

    /// A saved sticker's sound, from whichever list holds it.
    pub fn saved_sticker_sound(&self, key: &StickerKey) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let b: Option<Vec<u8>> = db(self
            .db
            .query_row(
                "SELECT sound FROM saved_stickers
                 WHERE pack = ?1 AND object = ?2 AND art = ?3 AND sound IS NOT NULL LIMIT 1",
                params![&key.pack[..], i64::from(key.object), &key.art[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(b.map(Zeroizing::new))
    }

    /// Keeps only the newest `keep` stickers of a list.
    pub fn trim_saved_stickers(&self, list: SavedList, keep: usize) -> Result<()> {
        db(self.db.execute(
            "DELETE FROM saved_stickers WHERE list = ?1 AND rowid NOT IN (
                 SELECT rowid FROM saved_stickers WHERE list = ?1
                 ORDER BY at_ms DESC, rowid DESC LIMIT ?2)",
            params![list_code(list), i64::try_from(keep).unwrap_or(i64::MAX)],
        ))
        .map(|_| ())
    }

    /// Starts a pack being made, of `kind` (stickers, a scene, emoticons; D-0331).
    pub fn create_draft(
        &self,
        id: &[u8; 16],
        kind: Kind,
        title: &str,
        author: &str,
        at_ms: u64,
    ) -> Result<()> {
        db(self.db.execute(
            "INSERT INTO draft_packs (id, title, author, cover, updated_ms, kind)
             VALUES (?1, ?2, ?3, X'', ?4, ?5)",
            params![&id[..], title, author, i64_of(at_ms), i32::from(kind)],
        ))
        .map(|_| ())
    }

    /// The packs being made, last changed first.
    pub fn drafts(&self) -> Result<Vec<Draft>> {
        let ids: Vec<Vec<u8>> = {
            let mut st = db(self
                .db
                .prepare("SELECT id FROM draft_packs ORDER BY updated_ms DESC, rowid DESC"))?;
            let rows = db(st.query_map([], |r| r.get(0)))?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(|_| Error::Storage)?
        };
        ids.iter()
            .filter_map(|id| id16(id).ok())
            .filter_map(|id| self.draft(&id).transpose())
            .collect()
    }

    /// One pack being made, with its stickers in order.
    pub fn draft(&self, id: &[u8; 16]) -> Result<Option<Draft>> {
        type Head = (
            String,
            String,
            Vec<u8>,
            i64,
            Option<Vec<u8>>,
            Option<Vec<u8>>,
            Option<Vec<u8>>,
            i64,
            i32,
        );
        let head: Option<Head> = db(self
            .db
            .query_row(
                "SELECT title, author, cover, updated_ms, published, published_key, token,
                     published_ms, kind
                 FROM draft_packs WHERE id = ?1",
                [&id[..]],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                    ))
                },
            )
            .optional())?;
        let Some((title, author, cover, updated, published, key, token, published_ms, kind)) = head
        else {
            return Ok(None);
        };
        let kind = Kind::try_from(kind)
            .ok()
            .filter(|k| *k != Kind::Unspecified)
            .ok_or(Error::Storage)?;
        let mut st = db(self.db.prepare(
            "SELECT item, emoji, description, duration_ms, sound IS NOT NULL, shortcodes, width,
                 height
             FROM draft_items WHERE draft = ?1 ORDER BY position",
        ))?;
        let rows = db(st.query_map([&id[..]], |r| {
            Ok((
                (
                    r.get::<_, Vec<u8>>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ),
                (
                    r.get::<_, bool>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                ),
            ))
        }))?;
        let mut items = Vec::new();
        for row in rows {
            let ((item, emoji, description, duration), (has_sound, shortcodes, width, height)) =
                db(row)?;
            items.push(DraftItem {
                id: id16(&item)?,
                emoji: split(&emoji),
                description,
                duration_ms: u32_of(duration),
                has_sound,
                shortcodes: split(&shortcodes),
                width: u32_of(width),
                height: u32_of(height),
            });
        }
        let published = match (published, key, token) {
            (Some(p), Some(k), Some(t)) => Some(Published {
                pack: id16(&p)?,
                key: Zeroizing::new(<[u8; 32]>::try_from(k).map_err(|_| Error::Storage)?),
                token: Zeroizing::new(<[u8; 32]>::try_from(t).map_err(|_| Error::Storage)?),
                at_ms: u64_of(published_ms),
            }),
            _ => None,
        };
        let cover = id16(&cover)
            .ok()
            .filter(|c| items.iter().any(|i| i.id == *c));
        Ok(Some(Draft {
            id: *id,
            kind,
            title,
            author,
            cover: cover.or_else(|| items.first().map(|i| i.id)),
            items,
            updated_ms: u64_of(updated),
            published,
        }))
    }

    /// Adds a sticker at the end of a pack being made.
    pub fn add_draft_item(
        &mut self,
        draft: &[u8; 16],
        item: &DraftItem,
        art: &[u8],
        at_ms: u64,
    ) -> Result<()> {
        let tx = db(self.db.transaction())?;
        let position: i64 = db(tx.query_row(
            "SELECT COALESCE(MAX(position), 0) + 1 FROM draft_items WHERE draft = ?1",
            [&draft[..]],
            |r| r.get(0),
        ))?;
        db(tx.execute(
            "INSERT INTO draft_items (draft, item, position, bytes, emoji, description, duration_ms,
                 shortcodes, width, height)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                &draft[..],
                &item.id[..],
                position,
                art,
                join(&item.emoji),
                item.description,
                i64::from(item.duration_ms),
                join(&item.shortcodes),
                i64::from(item.width),
                i64::from(item.height),
            ],
        ))?;
        db(tx.execute(
            "UPDATE draft_packs SET updated_ms = ?2 WHERE id = ?1",
            params![&draft[..], i64_of(at_ms)],
        ))?;
        db(tx.commit())
    }

    /// A sticker's emoji and description in a pack being made.
    pub fn update_draft_item(&self, draft: &[u8; 16], item: &DraftItem, at_ms: u64) -> Result<()> {
        db(self.db.execute(
            "UPDATE draft_items SET emoji = ?3, description = ?4, shortcodes = ?5
             WHERE draft = ?1 AND item = ?2",
            params![
                &draft[..],
                &item.id[..],
                join(&item.emoji),
                item.description,
                join(&item.shortcodes),
            ],
        ))?;
        self.touch_draft(draft, at_ms)
    }

    /// The artwork of a sticker in a pack being made.
    pub fn draft_item_art(
        &self,
        draft: &[u8; 16],
        item: &[u8; 16],
    ) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let b: Option<Vec<u8>> = db(self
            .db
            .query_row(
                "SELECT bytes FROM draft_items WHERE draft = ?1 AND item = ?2",
                params![&draft[..], &item[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(b.map(Zeroizing::new))
    }

    /// Gives a sticker in a pack being made a sound, or takes it away (`None`) (D-0329).
    ///
    /// # Errors
    /// [`Error::Malformed`] for a sound over [`crate::sticker_sound::MAX_SOUND`]; the store's.
    pub fn set_draft_item_sound(
        &self,
        draft: &[u8; 16],
        item: &[u8; 16],
        sound: Option<&[u8]>,
        at_ms: u64,
    ) -> Result<()> {
        if sound.is_some_and(|s| s.len() > crate::sticker_sound::MAX_SOUND) {
            return Err(Error::Malformed);
        }
        db(self.db.execute(
            "UPDATE draft_items SET sound = ?3 WHERE draft = ?1 AND item = ?2",
            params![&draft[..], &item[..], sound],
        ))?;
        self.touch_draft(draft, at_ms)
    }

    /// The sound of a sticker in a pack being made.
    pub fn draft_item_sound(
        &self,
        draft: &[u8; 16],
        item: &[u8; 16],
    ) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let b: Option<Vec<u8>> = db(self
            .db
            .query_row(
                "SELECT sound FROM draft_items WHERE draft = ?1 AND item = ?2 AND sound IS NOT NULL",
                params![&draft[..], &item[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(b.map(Zeroizing::new))
    }

    /// Takes a sticker out of a pack being made.
    pub fn remove_draft_item(&self, draft: &[u8; 16], item: &[u8; 16], at_ms: u64) -> Result<()> {
        db(self.db.execute(
            "DELETE FROM draft_items WHERE draft = ?1 AND item = ?2",
            params![&draft[..], &item[..]],
        ))?;
        self.touch_draft(draft, at_ms)
    }

    /// Puts the stickers of a pack being made in this order (every one named exactly once).
    pub fn order_draft_items(
        &mut self,
        draft: &[u8; 16],
        order: &[[u8; 16]],
        at_ms: u64,
    ) -> Result<()> {
        let tx = db(self.db.transaction())?;
        let count: i64 = db(tx.query_row(
            "SELECT COUNT(*) FROM draft_items WHERE draft = ?1",
            [&draft[..]],
            |r| r.get(0),
        ))?;
        if usize::try_from(count).ok() != Some(order.len()) {
            return Err(Error::Malformed);
        }
        for (n, item) in order.iter().enumerate() {
            let changed = db(tx.execute(
                "UPDATE draft_items SET position = ?3 WHERE draft = ?1 AND item = ?2",
                params![&draft[..], &item[..], i64::try_from(n).unwrap_or(i64::MAX)],
            ))?;
            if changed != 1 {
                return Err(Error::Malformed);
            }
        }
        db(tx.execute(
            "UPDATE draft_packs SET updated_ms = ?2 WHERE id = ?1",
            params![&draft[..], i64_of(at_ms)],
        ))?;
        db(tx.commit())
    }

    /// A pack being made's title, author and cover sticker.
    pub fn describe_draft(
        &self,
        draft: &[u8; 16],
        title: &str,
        author: &str,
        cover: Option<&[u8; 16]>,
        at_ms: u64,
    ) -> Result<()> {
        db(self.db.execute(
            "UPDATE draft_packs SET title = ?2, author = ?3, cover = ?4, updated_ms = ?5
             WHERE id = ?1",
            params![
                &draft[..],
                title,
                author,
                cover.map_or(&[][..], |c| &c[..]),
                i64_of(at_ms)
            ],
        ))
        .map(|_| ())
    }

    /// Records the version of a pack being made that is on the server now.
    pub fn publish_draft(
        &self,
        draft: &[u8; 16],
        pack: &[u8; 16],
        key: &[u8; 32],
        token: &[u8; 32],
        at_ms: u64,
    ) -> Result<()> {
        db(self.db.execute(
            "UPDATE draft_packs SET published = ?2, published_key = ?3, token = ?4, published_ms = ?5
             WHERE id = ?1",
            params![&draft[..], &pack[..], &key[..], &token[..], i64_of(at_ms)],
        ))
        .map(|_| ())
    }

    /// Forgets a pack being made and its stickers.
    pub fn delete_draft(&mut self, draft: &[u8; 16]) -> Result<()> {
        let tx = db(self.db.transaction())?;
        db(tx.execute("DELETE FROM draft_items WHERE draft = ?1", [&draft[..]]))?;
        db(tx.execute("DELETE FROM draft_packs WHERE id = ?1", [&draft[..]]))?;
        db(tx.commit())
    }

    /// The delete token of an installed pack this account made (`None`: someone else's).
    pub fn pack_token(&self, pack: &[u8; 16]) -> Result<Option<Zeroizing<[u8; 32]>>> {
        let t: Option<Option<Vec<u8>>> = db(self
            .db
            .query_row("SELECT token FROM packs WHERE id = ?1", [&pack[..]], |r| {
                r.get(0)
            })
            .optional())?;
        Ok(t.flatten()
            .and_then(|t| <[u8; 32]>::try_from(t).ok())
            .map(Zeroizing::new))
    }

    /// Keeps the delete token of an installed pack this account made.
    pub fn set_pack_token(&self, pack: &[u8; 16], token: &[u8; 32]) -> Result<()> {
        db(self.db.execute(
            "UPDATE packs SET token = ?2 WHERE id = ?1",
            params![&pack[..], &token[..]],
        ))
        .map(|_| ())
    }

    /// Puts the installed packs in this order; packs it doesn't name keep their order after
    /// those it does.
    pub fn order_packs(&mut self, order: &[[u8; 16]]) -> Result<()> {
        let current: Vec<Vec<u8>> = {
            let mut st = db(self.db.prepare("SELECT id FROM packs ORDER BY position"))?;
            let rows = db(st.query_map([], |r| r.get(0)))?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(|_| Error::Storage)?
        };
        let named = order.iter().map(|id| id.to_vec());
        let rest = current
            .iter()
            .filter(|id| !order.iter().any(|o| o.as_slice() == id.as_slice()))
            .cloned();
        let tx = db(self.db.transaction())?;
        for (n, id) in named.chain(rest).enumerate() {
            db(tx.execute(
                "UPDATE packs SET position = ?2 WHERE id = ?1",
                params![id, i64::try_from(n).unwrap_or(i64::MAX)],
            ))?;
        }
        db(tx.commit())
    }

    fn touch_draft(&self, draft: &[u8; 16], at_ms: u64) -> Result<()> {
        db(self.db.execute(
            "UPDATE draft_packs SET updated_ms = ?2 WHERE id = ?1",
            params![&draft[..], i64_of(at_ms)],
        ))
        .map(|_| ())
    }
}

/// Step 16 (D-0328): favorites and recents, packs being made, and the delete token of an
/// installed pack this account made. Safe to run again: a store rewound past it keeps these
/// tables, and the column is added only when missing ([`migrate_16`]).
const MIGRATION_16: &str = "
    CREATE TABLE IF NOT EXISTS saved_stickers (list INTEGER NOT NULL, pack BLOB NOT NULL, object INTEGER NOT NULL,
        art BLOB NOT NULL, pack_key BLOB NOT NULL, emoji TEXT NOT NULL, description TEXT NOT NULL,
        content_type TEXT NOT NULL, bytes BLOB, at_ms INTEGER NOT NULL, sound BLOB,
        PRIMARY KEY (list, pack, object, art));
    CREATE TABLE IF NOT EXISTS draft_packs (id BLOB PRIMARY KEY, title TEXT NOT NULL, author TEXT NOT NULL,
        cover BLOB NOT NULL, updated_ms INTEGER NOT NULL, published BLOB, published_key BLOB,
        token BLOB, published_ms INTEGER NOT NULL DEFAULT 0, kind INTEGER NOT NULL DEFAULT 1);
    CREATE TABLE IF NOT EXISTS draft_items (draft BLOB NOT NULL, item BLOB NOT NULL, position INTEGER NOT NULL,
        bytes BLOB NOT NULL, emoji TEXT NOT NULL, description TEXT NOT NULL, sound BLOB,
        duration_ms INTEGER NOT NULL DEFAULT 0, shortcodes TEXT NOT NULL DEFAULT '',
        width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (draft, item));
    PRAGMA user_version = 16;";

/// Runs step 16 in `tx`.
pub(super) fn migrate_16(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    let has_token: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('packs') WHERE name = 'token')",
        [],
        |r| r.get(0),
    )?;
    if !has_token {
        tx.execute_batch("ALTER TABLE packs ADD COLUMN token BLOB;")?;
    }
    tx.execute_batch(MIGRATION_16)?;
    add_missing_columns(tx)
}

/// Step 17: the columns sound, animated, scene and emoticon packs added after step 16
/// (D-0329, D-0331), on a store that took step 16 before them (each added only when missing),
/// and the emoji this device has used (D-0333).
pub(super) fn migrate_17(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    add_missing_columns(tx)?;
    // The emoji this device has used (D-0333).
    tx.execute_batch(super::emoji_use::TABLE)?;
    // Emoticon reactions' pictures, by their hash (D-0334).
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS reaction_art (sha BLOB PRIMARY KEY, bytes BLOB NOT NULL);",
    )?;
    tx.execute_batch("PRAGMA user_version = 17;")
}

/// Step 18: the reactions' arrival order (D-0334), for stores already at 17.
pub(super) fn migrate_18(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    add_missing_columns(tx)?;
    tx.execute_batch("PRAGMA user_version = 18;")
}

/// The columns added after step 16, each only when missing.
fn add_missing_columns(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    for (table, column, declared) in [
        ("saved_stickers", "sound", "BLOB"),
        ("draft_items", "sound", "BLOB"),
        ("draft_items", "duration_ms", "INTEGER NOT NULL DEFAULT 0"),
        // Scene and emoticon packs (D-0331).
        ("draft_packs", "kind", "INTEGER NOT NULL DEFAULT 1"),
        ("draft_items", "shortcodes", "TEXT NOT NULL DEFAULT ''"),
        ("draft_items", "width", "INTEGER NOT NULL DEFAULT 0"),
        ("draft_items", "height", "INTEGER NOT NULL DEFAULT 0"),
        // Emoticon reactions (D-0334).
        ("reactions", "picture", "BLOB"),
        ("reactions", "picture_sha", "BLOB"),
        // The order reactions arrived here in, across reactors (D-0334).
        ("reactions", "seq", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        let has: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
            [table, column],
            |r| r.get(0),
        )?;
        if !has {
            tx.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} {declared};"
            ))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
    use super::*;

    fn saved(key: StickerKey, at_ms: u64) -> Saved {
        Saved {
            key,
            pack_key: Zeroizing::new([5; 32]),
            emoji: "🐦".into(),
            description: "a bird".into(),
            content_type: "image/webp".into(),
            has_art: false,
            has_sound: false,
            at_ms,
        }
    }

    #[test]
    fn favorites_keep_their_art_and_newest_come_first() {
        let s = Store::memory(&[1; 32]).unwrap();
        let a = StickerKey::in_pack([7; 16], 1);
        let b = StickerKey::of_art(b"made on a phone");
        s.save_sticker(SavedList::Favorites, &saved(a, 10), None)
            .unwrap();
        s.save_sticker(SavedList::Favorites, &saved(b, 20), Some(b"art"))
            .unwrap();
        let list = s.saved_stickers(SavedList::Favorites).unwrap();
        assert_eq!(list.iter().map(|x| x.key).collect::<Vec<_>>(), vec![b, a]);
        assert_eq!((list[0].has_art, list[1].has_art), (true, false));
        // Saving again moves it to the front and keeps its art.
        s.save_sticker(SavedList::Favorites, &saved(b, 5), None)
            .unwrap();
        assert_eq!(&**s.saved_sticker_art(&b).unwrap().unwrap(), b"art");
        // Art fetched later fills it in; it stays in Favorites only.
        s.set_saved_sticker_art(&a, b"fetched").unwrap();
        assert_eq!(&**s.saved_sticker_art(&a).unwrap().unwrap(), b"fetched");
        assert!(s.is_saved_sticker(SavedList::Favorites, &a).unwrap());
        assert!(!s.is_saved_sticker(SavedList::Recent, &a).unwrap());
        s.unsave_sticker(SavedList::Favorites, &a).unwrap();
        assert!(!s.is_saved_sticker(SavedList::Favorites, &a).unwrap());
        assert!(s.saved_sticker_art(&a).unwrap().is_none());
    }

    #[test]
    fn recents_keep_only_the_newest() {
        let s = Store::memory(&[1; 32]).unwrap();
        for n in 0..40u32 {
            s.save_sticker(
                SavedList::Recent,
                &saved(StickerKey::in_pack([9; 16], n), u64::from(n)),
                None,
            )
            .unwrap();
        }
        s.trim_saved_stickers(SavedList::Recent, 30).unwrap();
        let list = s.saved_stickers(SavedList::Recent).unwrap();
        assert_eq!(list.len(), 30);
        assert_eq!(list[0].key.object, 39);
        assert_eq!(list[29].key.object, 10);
    }

    #[test]
    fn drafts_hold_their_stickers_in_order() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let d = [3; 16];
        s.create_draft(&d, Kind::Stickers, "Birds", "", 1).unwrap();
        let item = |n: u8| DraftItem {
            duration_ms: 0,
            has_sound: false,
            id: [n; 16],
            emoji: vec!["🐦".into(), "🎉".into()],
            description: format!("bird {n}"),
            ..DraftItem::default()
        };
        for n in 1..=3 {
            s.add_draft_item(&d, &item(n), &[n; 10], u64::from(n))
                .unwrap();
        }
        let got = s.draft(&d).unwrap().unwrap();
        assert_eq!(got.items, vec![item(1), item(2), item(3)]);
        assert_eq!(got.cover, Some([1; 16]), "the first while none is chosen");
        // Reorder: every sticker exactly once, else nothing changes.
        assert_eq!(
            s.order_draft_items(&d, &[[3; 16], [1; 16]], 9),
            Err(Error::Malformed)
        );
        s.order_draft_items(&d, &[[3; 16], [1; 16], [2; 16]], 9)
            .unwrap();
        let ids: Vec<_> = s
            .draft(&d)
            .unwrap()
            .unwrap()
            .items
            .iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(ids, vec![[3; 16], [1; 16], [2; 16]]);
        // Cover, words and removal.
        s.describe_draft(&d, "Birds 2", "me", Some(&[2; 16]), 10)
            .unwrap();
        s.remove_draft_item(&d, &[1; 16], 11).unwrap();
        let got = s.draft(&d).unwrap().unwrap();
        assert_eq!((got.title.as_str(), got.author.as_str()), ("Birds 2", "me"));
        assert_eq!(got.cover, Some([2; 16]));
        assert_eq!(got.items.len(), 2);
        assert_eq!(
            &**s.draft_item_art(&d, &[3; 16]).unwrap().unwrap(),
            &[3; 10]
        );
        // A cover that was removed falls back to the first.
        s.remove_draft_item(&d, &[2; 16], 12).unwrap();
        assert_eq!(s.draft(&d).unwrap().unwrap().cover, Some([3; 16]));
        // Published, then forgotten.
        s.publish_draft(&d, &[8; 16], &[4; 32], &[6; 32], 12)
            .unwrap();
        let p = s.draft(&d).unwrap().unwrap().published.unwrap();
        assert_eq!(
            (p.pack, *p.key, *p.token, p.at_ms),
            ([8; 16], [4; 32], [6; 32], 12)
        );
        assert_eq!(s.drafts().unwrap().len(), 1);
        s.delete_draft(&d).unwrap();
        assert!(s.draft(&d).unwrap().is_none());
        assert!(s.draft_item_art(&d, &[3; 16]).unwrap().is_none());
    }

    #[test]
    fn installed_packs_keep_tokens_and_take_an_order() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        for n in 1..=3u8 {
            s.put_pack(&[n; 16], &[n; 32], b"m", &[(1, vec![n])])
                .unwrap();
        }
        assert!(s.pack_token(&[2; 16]).unwrap().is_none());
        s.set_pack_token(&[2; 16], &[9; 32]).unwrap();
        assert_eq!(*s.pack_token(&[2; 16]).unwrap().unwrap(), [9; 32]);
        s.order_packs(&[[3; 16], [1; 16]]).unwrap();
        let ids: Vec<_> = s.packs().unwrap().into_iter().map(|p| p.0).collect();
        assert_eq!(ids, vec![[3; 16], [1; 16], [2; 16]]);
    }

    #[test]
    fn oversized_artwork_is_never_kept() {
        let s = Store::memory(&[1; 32]).unwrap();
        let saved = Saved::builtin(0, "🐦", 1);
        let huge = vec![0_u8; MAX_SAVED_ART + 1];
        assert!(matches!(
            s.save_sticker(SavedList::Favorites, &saved, Some(&huge)),
            Err(Error::Malformed)
        ));
        assert_eq!(s.saved_stickers(SavedList::Favorites).unwrap().len(), 0);
        s.save_sticker(SavedList::Favorites, &saved, None).unwrap();
        assert!(matches!(
            s.set_saved_sticker_art(&saved.key, &huge),
            Err(Error::Malformed)
        ));
        assert!(s.saved_sticker_art(&saved.key).unwrap().is_none());
    }

    #[test]
    fn a_draft_keeps_its_kind_and_its_items_names_and_sizes() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let d = [4; 16];
        s.create_draft(&d, Kind::Emoticons, "Faces", "", 1).unwrap();
        let mut item = DraftItem {
            id: [1; 16],
            shortcodes: vec![":wave:".into(), ":hi:".into()],
            width: 128,
            height: 128,
            ..DraftItem::default()
        };
        s.add_draft_item(&d, &item, b"webp", 2).unwrap();
        let got = s.draft(&d).unwrap().unwrap();
        assert_eq!(got.kind, Kind::Emoticons);
        assert_eq!(got.items, vec![item.clone()]);
        item.shortcodes = vec![":bye:".into()];
        s.update_draft_item(&d, &item, 3).unwrap();
        assert_eq!(
            s.draft(&d).unwrap().unwrap().items[0].shortcodes,
            item.shortcodes
        );
        s.create_draft(&[5; 16], Kind::Scene, "Beach", "", 4)
            .unwrap();
        assert_eq!(s.draft(&[5; 16]).unwrap().unwrap().kind, Kind::Scene);
    }

    #[test]
    fn sounds_and_animations_are_kept_beside_the_art() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        // A favorite's sound.
        let saved = Saved::builtin(0, "🐦", 1);
        s.save_sticker(SavedList::Favorites, &saved, Some(b"art"))
            .unwrap();
        assert!(!s.saved_stickers(SavedList::Favorites).unwrap()[0].has_sound);
        s.set_saved_sticker_sound(&saved.key, b"sound").unwrap();
        assert!(s.saved_stickers(SavedList::Favorites).unwrap()[0].has_sound);
        assert_eq!(
            &**s.saved_sticker_sound(&saved.key).unwrap().unwrap(),
            b"sound"
        );
        let huge = vec![0_u8; crate::sticker_sound::MAX_SOUND + 1];
        assert!(matches!(
            s.set_saved_sticker_sound(&saved.key, &huge),
            Err(Error::Malformed)
        ));
        // Saving it again keeps its sound.
        s.save_sticker(SavedList::Favorites, &saved, None).unwrap();
        assert!(s.saved_stickers(SavedList::Favorites).unwrap()[0].has_sound);
        // A sticker being made: its loop's length, and a sound added and taken away.
        let d = [9; 16];
        s.create_draft(&d, Kind::Stickers, "Moving", "", 1).unwrap();
        let item = DraftItem {
            id: [1; 16],
            emoji: vec!["🎉".into()],
            description: String::new(),
            duration_ms: 1_600,
            has_sound: false,
            ..DraftItem::default()
        };
        s.add_draft_item(&d, &item, b"webp", 2).unwrap();
        s.set_draft_item_sound(&d, &item.id, Some(b"m4a"), 3)
            .unwrap();
        let got = s.draft(&d).unwrap().unwrap();
        assert_eq!(
            (got.items[0].duration_ms, got.items[0].has_sound),
            (1_600, true)
        );
        assert_eq!(got.updated_ms, 3);
        assert_eq!(
            &**s.draft_item_sound(&d, &item.id).unwrap().unwrap(),
            b"m4a"
        );
        s.set_draft_item_sound(&d, &item.id, None, 4).unwrap();
        assert!(!s.draft(&d).unwrap().unwrap().items[0].has_sound);
        assert!(s.draft_item_sound(&d, &item.id).unwrap().is_none());
        assert!(matches!(
            s.set_draft_item_sound(&d, &item.id, Some(&huge), 5),
            Err(Error::Malformed)
        ));
    }
}
