//! The on-device store: `SQLCipher`, the whole file encrypted.
//!
//! - **Key**: 32 random bytes, kept wrapped by the Secure Enclave or Android Keystore by the
//!   platform host and handed in as a raw key (`PRAGMA key = "x'…'"`), so `SQLCipher` runs no
//!   password KDF. Apple builds use `CommonCrypto` for the page cipher; other platforms link a
//!   `libcrypto` at build time (AWS-LC, the same library aws-lc-rs wraps). The `openssl`
//!   crates stay banned (`deny.toml`).
//! - **Schema**: versioned by `PRAGMA user_version`, migrated forward in one transaction per step.
//! - **What is stored**: this device's identity, prekeys and sessions (their own encodings, which
//!   zero their secrets in memory); the accounts and devices met, with the account identity key
//!   pinned on first sight and the highest device-list version seen (PROTOCOL §4.6: never roll
//!   back); chats; messages as their encoded `Content` with the columns lists need; outgoing
//!   status per recipient account; the outbox of sends not yet accepted; a full-text index
//!   (FTS5, inside the encrypted file).
//! - **Status only moves forward** (sending → sent → delivered → read → played), except a failed
//!   send that is retried.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use songbird_proto::envelope::Stamp;
use zeroize::Zeroizing;

use crate::crypto::X25519Pair;
use crate::session::{Local, Prekeys, Session, Sessions};
use crate::{Error, Result};

mod emoji_use;
mod linked_reads;
mod stories;
pub use stories::Frame;
mod stickers;

/// A call link this device made (PROTOCOL §8.4): the link is its root; the admin token lets
/// this device skip the lobby, see who waits, and revoke it.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredCallLink {
    /// The link's root (in the link's fragment).
    pub root: Zeroizing<[u8; 32]>,
    /// The admin token.
    pub admin: Zeroizing<[u8; 32]>,
    /// Its name, shown to people who join.
    pub name: String,
    /// A video call (else audio).
    pub video: bool,
    /// Whether new people wait in a lobby.
    pub lobby: bool,
    /// When the server forgets it.
    pub expires_ms: u64,
}

impl std::fmt::Debug for StoredCallLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredCallLink")
            .field("name", &self.name)
            .field("lobby", &self.lobby)
            .finish_non_exhaustive()
    }
}

/// The secret that marks a view-once message opened.
fn viewed_key(author: &[u8; 16], id: &[u8; 16]) -> String {
    use std::fmt::Write as _;
    let mut key = String::from("viewed.");
    for b in author.iter().chain(id) {
        let _ = write!(key, "{b:02x}");
    }
    key
}

/// One reaction: who, the emoji (an emoticon's shortcode), and an emoticon's picture hash.
pub type ReactionRow = ([u8; 16], String, Option<[u8; 32]>);

/// Where an emoticon reaction's picture is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReactionPicture {
    /// Kept here.
    Here(Vec<u8>),
    /// To fetch: the encoded `AttachmentPointer`.
    Fetch(Vec<u8>),
}

/// A map tile: zoom, column, row.
pub type MapTileKey = (u8, u32, u32);

/// A kept map tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTileRow {
    /// Whether the server has the tile (`false`: outside its archive, nothing to draw).
    pub known: bool,
    /// The tile as the server sent it (gzip or not; empty for an empty tile).
    pub body: Vec<u8>,
}

/// The schema version this code writes. Step 20 brings stickers, emoji and reactions
/// and repeats steps 16 to 18, so a store from either line of work
/// ends up whole.
pub const SCHEMA: i64 = 24;

/// Outgoing message status, as the UI shows it (`crates/content`'s levels, plus the local ones).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// The send failed; the user may retry.
    Failed = -1,
    /// Not yet accepted by the server.
    Sending = 0,
    /// Stored by the server (one tick).
    Sent = 1,
    /// Delivered to a recipient device (two ticks).
    Delivered = 2,
    /// Read.
    Read = 3,
    /// Played (voice notes).
    Played = 4,
}

impl Status {
    /// As stored.
    #[must_use]
    pub fn as_i64(self) -> i64 {
        match self {
            Self::Failed => -1,
            Self::Sending => 0,
            Self::Sent => 1,
            Self::Delivered => 2,
            Self::Read => 3,
            Self::Played => 4,
        }
    }

    fn from_i64(v: i64) -> Self {
        match v {
            -1 => Self::Failed,
            1 => Self::Sent,
            2 => Self::Delivered,
            3 => Self::Read,
            4 => Self::Played,
            _ => Self::Sending,
        }
    }

    /// Whether `self` may become `next`.
    #[must_use]
    pub fn may_become(self, next: Self) -> bool {
        next > self
            || (self == Self::Failed && next == Self::Sending)
            || (self == Self::Sending && next == Self::Failed)
    }
}

/// How a message this account sent reached the server, kept per message for Message
/// info. Everything but [`Self::Sealed`] went identified: the server saw it came from this
/// account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SentAs {
    /// Not known: sent before, by another device of this account, or not sent yet.
    Unknown,
    /// Sealed: the server wasn't told who sent it.
    Sealed,
    /// A message request, or to someone who hasn't shared their profile key: no access key to
    /// seal it with.
    Request,
    /// A post in a channel: the server checks who posts.
    Channel,
    /// The server takes no sealed sends.
    ServerOff,
    /// The server refused it sealed.
    Refused,
    /// This device's own group change was in flight.
    GroupChanging,
    /// To this account's own devices: the server knows them.
    Own,
    /// A nudge: the server keeps a budget per pair, so it knows who nudges whom.
    Nudge,
}

impl SentAs {
    /// As stored.
    #[must_use]
    pub fn code(self) -> i64 {
        match self {
            Self::Unknown => 0,
            Self::Sealed => 1,
            Self::Request => 2,
            Self::Channel => 3,
            Self::ServerOff => 4,
            Self::Refused => 5,
            Self::GroupChanging => 6,
            Self::Own => 7,
            Self::Nudge => 8,
        }
    }

    /// The stored code's meaning ([`Self::Unknown`] for one this version doesn't know).
    #[must_use]
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => Self::Sealed,
            2 => Self::Request,
            3 => Self::Channel,
            4 => Self::ServerOff,
            5 => Self::Refused,
            6 => Self::GroupChanging,
            7 => Self::Own,
            8 => Self::Nudge,
            _ => Self::Unknown,
        }
    }
}

/// The chat notice code for "the server refused sealed delivery here".
pub const NOTICE_SEALED_REFUSED: u8 = 6;
/// The notice kind for messages deleted before this device read them (count 1), or that may
/// have been (count 0).
pub const NOTICE_MISSED: u8 = 8;
/// Unexplained refusals in one chat before the user is told.
const REFUSALS_TO_TELL: i64 = 3;
/// …within this long (a day).
const REFUSAL_WINDOW_MS: i64 = 86_400_000;
/// The user is told at most this often per chat (a week).
const TELL_AGAIN_MS: i64 = 7 * 86_400_000;

/// One recipient's receipts for a message this account sent (Message info).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptTimes {
    /// Who the receipts came from.
    pub account: [u8; 16],
    /// The highest level they reached.
    pub level: Status,
    /// When it was first delivered to one of their devices (ms), when known.
    pub delivered_ms: Option<u64>,
    /// When they read it, when known.
    pub read_ms: Option<u64>,
    /// When they played it (voice notes), when known.
    pub played_ms: Option<u64>,
}

/// A chat as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRow {
    /// The chat: the peer's account for 1:1, the group ID for groups.
    pub id: [u8; 16],
    /// Whether it is a group.
    pub group: bool,
    /// Time of the last message (ms).
    pub last_ms: u64,
    /// Preview of the last message.
    pub preview: String,
    /// Unread count.
    pub unread: u32,
}

/// A stored message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    /// Chat.
    pub chat: [u8; 16],
    /// Author account.
    pub author: [u8; 16],
    /// Message ID.
    pub id: [u8; 16],
    /// Sender's clock (ms).
    pub sent_ms: u64,
    /// When this device stored it (ms).
    pub stored_ms: u64,
    /// The text, for lists and search (empty for non-text kinds).
    pub text: String,
    /// Latest accepted edit. Zero for original messages and rows from before revision tracking.
    pub edit_revision: u32,
    /// The encoded `Content`.
    pub content: Vec<u8>,
    /// Outgoing status (incoming messages: `Delivered`, then `Read` once read here).
    pub status: Status,
}

/// A live location as this device has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveRow {
    /// The sharer.
    pub author: [u8; 16],
    /// The message that started it.
    pub id: [u8; 16],
    /// Its chat.
    pub chat: [u8; 16],
    /// Where it is now, degrees × 10⁷.
    pub lat_e7: i32,
    /// Degrees × 10⁷.
    pub lon_e7: i32,
    /// Metres (0 unknown).
    pub accuracy_m: u32,
    /// The highest update applied (0: none yet).
    pub counter: u32,
    /// When it ends (or ended), this device's clock.
    pub ends_ms: u64,
    /// When it last moved.
    pub updated_ms: u64,
}

const LIVE_COLUMNS: &str =
    "author, id, chat, lat_e7, lon_e7, accuracy_m, counter, ends_ms, updated_ms";

fn row_live(r: &rusqlite::Row<'_>) -> rusqlite::Result<Result<LiveRow>> {
    let (author, id, chat): (Vec<u8>, Vec<u8>, Vec<u8>) = (r.get(0)?, r.get(1)?, r.get(2)?);
    let (lat, lon, acc, counter, ends, updated): (i32, i32, i64, i64, i64, i64) = (
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
    );
    Ok((|| {
        Ok(LiveRow {
            author: arr16(&author)?,
            id: arr16(&id)?,
            chat: arr16(&chat)?,
            lat_e7: lat,
            lon_e7: lon,
            accuracy_m: u32::try_from(acc).unwrap_or(0),
            counter: u32::try_from(counter).unwrap_or(0),
            ends_ms: ms(ends),
            updated_ms: ms(updated),
        })
    })())
}

/// A live location's start in a stored message: (lat × 10⁷, lon × 10⁷, accuracy, seconds).
/// Keeps one answer to a location request: a later one (by when it was sent) replaces an
/// earlier one of the same person. Answers whether it changed.
#[allow(clippy::too_many_arguments, reason = "one answer's fields")]
fn put_reply(
    db_: &Connection,
    author: &[u8; 16],
    id: &[u8; 16],
    responder: &[u8; 16],
    chat: &[u8; 16],
    answer: LocationAnswer,
    reply: Option<&[u8; 16]>,
    at_ms: u64,
) -> Result<bool> {
    let n = db(db_.execute(
        "INSERT INTO location_replies (author, id, responder, chat, answer, reply, at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (author, id, responder) DO UPDATE SET chat = ?4, answer = ?5, reply = ?6,
             at_ms = ?7 WHERE at_ms <= ?7",
        params![
            &author[..],
            &id[..],
            &responder[..],
            &chat[..],
            answer.code(),
            reply.map_or(&[][..], |r| &r[..]),
            sql_ms(at_ms)
        ],
    ))?;
    Ok(n > 0)
}

fn live_start(content: &[u8]) -> Option<(i32, i32, u32, u32)> {
    use songbird_content::schema::{content::Body, data_message::Kind};
    let c = <songbird_content::schema::Content as prost::Message>::decode(content).ok()?;
    let Some(Body::Data(d)) = c.body else {
        return None;
    };
    let Some(Kind::Message(m)) = d.kind else {
        return None;
    };
    let l = m.location?;
    (l.live_s > 0).then_some((l.latitude_e7, l.longitude_e7, l.accuracy_m, l.live_s))
}

/// The location request a message answers, if it does: (its author, its id, the
/// answer: [`LocationAnswer::Place`] or [`LocationAnswer::Live`]).
fn answer_in(content: &[u8]) -> Option<([u8; 16], [u8; 16], LocationAnswer)> {
    use songbird_content::schema::{content::Body, data_message::Kind};
    let decoded = <songbird_content::schema::Content as prost::Message>::decode(content).ok()?;
    let Some(Body::Data(data)) = decoded.body else {
        return None;
    };
    let Some(Kind::Message(message)) = data.kind else {
        return None;
    };
    let pin = message.location?;
    let asked = pin.answers?;
    Some((
        <[u8; 16]>::try_from(asked.author.as_slice()).ok()?,
        <[u8; 16]>::try_from(asked.message_id.as_slice()).ok()?,
        if pin.live_s > 0 {
            LocationAnswer::Live
        } else {
            LocationAnswer::Place
        },
    ))
}

/// How someone answered a location request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationAnswer {
    /// Sent where they are, once.
    Place = 1,
    /// Shared their live location.
    Live = 2,
    /// Won't share.
    Declined = 3,
}

impl LocationAnswer {
    /// Its number in the store.
    const fn code(self) -> i64 {
        match self {
            Self::Place => 1,
            Self::Live => 2,
            Self::Declined => 3,
        }
    }

    fn from_i64(v: i64) -> Option<Self> {
        match v {
            1 => Some(Self::Place),
            2 => Some(Self::Live),
            3 => Some(Self::Declined),
            _ => None,
        }
    }
}

/// One person's answer to a location request, as kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocationReplyRow {
    /// Who answered.
    pub responder: [u8; 16],
    /// The chat the answer came in.
    pub chat: [u8; 16],
    /// How.
    pub answer: LocationAnswer,
    /// The message that carried it (a place or a live location); `None` for a decline.
    pub reply: Option<[u8; 16]>,
    /// When it was sent.
    pub at_ms: u64,
}

/// What proves that someone wrote to this account (PROTOCOL §5.14), kept for a stranger's
/// messages.
#[derive(Clone, PartialEq, Eq)]
pub struct Proof {
    /// The message.
    pub id: [u8; 16],
    /// The server's stamp.
    pub stamp: Stamp,
    /// The franking key and the content as received; both empty once the message is deleted for
    /// everyone.
    pub franking_key: Vec<u8>,
    pub content: Vec<u8>,
}

impl std::fmt::Debug for Proof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Proof")
            .field("content_len", &self.content.len())
            .finish_non_exhaustive()
    }
}

/// An installed pack as kept: (id, pack key, the manifest's encoding).
pub type StoredPack = ([u8; 16], Zeroizing<[u8; 32]>, Vec<u8>);
/// A file kept on this device (decrypted, in this store).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptFile {
    pub chat: [u8; 16],
    pub author: [u8; 16],
    pub id: [u8; 16],
    pub idx: u32,
    pub bytes: u64,
    pub stored_ms: u64,
    /// The message's encoded `Content` (its attachment pointers name and type the file).
    pub content: Vec<u8>,
}

/// A message in a chat: (chat, author, id).
pub type ChatMessage = ([u8; 16], [u8; 16], [u8; 16]);
/// A pinned message: (author, id, pinned until, ms).
pub type PinRow = ([u8; 16], [u8; 16], u64);
/// The vote that counts in a closed poll: (voter, counter).
pub type VoteHead = ([u8; 16], u64);
/// A poll vote: (voter, counter, options).
pub type VoteRow = ([u8; 16], u64, Vec<u32>);
/// An outbox entry: idempotency key, chat, message ID, content.
pub type OutboxEntry = ([u8; 16], [u8; 16], [u8; 16], Vec<u8>);

/// A security line as stored: (`at_ms`, kind, count, who).
pub type ChatNoticeRow = (u64, u8, u32, Vec<u8>);

/// A pending photo or file message: its chat, whether that is a group, its content and
/// its preview.
pub type PendingMedia = ([u8; 16], bool, Vec<u8>, String);

/// The store.
#[derive(Debug)]
pub struct Store {
    db: Connection,
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter()
        .fold(String::with_capacity(b.len() * 2), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
}

fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

/// An account and the profile key it shared.
pub type ProfileKeyOf = ([u8; 16], Zeroizing<[u8; 32]>);

fn arr16(v: &[u8]) -> Result<[u8; 16]> {
    v.try_into().map_err(|_| Error::Storage)
}

fn ms(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

fn sql_ms(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl Store {
    /// Opens (or creates) the store at `path` with its 32-byte key.
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self> {
        Self::init(db(Connection::open(path))?, key)
    }

    /// An in-memory store (tests, and a locked app's empty view).
    pub fn memory(key: &[u8; 32]) -> Result<Self> {
        Self::init(db(Connection::open_in_memory())?, key)
    }

    fn init(db: Connection, key: &[u8; 32]) -> Result<Self> {
        let pragma = Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", hex(key)));
        db.execute_batch(&pragma).map_err(|_| Error::Storage)?;
        // A wrong key fails on the first read, not at `PRAGMA key`.
        db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
            .map_err(|_| Error::Locked)?;
        db.execute_batch(
            "PRAGMA cipher_memory_security = ON; PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA secure_delete = ON;",
        )
        .map_err(|_| Error::Storage)?;
        let mut s = Self { db };
        s.migrate()?;
        s.db.execute_batch(
            "CREATE TABLE IF NOT EXISTS linked_reads(
             seq INTEGER PRIMARY KEY AUTOINCREMENT, message INTEGER UNIQUE NOT NULL
             REFERENCES messages(rowid) ON DELETE CASCADE, at_ms INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS early_receipts(
             chat BLOB NOT NULL,id BLOB NOT NULL,level INTEGER NOT NULL,at_ms INTEGER NOT NULL,
             UNIQUE(chat,id,level));
             CREATE TABLE IF NOT EXISTS pg1_retired(
            g BLOB NOT NULL,account BLOB NOT NULL,device BLOB NOT NULL,
            identity BLOB NOT NULL,owner BLOB NOT NULL,PRIMARY KEY(g,device));",
        )
        .map_err(|_| Error::Storage)?;
        Ok(s)
    }

    fn migrate(&mut self) -> Result<()> {
        let v: i64 = db(self.db.query_row("PRAGMA user_version", [], |r| r.get(0)))?;
        if v > SCHEMA {
            return Err(Error::Storage);
        }
        if v < 1 {
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL);
                 CREATE TABLE sessions (account BLOB NOT NULL, device BLOB NOT NULL, idx INTEGER NOT NULL,
                     record BLOB NOT NULL, PRIMARY KEY (account, device, idx));
                 CREATE TABLE accounts (account BLOB PRIMARY KEY, identity_key BLOB NOT NULL,
                     verified INTEGER NOT NULL DEFAULT 0, list_version INTEGER NOT NULL DEFAULT 0,
                     profile_key BLOB);
                 CREATE TABLE devices (account BLOB NOT NULL, device BLOB NOT NULL, identity_key BLOB NOT NULL,
                     PRIMARY KEY (account, device));
                 CREATE TABLE chats (id BLOB PRIMARY KEY, is_group INTEGER NOT NULL, last_ms INTEGER NOT NULL,
                     preview TEXT NOT NULL, unread INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE messages (rowid INTEGER PRIMARY KEY, chat BLOB NOT NULL, author BLOB NOT NULL,
                     id BLOB NOT NULL, sent_ms INTEGER NOT NULL, stored_ms INTEGER NOT NULL, text TEXT NOT NULL,
                     content BLOB NOT NULL, status INTEGER NOT NULL, UNIQUE (author, id));
                 CREATE INDEX messages_by_chat ON messages (chat, sent_ms, rowid);
                 CREATE TABLE receipts (author BLOB NOT NULL, id BLOB NOT NULL, account BLOB NOT NULL,
                     level INTEGER NOT NULL, ms INTEGER NOT NULL, PRIMARY KEY (author, id, account));
                 CREATE TABLE outbox (idem BLOB PRIMARY KEY, created_ms INTEGER NOT NULL, chat BLOB NOT NULL,
                     message BLOB NOT NULL, content BLOB NOT NULL);
                 CREATE VIRTUAL TABLE search USING fts5(text, content='messages', content_rowid='rowid',
                     tokenize='unicode61 remove_diacritics 2');
                 CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN
                     INSERT INTO search(rowid, text) VALUES (new.rowid, new.text); END;
                 CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN
                     INSERT INTO search(search, rowid, text) VALUES ('delete', old.rowid, old.text); END;
                 CREATE TRIGGER messages_au AFTER UPDATE OF text ON messages BEGIN
                     INSERT INTO search(search, rowid, text) VALUES ('delete', old.rowid, old.text);
                     INSERT INTO search(rowid, text) VALUES (new.rowid, new.text); END;
                 PRAGMA user_version = 1;",
            ))?;
            db(tx.commit())?;
        }
        if v < 2 {
            // Attachments' plaintext, inside the encrypted file like everything else.
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "CREATE TABLE files (author BLOB NOT NULL, id BLOB NOT NULL, idx INTEGER NOT NULL,
                     bytes BLOB NOT NULL, PRIMARY KEY (author, id, idx));
                 PRAGMA user_version = 2;",
            ))?;
            db(tx.commit())?;
        }
        if v < 3 {
            // Reactions: one per reactor and message, the newest counter wins (PROTOCOL §5.5).
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "CREATE TABLE reactions (author BLOB NOT NULL, id BLOB NOT NULL, reactor BLOB NOT NULL,
                     emoji TEXT NOT NULL, counter INTEGER NOT NULL, PRIMARY KEY (author, id, reactor));
                 PRAGMA user_version = 3;",
            ))?;
            db(tx.commit())?;
        }
        if v < 4 {
            // Blocks (PROTOCOL §5.11) and the proof each received message can be reported with
            // (§5.14: the stamp, the franking key and the content exactly as received).
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "ALTER TABLE accounts ADD COLUMN blocked INTEGER NOT NULL DEFAULT 0;
                 CREATE TABLE franks (rowid INTEGER PRIMARY KEY, author BLOB NOT NULL, id BLOB NOT NULL,
                     stamp BLOB NOT NULL, franking_key BLOB NOT NULL, content BLOB NOT NULL,
                     UNIQUE (author, id));
                 PRAGMA user_version = 4;",
            ))?;
            db(tx.commit())?;
        }
        self.migrate_later(v)
    }

    /// Schema steps 5 and later (call links, chat state, packs, requests and receipt times).
    fn migrate_later(&mut self, v: i64) -> Result<()> {
        if v < 5 {
            // Call links this device made (PROTOCOL §8.4, §8.7): the root (the link itself) and
            // the admin token, which only this store holds.
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "CREATE TABLE call_links (root BLOB PRIMARY KEY, admin BLOB NOT NULL,
                     name TEXT NOT NULL, video INTEGER NOT NULL, lobby INTEGER NOT NULL,
                     expires_ms INTEGER NOT NULL);
                 PRAGMA user_version = 5;",
            ))?;
            db(tx.commit())?;
        }
        if v < 6 {
            // Disappearing messages (a time each message goes), each chat's timer, pins and poll
            // votes (PROTOCOL §5.4, §5.8, §5.9).
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "ALTER TABLE messages ADD COLUMN expires_ms INTEGER NOT NULL DEFAULT 0;
                 CREATE INDEX messages_by_expiry ON messages (expires_ms) WHERE expires_ms > 0;
                 CREATE TABLE chat_timers (chat BLOB PRIMARY KEY, timer_s INTEGER NOT NULL);
                 CREATE TABLE pins (chat BLOB NOT NULL, author BLOB NOT NULL, id BLOB NOT NULL,
                     until_ms INTEGER NOT NULL, PRIMARY KEY (chat, author, id));
                 CREATE TABLE poll_votes (author BLOB NOT NULL, id BLOB NOT NULL, voter BLOB NOT NULL,
                     counter INTEGER NOT NULL, options BLOB NOT NULL, PRIMARY KEY (author, id, voter));
                 CREATE TABLE poll_closes (author BLOB NOT NULL, id BLOB NOT NULL, heads BLOB NOT NULL,
                     PRIMARY KEY (author, id));
                 PRAGMA user_version = 6;",
            ))?;
            db(tx.commit())?;
        }
        if v < 7 {
            // Installed packs (PROTOCOL §7.4): the pack key, the opened manifest and every asset,
            // kept encrypted here like everything else.
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "CREATE TABLE packs (id BLOB PRIMARY KEY, key BLOB NOT NULL, manifest BLOB NOT NULL,
                     position INTEGER NOT NULL);
                 CREATE TABLE pack_items (id BLOB NOT NULL, object INTEGER NOT NULL, bytes BLOB NOT NULL,
                     PRIMARY KEY (id, object));
                 PRAGMA user_version = 7;",
            ))?;
            db(tx.commit())?;
        }
        if v < 8 {
            // Message requests (PROTOCOL §5.10): whether this account accepted talking
            // with another (wrote to it, accepted its request, or another of its devices did).
            // Every account known before this step was treated as accepted, so it stays so.
            // And each receipt level's own time, for Message info (only the newest was kept).
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "ALTER TABLE accounts ADD COLUMN accepted INTEGER NOT NULL DEFAULT 0;
                 UPDATE accounts SET accepted = 1;
                 ALTER TABLE receipts ADD COLUMN delivered_ms INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE receipts ADD COLUMN read_ms INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE receipts ADD COLUMN played_ms INTEGER NOT NULL DEFAULT 0;
                 UPDATE receipts SET delivered_ms = ms WHERE level = 2;
                 UPDATE receipts SET read_ms = ms WHERE level = 3;
                 UPDATE receipts SET played_ms = ms WHERE level = 4;
                 PRAGMA user_version = 8;",
            ))?;
            db(tx.commit())?;
        }
        if v < 9 {
            // Photo and file messages written but not yet sent: their content before
            // the uploads (pointers filled in as each upload is done), so they survive a restart
            // and go with their own message id once there is a connection.
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "CREATE TABLE pending_media (message BLOB PRIMARY KEY, chat BLOB NOT NULL,
                   is_group INTEGER NOT NULL, created_ms INTEGER NOT NULL, content BLOB NOT NULL,
                   preview TEXT NOT NULL);
                 PRAGMA user_version = 9;",
            ))?;
            db(tx.commit())?;
        }
        if v < 11 {
            // Answers to events (RSVPs): the last answer of each person, by their
            // counter, as reactions keep theirs.
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "CREATE TABLE rsvps (author BLOB NOT NULL, id BLOB NOT NULL, responder BLOB NOT NULL,
                   answer INTEGER NOT NULL, counter INTEGER NOT NULL,
                   PRIMARY KEY (author, id, responder));
                 PRAGMA user_version = 11;",
            ))?;
            db(tx.commit())?;
        }
        if v < 12 {
            // Security lines in a chat: this device's own, never sent or synced.
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch(
                "CREATE TABLE chat_notices (chat BLOB NOT NULL, at_ms INTEGER NOT NULL,
                   kind INTEGER NOT NULL, count INTEGER NOT NULL);
                 CREATE INDEX chat_notices_by_chat ON chat_notices (chat, at_ms);
                 PRAGMA user_version = 12;",
            ))?;
            db(tx.commit())?;
        }
        self.migrate_newest(v)?;
        if v < 23 {
            // Previous pairwise chains cannot be imported into libsignal.
            // Keep the device keys, prekeys, history and MLS state intact.
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch("DELETE FROM sessions; PRAGMA user_version=23;"))?;
            db(tx.commit())?;
        }
        if v < 24 {
            // Only a stranger's messages can be reported (PROTOCOL §5.14): the copies kept of
            // contacts' and groups' messages go.
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch("DELETE FROM franks; PRAGMA user_version=24;"))?;
            db(tx.commit())?;
        }
        Ok(())
    }

    /// Schema steps 13 and later, each its own function.
    fn migrate_newest(&mut self, v: i64) -> Result<()> {
        if v < 13 {
            self.migrate_13()?;
        }
        if v < 14 {
            self.migrate_14()?;
        }
        if v < 15 {
            self.migrate_15()?;
        }
        if v < 16 {
            self.migrate_16()?;
        }
        if v < 17 {
            self.migrate_17()?;
        }
        if v < 20 {
            // Every part of this is idempotent: a store that took the sticker steps as 16 to
            // 19 before main's 16 to 18 gains those too, and main's 18 gains the stickers.
            self.migrate_16()?;
            self.migrate_17()?;
            self.migrate_18()?;
            let tx = db(self.db.transaction())?;
            db(stickers::migrate_20(&tx))?;
            db(tx.commit())?;
        }
        if v < 21 {
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch("CREATE TABLE IF NOT EXISTS stories(author BLOB NOT NULL,id BLOB NOT NULL, expires INTEGER NOT NULL,post BLOB NOT NULL,PRIMARY KEY(author,id));
                CREATE INDEX IF NOT EXISTS story_expiry ON stories(expires);
                CREATE TABLE IF NOT EXISTS story_pref(id INTEGER PRIMARY KEY, start INTEGER NOT NULL);
                CREATE TRIGGER IF NOT EXISTS stories_block AFTER UPDATE OF blocked ON accounts WHEN NEW.blocked=1 BEGIN DELETE FROM stories WHERE author=NEW.account; END;
                PRAGMA user_version=21;"))?;
            db(tx.commit())?;
        }
        if v < 22 {
            let tx = db(self.db.transaction())?;
            db(tx.execute_batch("
              CREATE TABLE IF NOT EXISTS my_stories(id BLOB PRIMARY KEY, expires INTEGER NOT NULL, post BLOB NOT NULL, media BLOB NOT NULL);
              CREATE TABLE IF NOT EXISTS story_audience(id BLOB NOT NULL, peer BLOB NOT NULL, seen INTEGER, PRIMARY KEY(id,peer));
              CREATE TABLE IF NOT EXISTS story_removed(author BLOB NOT NULL, id BLOB NOT NULL, expires INTEGER NOT NULL, PRIMARY KEY(author,id));
              CREATE TRIGGER IF NOT EXISTS story_cleanup AFTER DELETE ON my_stories BEGIN DELETE FROM story_audience WHERE id=OLD.id; END;
              CREATE TRIGGER IF NOT EXISTS story_forget AFTER UPDATE OF blocked ON accounts WHEN NEW.blocked=1 BEGIN DELETE FROM story_audience WHERE peer=NEW.account; END;
              PRAGMA user_version=22;"))?;
            if !db(tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('stories') WHERE name='seen')",
                [],
                |r| r.get::<_, bool>(0),
            ))? {
                db(tx.execute_batch(
                    "ALTER TABLE stories ADD COLUMN seen INTEGER NOT NULL DEFAULT 0;",
                ))?;
            }
            db(tx.commit())?;
        }
        db(self.db.execute_batch("
            CREATE TABLE IF NOT EXISTS story_grants(
                id BLOB NOT NULL, peer BLOB NOT NULL, likes INTEGER NOT NULL, replies INTEGER NOT NULL,
                liked INTEGER NOT NULL DEFAULT 0, changed INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(id,peer));
            CREATE TRIGGER IF NOT EXISTS story_grant_cleanup AFTER DELETE ON story_audience BEGIN
                DELETE FROM story_grants WHERE id=OLD.id AND peer=OLD.peer;
            END;
            CREATE TABLE IF NOT EXISTS story_delivery(author BLOB PRIMARY KEY, mode INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS story_local(author BLOB NOT NULL, id BLOB NOT NULL, liked INTEGER NOT NULL DEFAULT 0,
                alert INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(author,id));
            CREATE TRIGGER IF NOT EXISTS story_local_cleanup AFTER DELETE ON stories BEGIN
                DELETE FROM story_local WHERE author=OLD.author AND id=OLD.id;
            END;
            CREATE TRIGGER IF NOT EXISTS story_local_insert AFTER INSERT ON stories BEGIN
                INSERT OR IGNORE INTO story_local(author,id,alert) VALUES(NEW.author, NEW.id,
                    EXISTS(SELECT 1 FROM story_delivery WHERE author=NEW.author AND mode=1));
            END;
        "))?;
        db(self.db.execute_batch(stories::PICTURES))?;
        // Local playback is independent of the existing outgoing receipt marker.
        // Old clients name their columns and can still use the same store.
        if !db(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('stories') WHERE name='opened')",
            [],
            |r| r.get::<_, bool>(0),
        ))? {
            db(self.db.execute_batch(
                "ALTER TABLE stories ADD COLUMN opened INTEGER NOT NULL DEFAULT 0;",
            ))?;
        }
        // Additive local metadata, like pg1_retired. Older clients name the
        // columns they read/write, so they can still open and use this version of the store.
        if !db(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('messages') WHERE name='edit_revision')",
            [],
            |r| r.get::<_, bool>(0),
        ))? {
            db(self.db.execute_batch(
                "ALTER TABLE messages ADD COLUMN edit_revision INTEGER NOT NULL DEFAULT 0;",
            ))?;
        }
        Ok(())
    }

    /// Who each of this account's group messages went to: its ticks wait for them, and
    /// for nobody who joined later.
    fn migrate_18(&mut self) -> Result<()> {
        let tx = db(self.db.transaction())?;
        db(tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS audiences (author BLOB NOT NULL, id BLOB NOT NULL, account BLOB NOT NULL,
                 PRIMARY KEY (author, id, account));
             PRAGMA user_version = 18;",
        ))?;
        db(tx.commit())
    }

    /// How each message this account sent reached the server, and refusals of sealed sends the
    /// server couldn't explain, per chat.
    fn migrate_17(&mut self) -> Result<()> {
        let tx = db(self.db.transaction())?;
        let has_sent_as: bool = db(tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('messages') WHERE name = 'sent_as')",
            [],
            |r| r.get(0),
        ))?;
        if !has_sent_as {
            db(tx.execute_batch(
                "ALTER TABLE messages ADD COLUMN sent_as INTEGER NOT NULL DEFAULT 0;",
            ))?;
        }
        db(tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS sealed_refusals (chat BLOB PRIMARY KEY, count INTEGER NOT NULL,
                 first_ms INTEGER NOT NULL, told_ms INTEGER NOT NULL);
             PRAGMA user_version = 17;",
        ))?;
        db(tx.commit())
    }

    /// Map tiles kept on this device: public `OpenStreetMap` data, but which ones are
    /// here says where the person looked, so they live in this encrypted store and go with it.
    fn migrate_16(&mut self) -> Result<()> {
        let tx = db(self.db.transaction())?;
        db(tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS map_tiles (z INTEGER NOT NULL, x INTEGER NOT NULL, y INTEGER NOT NULL,
                 known INTEGER NOT NULL, body BLOB NOT NULL, fetched_ms INTEGER NOT NULL,
                 used_ms INTEGER NOT NULL, PRIMARY KEY (z, x, y));
             CREATE INDEX IF NOT EXISTS map_tiles_used ON map_tiles (used_ms);
             PRAGMA user_version = 16;",
        ))?;
        db(tx.commit())
    }

    /// Answers to location requests: each person's last one, with the message that
    /// carried it (none for a decline).
    fn migrate_15(&mut self) -> Result<()> {
        let tx = db(self.db.transaction())?;
        db(tx.execute_batch(
            "CREATE TABLE location_replies (author BLOB NOT NULL, id BLOB NOT NULL,
                 responder BLOB NOT NULL, chat BLOB NOT NULL, answer INTEGER NOT NULL,
                 reply BLOB NOT NULL, at_ms INTEGER NOT NULL,
                 PRIMARY KEY (author, id, responder));
             CREATE INDEX location_replies_reply ON location_replies (responder, reply);
             PRAGMA user_version = 15;",
        ))?;
        db(tx.commit())
    }

    /// Live locations: where each share is now, how far its updates have got and when
    /// it ends (this device's clock).
    fn migrate_14(&mut self) -> Result<()> {
        let tx = db(self.db.transaction())?;
        db(tx.execute_batch(
            "CREATE TABLE live_locations (author BLOB NOT NULL, id BLOB NOT NULL, chat BLOB NOT NULL,
                 lat_e7 INTEGER NOT NULL, lon_e7 INTEGER NOT NULL, accuracy_m INTEGER NOT NULL,
                 counter INTEGER NOT NULL, ends_ms INTEGER NOT NULL, updated_ms INTEGER NOT NULL,
                 PRIMARY KEY (author, id));
             CREATE INDEX live_locations_chat ON live_locations (chat, ends_ms);
             PRAGMA user_version = 14;",
        ))?;
        db(tx.commit())
    }

    /// Who a security line is about (a timer change's setter); empty for the older
    /// kinds.
    fn migrate_13(&mut self) -> Result<()> {
        let tx = db(self.db.transaction())?;
        db(tx.execute_batch(
            "ALTER TABLE chat_notices ADD COLUMN who BLOB NOT NULL DEFAULT X'';
             PRAGMA user_version = 13;",
        ))?;
        db(tx.commit())
    }

    /// Keeps an installed pack (its key, its manifest's encoding and every asset); installing
    /// it again replaces it.
    pub fn put_pack(
        &mut self,
        id: &[u8; 16],
        key: &[u8; 32],
        manifest: &[u8],
        items: &[(u32, Vec<u8>)],
    ) -> Result<()> {
        let tx = db(self.db.transaction())?;
        let position: i64 = db(tx.query_row(
            "SELECT COALESCE(MAX(position), 0) + 1 FROM packs",
            [],
            |r| r.get(0),
        ))?;
        db(tx.execute("DELETE FROM pack_items WHERE id = ?1", [&id[..]]))?;
        db(tx.execute(
            "INSERT INTO packs (id, key, manifest, position) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET key = ?2, manifest = ?3",
            params![&id[..], &key[..], manifest, position],
        ))?;
        for (object, bytes) in items {
            db(tx.execute(
                "INSERT INTO pack_items (id, object, bytes) VALUES (?1, ?2, ?3)",
                params![&id[..], i64::from(*object), bytes],
            ))?;
        }
        db(tx.commit())
    }

    /// Installed packs in their order: (id, key, manifest encoding).
    pub fn packs(&self) -> Result<Vec<StoredPack>> {
        let mut st = db(self
            .db
            .prepare("SELECT id, key, manifest FROM packs ORDER BY position"))?;
        let rows = db(st.query_map([], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        }))?;
        let mut out = Vec::new();
        for row in rows {
            let (id, key, manifest) = db(row)?;
            if let (Ok(id), Ok(key)) = (<[u8; 16]>::try_from(id), <[u8; 32]>::try_from(key)) {
                out.push((id, Zeroizing::new(key), manifest));
            }
        }
        Ok(out)
    }

    /// One asset of an installed pack.
    pub fn pack_item(&self, id: &[u8; 16], object: u32) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let b: Option<Vec<u8>> = db(self
            .db
            .query_row(
                "SELECT bytes FROM pack_items WHERE id = ?1 AND object = ?2",
                params![&id[..], i64::from(object)],
                |r| r.get(0),
            )
            .optional())?;
        Ok(b.map(Zeroizing::new))
    }

    /// Removes an installed pack and its assets.
    pub fn remove_pack(&self, id: &[u8; 16]) -> Result<()> {
        db(self
            .db
            .execute("DELETE FROM pack_items WHERE id = ?1", [&id[..]]))?;
        db(self
            .db
            .execute("DELETE FROM packs WHERE id = ?1", [&id[..]]))
        .map(|_| ())
    }

    /// Moves an installed pack one place up or down.
    pub fn move_pack(&mut self, id: &[u8; 16], up: bool) -> Result<()> {
        let order: Vec<Vec<u8>> = {
            let mut st = db(self.db.prepare("SELECT id FROM packs ORDER BY position"))?;
            let rows = db(st.query_map([], |r| r.get::<_, Vec<u8>>(0)))?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(|_| Error::Storage)?
        };
        let Some(i) = order.iter().position(|x| x.as_slice() == id.as_slice()) else {
            return Ok(());
        };
        let j = if up {
            i.checked_sub(1)
        } else {
            Some(i + 1).filter(|j| *j < order.len())
        };
        let Some(j) = j else { return Ok(()) };
        let mut order = order;
        order.swap(i, j);
        let tx = db(self.db.transaction())?;
        for (n, x) in order.iter().enumerate() {
            db(tx.execute(
                "UPDATE packs SET position = ?2 WHERE id = ?1",
                params![x, i64::try_from(n).unwrap_or(i64::MAX)],
            ))?;
        }
        db(tx.commit())
    }

    /// A chat's disappearing timer in seconds (0: off).
    pub fn timer(&self, chat: &[u8; 16]) -> Result<u32> {
        let t: Option<i64> = db(self
            .db
            .query_row(
                "SELECT timer_s FROM chat_timers WHERE chat = ?1",
                [&chat[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(t.and_then(|t| u32::try_from(t).ok()).unwrap_or(0))
    }

    /// Sets a chat's disappearing timer.
    pub fn set_timer(&self, chat: &[u8; 16], secs: u32) -> Result<()> {
        db(self.db.execute(
            "INSERT INTO chat_timers (chat, timer_s) VALUES (?1, ?2)
             ON CONFLICT (chat) DO UPDATE SET timer_s = ?2",
            params![&chat[..], i64::from(secs)],
        ))
        .map(|_| ())
    }

    /// Deletes every message whose time is up (with its files, reactions, votes and pins).
    /// Answers them: (chat, author, id).
    pub fn purge_expired(&mut self, now_ms: u64) -> Result<Vec<ChatMessage>> {
        db(self
            .db
            .execute("DELETE FROM stories WHERE expires<=?1", [sql_ms(now_ms)]))?;
        db(self
            .db
            .execute("DELETE FROM my_stories WHERE expires<=?1", [sql_ms(now_ms)]))?;
        db(self.db.execute(
            "DELETE FROM story_removed WHERE expires<=?1",
            [sql_ms(now_ms)],
        ))?;
        self.prune_early_receipts(now_ms)?;
        let gone: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = {
            let mut st = db(self.db.prepare(
                "SELECT chat, author, id FROM messages WHERE expires_ms > 0 AND expires_ms <= ?1",
            ))?;
            let rows =
                db(st.query_map([sql_ms(now_ms)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))))?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(|_| Error::Storage)?
        };
        let tx = db(self.db.transaction())?;
        let mut out = Vec::with_capacity(gone.len());
        let mut chats = std::collections::BTreeSet::new();
        for (chat, author, id) in gone {
            chats.insert(chat.clone());
            for table in [
                "receipts",
                "audiences",
                "rsvps",
                "files",
                "reactions",
                "poll_votes",
                "poll_closes",
                "franks",
                "live_locations",
                "location_replies",
            ] {
                db(tx.execute(
                    &format!("DELETE FROM {table} WHERE author = ?1 AND id = ?2"),
                    params![author, id],
                ))?;
            }
            db(tx.execute(
                "DELETE FROM location_replies WHERE responder = ?1 AND reply = ?2",
                params![author, id],
            ))?;
            db(tx.execute(
                "DELETE FROM pins WHERE author = ?1 AND id = ?2",
                params![author, id],
            ))?;
            Self::cancel_unsent(&tx, &author, &id)?;
            db(tx.execute(
                "DELETE FROM messages WHERE author = ?1 AND id = ?2",
                params![author, id],
            ))?;
            if let (Ok(c), Ok(a), Ok(i)) = (
                <[u8; 16]>::try_from(chat.as_slice()),
                <[u8; 16]>::try_from(author.as_slice()),
                <[u8; 16]>::try_from(id.as_slice()),
            ) {
                out.push((c, a, i));
            }
        }
        for chat in chats {
            Self::refresh_preview(&tx, &chat)?;
        }
        db(tx.commit())?;
        Ok(out)
    }

    /// Pins a message in a chat until `until_ms`, or unpins it (`until_ms` 0).
    pub fn set_pin(
        &self,
        chat: &[u8; 16],
        author: &[u8; 16],
        id: &[u8; 16],
        until_ms: u64,
    ) -> Result<()> {
        if until_ms == 0 {
            db(self.db.execute(
                "DELETE FROM pins WHERE chat = ?1 AND author = ?2 AND id = ?3",
                params![&chat[..], &author[..], &id[..]],
            ))?;
        } else {
            db(self.db.execute(
                "INSERT INTO pins (chat, author, id, until_ms) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (chat, author, id) DO UPDATE SET until_ms = ?4",
                params![&chat[..], &author[..], &id[..], sql_ms(until_ms)],
            ))?;
        }
        Ok(())
    }

    /// A chat's pinned messages still pinned at `now_ms`: (author, id, until).
    pub fn pins(&self, chat: &[u8; 16], now_ms: u64) -> Result<Vec<PinRow>> {
        let mut st = db(self.db.prepare(
            "SELECT author, id, until_ms FROM pins WHERE chat = ?1 AND until_ms > ?2 ORDER BY until_ms",
        ))?;
        let rows = db(st.query_map(params![&chat[..], sql_ms(now_ms)], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
            ))
        }))?;
        let mut out = Vec::new();
        for row in rows {
            let (a, i, u) = db(row)?;
            if let (Ok(a), Ok(i)) = (<[u8; 16]>::try_from(a), <[u8; 16]>::try_from(i)) {
                out.push((a, i, u64::try_from(u).unwrap_or(0)));
            }
        }
        Ok(out)
    }

    /// Records a vote if it is the voter's newest (higher counter). Answers whether it counted.
    pub fn put_vote(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        voter: &[u8; 16],
        counter: u64,
        options: &[u32],
    ) -> Result<bool> {
        let opts: Vec<u8> = options.iter().flat_map(|o| o.to_be_bytes()).collect();
        let n = db(self.db.execute(
            "INSERT INTO poll_votes (author, id, voter, counter, options) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (author, id, voter) DO UPDATE SET counter = ?4, options = ?5 WHERE counter < ?4",
            params![&author[..], &id[..], &voter[..], sql_ms(counter), opts],
        ))?;
        Ok(n > 0)
    }

    /// A poll's votes: (voter, counter, options).
    pub fn votes(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<Vec<VoteRow>> {
        let mut st = db(self.db.prepare(
            "SELECT voter, counter, options FROM poll_votes WHERE author = ?1 AND id = ?2 ORDER BY voter",
        ))?;
        let rows = db(st.query_map(params![&author[..], &id[..]], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        }))?;
        let mut out = Vec::new();
        for row in rows {
            let (v, c, o) = db(row)?;
            if let Ok(v) = <[u8; 16]>::try_from(v) {
                let opts = o
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| u32::from_be_bytes(*b))
                    .collect();
                out.push((v, u64::try_from(c).unwrap_or(0), opts));
            }
        }
        Ok(out)
    }

    /// Closes a poll with the votes that count: (voter, counter) heads. Answers false if it was
    /// already closed.
    pub fn close_poll(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        heads: &[([u8; 16], u64)],
    ) -> Result<bool> {
        let mut b = Vec::with_capacity(heads.len() * 24);
        for (v, c) in heads {
            b.extend_from_slice(v);
            b.extend_from_slice(&c.to_be_bytes());
        }
        let n = db(self.db.execute(
            "INSERT OR IGNORE INTO poll_closes (author, id, heads) VALUES (?1, ?2, ?3)",
            params![&author[..], &id[..], b],
        ))?;
        Ok(n > 0)
    }

    /// A closed poll's heads (voter, counter); `None` while open.
    pub fn poll_heads(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<Option<Vec<VoteHead>>> {
        let b: Option<Vec<u8>> = db(self
            .db
            .query_row(
                "SELECT heads FROM poll_closes WHERE author = ?1 AND id = ?2",
                params![&author[..], &id[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(b.map(|b| {
            b.as_chunks::<24>()
                .0
                .iter()
                .filter_map(|c| {
                    let (v, n) = c.split_first_chunk::<16>()?;
                    Some((*v, u64::from_be_bytes(n.try_into().ok()?)))
                })
                .collect()
        }))
    }

    /// Keeps a call link this device made.
    pub fn put_call_link(&self, link: &StoredCallLink) -> Result<()> {
        db(self.db.execute(
            "INSERT OR REPLACE INTO call_links (root, admin, name, video, lobby, expires_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                &link.root[..],
                &link.admin[..],
                link.name,
                i64::from(link.video),
                i64::from(link.lobby),
                sql_ms(link.expires_ms)
            ],
        ))
        .map(|_| ())
    }

    /// The call links this device made, newest last; expired ones are forgotten.
    pub fn call_links(&self, now_ms: u64) -> Result<Vec<StoredCallLink>> {
        db(self.db.execute(
            "DELETE FROM call_links WHERE expires_ms <= ?1",
            params![sql_ms(now_ms)],
        ))?;
        let mut st = db(self.db.prepare(
            "SELECT root, admin, name, video, lobby, expires_ms FROM call_links ORDER BY rowid",
        ))?;
        let rows = db(st.query_map([], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
            ))
        }))?;
        let mut out = Vec::new();
        for row in rows {
            let (root, admin, name, video, lobby, expires) = db(row)?;
            let (Ok(root), Ok(admin)) = (<[u8; 32]>::try_from(root), <[u8; 32]>::try_from(admin))
            else {
                continue;
            };
            out.push(StoredCallLink {
                root: Zeroizing::new(root),
                admin: Zeroizing::new(admin),
                name,
                video: video != 0,
                lobby: lobby != 0,
                expires_ms: u64::try_from(expires).unwrap_or(0),
            });
        }
        Ok(out)
    }

    /// Forgets a call link (revoked).
    pub fn delete_call_link(&self, root: &[u8; 32]) -> Result<()> {
        db(self
            .db
            .execute("DELETE FROM call_links WHERE root = ?1", params![&root[..]]))
        .map(|_| ())
    }

    /// Blocks or unblocks an account here (the server is told by the messenger).
    pub fn set_blocked(&self, account: &[u8; 16], blocked: bool) -> Result<()> {
        let tx = db(self.db.unchecked_transaction())?;
        db(tx.execute(
            "INSERT INTO accounts (account, identity_key, blocked) VALUES (?1, x'', ?2)
             ON CONFLICT (account) DO UPDATE SET blocked = ?2",
            params![&account[..], i64::from(blocked)],
        ))?;
        if blocked {
            // A retry would share the newly rotated profile key. Keep the local
            // message as failed, but never resume it automatically after unblock.
            db(tx.execute(
                "UPDATE messages SET status=?2 WHERE chat=?1 AND status=?3 AND id IN (
                    SELECT message FROM outbox WHERE chat=?1
                    UNION SELECT message FROM pending_media WHERE chat=?1 AND is_group=0)",
                params![account, Status::Failed.as_i64(), Status::Sending.as_i64()],
            ))?;
            db(tx.execute("DELETE FROM outbox WHERE chat=?1", [account]))?;
            db(tx.execute(
                "DELETE FROM pending_media WHERE chat=?1 AND is_group=0",
                [account],
            ))?;
        }
        db(tx.commit())
    }

    /// Marks `account` as accepted: this account wrote to it, accepted its message request, or
    /// another of this account's devices did (PROTOCOL §5.10). Its messages are no longer a
    /// request.
    pub fn set_accepted(&self, account: &[u8; 16]) -> Result<()> {
        db(self.db.execute(
            "INSERT INTO accounts (account, identity_key, accepted) VALUES (?1, x'', 1)
             ON CONFLICT (account) DO UPDATE SET accepted = 1",
            [&account[..]],
        ))
        .map(|_| ())
    }

    /// Whether this account accepted talking with `account` (see [`Self::set_accepted`]).
    pub fn is_accepted(&self, account: &[u8; 16]) -> Result<bool> {
        let v: Option<i64> = db(self
            .db
            .query_row(
                "SELECT accepted FROM accounts WHERE account = ?1",
                [&account[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(v == Some(1))
    }

    /// Deletes a chat from this device: its messages with their files, reactions, receipts,
    /// report proofs, pins, polls and timer, and anything of it still waiting to be sent. The
    /// other people in it are not told; a new message starts it again.
    pub fn delete_chat(&mut self, chat: &[u8; 16]) -> Result<()> {
        db(self
            .db
            .execute("DELETE FROM stories WHERE author=?1", [chat]))?;
        self.empty_chat(chat, false)
    }

    /// Clears a chat on this device: everything [`Self::delete_chat`] removes, but the chat
    /// stays in the list, empty.
    pub fn clear_chat(&mut self, chat: &[u8; 16]) -> Result<()> {
        self.empty_chat(chat, true)
    }

    fn empty_chat(&mut self, chat: &[u8; 16], keep: bool) -> Result<()> {
        let tx = db(self.db.transaction())?;
        for table in [
            "files",
            "reactions",
            "receipts",
            "audiences",
            "franks",
            "poll_votes",
            "poll_closes",
            "rsvps",
            "live_locations",
            "location_replies",
        ] {
            db(tx.execute(
                &format!(
                    "DELETE FROM {table} WHERE (author, id) IN (SELECT author, id FROM messages WHERE chat = ?1)"
                ),
                [&chat[..]],
            ))?;
        }
        db(tx.execute("DELETE FROM location_replies WHERE chat = ?1", [&chat[..]]))?;
        Self::cancel_private(&tx, chat, None)?;
        for table in [
            "messages",
            "pins",
            "outbox",
            "pending_media",
            "chat_notices",
            "early_receipts",
        ] {
            db(tx.execute(&format!("DELETE FROM {table} WHERE chat = ?1"), [&chat[..]]))?;
        }
        if keep {
            db(tx.execute(
                "UPDATE chats SET preview = '', unread = 0 WHERE id = ?1",
                [&chat[..]],
            ))?;
        } else {
            db(tx.execute("DELETE FROM chat_timers WHERE chat = ?1", [&chat[..]]))?;
            db(tx.execute("DELETE FROM chats WHERE id = ?1", [&chat[..]]))?;
        }
        db(tx.commit())
    }

    /// Deletes a message here (delete for everyone, disappearing, or delete for me) with what is
    /// kept of it (files, reactions, receipts, its report proof, poll votes, a pin), and from the
    /// outbox if still waiting.
    pub fn delete_message(&mut self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        let tx = db(self.db.transaction())?;
        let chat: Option<Vec<u8>> = db(tx
            .query_row(
                "SELECT chat FROM messages WHERE author = ?1 AND id = ?2",
                params![&author[..], &id[..]],
                |r| r.get(0),
            )
            .optional())?;
        Self::cancel_unsent(&tx, author, id)?;
        for table in [
            "files",
            "reactions",
            "receipts",
            "audiences",
            "franks",
            "poll_votes",
            "poll_closes",
            "rsvps",
            "pins",
            "live_locations",
            "location_replies",
            "messages",
        ] {
            db(tx.execute(
                &format!("DELETE FROM {table} WHERE author = ?1 AND id = ?2"),
                params![&author[..], &id[..]],
            ))?;
        }
        // An answer deleted for everyone answers nothing any more.
        db(tx.execute(
            "DELETE FROM location_replies WHERE responder = ?1 AND reply = ?2",
            params![&author[..], &id[..]],
        ))?;
        if let Some(chat) = chat {
            Self::refresh_preview(&tx, &chat)?;
        }
        db(tx.commit())
    }

    fn refresh_preview(tx: &Connection, chat: &[u8]) -> Result<()> {
        db(tx.execute(
            "UPDATE chats SET preview = COALESCE((SELECT text FROM messages WHERE chat = ?1
                 ORDER BY sent_ms DESC, rowid DESC LIMIT 1), '') WHERE id = ?1",
            [chat],
        ))?;
        Ok(())
    }

    fn cancel_unsent(tx: &rusqlite::Transaction<'_>, author: &[u8], id: &[u8]) -> Result<()> {
        // A received message with a matching ID must never cancel a local send.
        let Some(chat) = db(tx
            .query_row(
                "SELECT chat FROM messages WHERE author=?1 AND id=?2 AND status IN (0,-1)",
                params![author, id],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional())?
        else {
            return Ok(());
        };
        Self::cancel_private(tx, &chat, Some(id))?;
        for table in ["outbox", "pending_media"] {
            db(tx.execute(
                &format!("DELETE FROM {table} WHERE message = ?1 AND chat = ?2"),
                params![id, chat],
            ))?;
        }
        Ok(())
    }

    // Keep an outstanding signed-slot digest for a lost acknowledgement.
    // The local client cannot open its own echo. Forget all retry material.
    fn cancel_private(
        tx: &rusqlite::Transaction<'_>,
        chat: &[u8],
        id: Option<&[u8]>,
    ) -> Result<()> {
        if db(tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='pg1_pending')",
            [],
            |r| r.get::<_, bool>(0),
        ))? {
            db(tx.execute(
                "DELETE FROM pg1_pending WHERE g=?1 AND (?2 IS NULL OR id=?2) AND echo IS NULL",
                params![chat, id],
            ))?;
            db(tx.execute(
                "UPDATE pg1_pending SET body=NULL, wire=NULL, audience=zeroblob(0)
                 WHERE g=?1 AND (?2 IS NULL OR id=?2)",
                params![chat, id],
            ))?;
        }
        Ok(())
    }

    pub(crate) fn message_expired(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        now: u64,
    ) -> Result<bool> {
        db(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE author=?1 AND id=?2 AND expires_ms>0 AND expires_ms<=?3)",
            params![author,id,sql_ms(now)], |row|row.get(0),
        ))
    }

    /// Whether this account blocked `account`.
    pub fn is_blocked(&self, account: &[u8; 16]) -> Result<bool> {
        let v: Option<i64> = db(self
            .db
            .query_row(
                "SELECT blocked FROM accounts WHERE account = ?1",
                [&account[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(v == Some(1))
    }

    /// Deleting a conversation does not remove its account's block.
    pub fn blocked_accounts(&self) -> Result<Vec<[u8; 16]>> {
        let mut st = db(self
            .db
            .prepare("SELECT account FROM accounts WHERE blocked = 1 ORDER BY rowid"))?;
        let rows = db(st.query_map([], |r| r.get::<_, Vec<u8>>(0)))?;
        rows.map(|r| arr16(&db(r)?)).collect()
    }

    /// Contacts this account shares its profile key with: accounts whose profile key it holds,
    /// not blocked. A stranger's request brings their key too: until it is accepted they are
    /// no contact, and get neither the key nor any sign of life.
    pub fn contacts(&self) -> Result<Vec<[u8; 16]>> {
        let mut st = db(self.db.prepare(
            "SELECT account FROM accounts
             WHERE profile_key IS NOT NULL AND blocked = 0 AND accepted = 1",
        ))?;
        let rows = db(st.query_map([], |r| r.get::<_, Vec<u8>>(0)))?;
        rows.map(|r| arr16(&db(r)?)).collect()
    }

    /// Keeps what reporting a received message needs.
    pub fn put_frank(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        stamp: &Stamp,
        franking_key: &[u8; 32],
        content: &[u8],
    ) -> Result<()> {
        db(self.db.execute(
            "INSERT OR IGNORE INTO franks (author, id, stamp, franking_key, content) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                &author[..],
                &id[..],
                &stamp.to_bytes()[..],
                &franking_key[..],
                content
            ],
        ))
        .map(|_| ())
    }

    /// The proofs kept of `author`'s messages, oldest first.
    pub fn proofs(&self, author: &[u8; 16]) -> Result<Vec<Proof>> {
        let mut st = db(self.db.prepare(
            "SELECT id, stamp, franking_key, content FROM franks WHERE author = ?1 ORDER BY rowid",
        ))?;
        let rows = db(st.query_map([&author[..]], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, Vec<u8>>(3)?,
            ))
        }))?;
        rows.map(|r| {
            let (id, stamp, franking_key, content) = db(r)?;
            Ok(Proof {
                id: arr16(&id)?,
                stamp: Stamp::from_bytes(stamp.as_slice().try_into().map_err(|_| Error::Storage)?),
                franking_key,
                content,
            })
        })
        .collect()
    }

    /// Records `reactor`'s reaction to a message (empty `emoji`: removed), if `counter` is newer
    /// than the one held. Answers whether it changed.
    pub fn react(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        reactor: &[u8; 16],
        emoji: &str,
        counter: u64,
    ) -> Result<bool> {
        self.react_with(author, id, reactor, emoji, counter, None)
    }

    /// [`Self::react`] with an emoticon: `emoji` is its shortcode and `picture` its
    /// encoded pointer and plaintext SHA-256 (`None`: a plain emoji).
    pub fn react_with(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        reactor: &[u8; 16],
        emoji: &str,
        counter: u64,
        picture: Option<(&[u8], &[u8; 32])>,
    ) -> Result<bool> {
        let (pointer, sha) = picture.map_or((None, None), |(p, s)| (Some(p), Some(&s[..])));
        let n = db(self.db.execute(
            "INSERT INTO reactions (author, id, reactor, emoji, counter, picture, picture_sha, seq)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7,
                       (SELECT COALESCE(MAX(seq), 0) + 1 FROM reactions))
             ON CONFLICT (author, id, reactor) DO UPDATE SET emoji = ?4, counter = ?5,
               picture = ?6, picture_sha = ?7, seq = excluded.seq WHERE counter < ?5",
            params![
                &author[..],
                &id[..],
                &reactor[..],
                emoji,
                sql_ms(counter),
                pointer,
                sha
            ],
        ))?;
        Ok(n > 0)
    }

    /// A message's reactions: (reactor, emoji, an emoticon's picture hash), removed ones left
    /// out, in the order they arrived here (a changed reaction counts as new).
    pub fn reactions(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<Vec<ReactionRow>> {
        let mut st = db(self.db.prepare(
            "SELECT reactor, emoji, picture_sha FROM reactions
             WHERE author = ?1 AND id = ?2 AND emoji != '' ORDER BY seq, rowid",
        ))?;
        let rows = db(st.query_map(params![&author[..], &id[..]], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<Vec<u8>>>(2)?,
            ))
        }))?;
        rows.map(|r| {
            let (a, e, sha) = db(r)?;
            Ok((
                arr16(&a)?,
                e,
                sha.and_then(|s| <[u8; 32]>::try_from(s.as_slice()).ok()),
            ))
        })
        .collect()
    }

    /// An emoticon reaction's picture as kept here, or the pointer to fetch it from.
    pub fn reaction_picture(&self, sha: &[u8; 32]) -> Result<Option<ReactionPicture>> {
        if let Some(bytes) = db(self
            .db
            .query_row(
                "SELECT bytes FROM reaction_art WHERE sha = ?1",
                [&sha[..]],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional())?
        {
            return Ok(Some(ReactionPicture::Here(bytes)));
        }
        Ok(db(self
            .db
            .query_row(
                "SELECT picture FROM reactions WHERE picture_sha = ?1 AND picture IS NOT NULL
                 ORDER BY counter DESC LIMIT 1",
                [&sha[..]],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional())?
        .map(ReactionPicture::Fetch))
    }

    /// Keeps an emoticon reaction's picture, checked by the caller against its hash.
    pub fn keep_reaction_picture(&self, sha: &[u8; 32], bytes: &[u8]) -> Result<()> {
        db(self.db.execute(
            "INSERT INTO reaction_art (sha, bytes) VALUES (?1, ?2) ON CONFLICT (sha) DO NOTHING",
            params![&sha[..], bytes],
        ))
        .map(|_| ())
    }

    /// Keeps `responder`'s answer to event `id` (by `author`) when its counter is newer than
    /// the one kept; whether it changed.
    pub fn rsvp(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        responder: &[u8; 16],
        answer: i32,
        counter: u64,
    ) -> Result<bool> {
        let n = db(self.db.execute(
            "INSERT INTO rsvps (author, id, responder, answer, counter) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (author, id, responder) DO UPDATE SET answer = ?4, counter = ?5 WHERE counter < ?5",
            params![&author[..], &id[..], &responder[..], answer, sql_ms(counter)],
        ))?;
        Ok(n > 0)
    }

    /// An event's answers: (responder, answer).
    pub fn rsvps(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<Vec<([u8; 16], i32)>> {
        let mut st = db(self
            .db
            .prepare("SELECT responder, answer FROM rsvps WHERE author = ?1 AND id = ?2"))?;
        let rows = db(st.query_map(params![&author[..], &id[..]], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i32>(1)?))
        }))?;
        rows.map(|r| {
            let (a, x) = db(r)?;
            Ok((arr16(&a)?, x))
        })
        .collect()
    }

    /// Keeps a security line for `chat`: `kind` and `count` as the session reads them.
    /// The newest 100 of a chat are kept.
    pub fn add_chat_notice(&self, chat: &[u8; 16], at_ms: u64, kind: u8, count: u32) -> Result<()> {
        self.add_chat_notice_by(chat, at_ms, kind, count, &[])
    }

    /// [`Store::add_chat_notice`] naming who it is about (an account, 16 bytes).
    pub fn add_chat_notice_by(
        &self,
        chat: &[u8; 16],
        at_ms: u64,
        kind: u8,
        count: u32,
        who: &[u8],
    ) -> Result<()> {
        let at = i64::try_from(at_ms).unwrap_or(i64::MAX);
        db(self.db.execute(
            "INSERT INTO chat_notices (chat, at_ms, kind, count, who) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![&chat[..], at, kind, count, who],
        ))?;
        db(self.db.execute(
            "DELETE FROM chat_notices WHERE chat = ?1 AND rowid NOT IN
               (SELECT rowid FROM chat_notices WHERE chat = ?1 ORDER BY at_ms DESC LIMIT 100)",
            [&chat[..]],
        ))?;
        Ok(())
    }

    /// Takes back the line of `kind` placed in `chat` at `at_ms`.
    pub fn remove_chat_notice(&self, chat: &[u8; 16], at_ms: u64, kind: u8) -> Result<()> {
        db(self.db.execute(
            "DELETE FROM chat_notices WHERE chat = ?1 AND at_ms = ?2 AND kind = ?3",
            params![&chat[..], i64::try_from(at_ms).unwrap_or(i64::MAX), kind],
        ))?;
        Ok(())
    }

    /// `chat`'s security lines since `since_ms`, oldest first: (`at_ms`, kind, count, who).
    pub fn chat_notices(&self, chat: &[u8; 16], since_ms: u64) -> Result<Vec<ChatNoticeRow>> {
        let since = i64::try_from(since_ms).unwrap_or(i64::MAX);
        let mut st = db(self.db.prepare(
            "SELECT at_ms, kind, count, who FROM chat_notices WHERE chat = ?1 AND at_ms >= ?2
             ORDER BY at_ms",
        ))?;
        let rows = db(st.query_map(params![&chat[..], since], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, u8>(1)?,
                r.get::<_, u32>(2)?,
                r.get::<_, Vec<u8>>(3)?,
            ))
        }))?;
        rows.map(|r| {
            let (at, kind, count, who) = db(r)?;
            Ok((u64::try_from(at).unwrap_or(0), kind, count, who))
        })
        .collect()
    }

    /// Deletes a message's content for everyone: the row stays as "deleted", with no text, no
    /// content, no files and no reactions.
    pub fn mark_deleted(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        // The words go; that they wrote stays provable, so unsending doesn't escape a report.
        db(self.db.execute(
            "UPDATE franks SET franking_key = x'', content = x'' WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..]],
        ))?;
        db(self.db.execute(
            "DELETE FROM files WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..]],
        ))?;
        db(self.db.execute(
            "DELETE FROM reactions WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..]],
        ))?;
        db(self.db.execute(
            "DELETE FROM rsvps WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..]],
        ))?;
        db(self.db.execute(
            "UPDATE messages SET text = '', content = x'', edit_revision = 0 WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..]],
        ))
        .map(|_| ())
    }

    /// Every file kept here: (chat, author, id, index, bytes, stored at, the message's content).
    pub fn file_index(&self) -> Result<Vec<KeptFile>> {
        let mut st = db(self.db.prepare(
            "SELECT m.chat, f.author, f.id, f.idx, length(f.bytes), m.stored_ms, m.content
             FROM files f JOIN messages m ON m.author = f.author AND m.id = f.id",
        ))?;
        let rows = db(st.query_map([], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Vec<u8>>(6)?,
            ))
        }))?;
        let mut out = Vec::new();
        for row in rows {
            let (c, a, i, idx, len, at, content) = db(row)?;
            if let (Ok(c), Ok(a), Ok(i)) = (
                <[u8; 16]>::try_from(c),
                <[u8; 16]>::try_from(a),
                <[u8; 16]>::try_from(i),
            ) {
                out.push(KeptFile {
                    chat: c,
                    author: a,
                    id: i,
                    idx: u32::try_from(idx).unwrap_or(0),
                    bytes: u64::try_from(len).unwrap_or(0),
                    stored_ms: u64::try_from(at).unwrap_or(0),
                    content,
                });
            }
        }
        Ok(out)
    }

    /// Deletes a message's kept files (a view-once message after it was shown).
    pub fn drop_files(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        db(self.db.execute(
            "DELETE FROM files WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..]],
        ))
        .map(|_| ())
    }

    /// Deletes one kept file (Manage storage): the message stays, and the file can be
    /// downloaded again while the server keeps it. Answers how many bytes it freed.
    pub fn drop_file(&self, author: &[u8; 16], id: &[u8; 16], idx: u32) -> Result<u64> {
        let len: Option<i64> = db(self
            .db
            .query_row(
                "SELECT length(bytes) FROM files WHERE author = ?1 AND id = ?2 AND idx = ?3",
                params![&author[..], &id[..], i64::from(idx)],
                |r| r.get(0),
            )
            .optional())?;
        db(self.db.execute(
            "DELETE FROM files WHERE author = ?1 AND id = ?2 AND idx = ?3",
            params![&author[..], &id[..], i64::from(idx)],
        ))?;
        Ok(len.and_then(|l| u64::try_from(l).ok()).unwrap_or(0))
    }

    /// Records that a view-once message was opened (or is the sender's own).
    pub fn mark_viewed(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<()> {
        let key = viewed_key(author, id);
        self.put_secret(&key, &[1])
    }

    /// Whether a view-once message was opened here.
    pub fn viewed(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<bool> {
        let key = viewed_key(author, id);
        Ok(self.secret(&key)?.is_some())
    }

    /// Keeps an attachment's plaintext (a message's `idx`-th file).
    pub fn put_file(&self, author: &[u8; 16], id: &[u8; 16], idx: u32, bytes: &[u8]) -> Result<()> {
        db(self.db.execute(
            "INSERT OR REPLACE INTO files (author, id, idx, bytes) VALUES (?1, ?2, ?3, ?4)",
            params![&author[..], &id[..], i64::from(idx), bytes],
        ))
        .map(|_| ())
    }

    /// The kept map tiles among `keys` fetched since `fresh_from_ms`, each marked used at
    /// `now_ms`: `None` for one not kept (or too old), else whether the server has it and its
    /// body as the server sent it. Empty or missing tiles can also mean coverage
    /// has yet to be loaded. Recheck those after an hour on the next disk read.
    pub fn map_tiles(
        &self,
        keys: &[MapTileKey],
        fresh_from_ms: u64,
        now_ms: u64,
    ) -> Result<Vec<Option<MapTileRow>>> {
        let mut read = db(self.db.prepare_cached(
            "SELECT known, body FROM map_tiles WHERE z = ?1 AND x = ?2 AND y = ?3 AND fetched_ms >= ?4
             AND (fetched_ms >= ?5 OR (known = 1 AND length(body) > 0))",
        ))?;
        let mut used = db(self.db.prepare_cached(
            "UPDATE map_tiles SET used_ms = ?4 WHERE z = ?1 AND x = ?2 AND y = ?3",
        ))?;
        let fresh = sql_ms(fresh_from_ms);
        let empty_fresh = sql_ms(now_ms.saturating_sub(3_600_000));
        let mut out = Vec::with_capacity(keys.len());
        for &(z, x, y) in keys {
            let row = db(read
                .query_row(params![z, x, y, fresh, empty_fresh], |r| {
                    Ok(MapTileRow {
                        known: r.get::<_, bool>(0)?,
                        body: r.get(1)?,
                    })
                })
                .optional())?;
            if row.is_some() {
                db(used.execute(params![z, x, y, sql_ms(now_ms)]))?;
            }
            out.push(row);
        }
        Ok(out)
    }

    /// Keeps fetched map tiles, then forgets the least recently used past `cap_bytes` (down to
    /// three quarters of it, so it isn't trimmed at every fetch).
    pub fn put_map_tiles(
        &mut self,
        tiles: &[(MapTileKey, MapTileRow)],
        now_ms: u64,
        cap_bytes: u64,
    ) -> Result<()> {
        let tx = db(self.db.transaction())?;
        {
            let mut put = db(tx.prepare_cached(
                "INSERT OR REPLACE INTO map_tiles (z, x, y, known, body, fetched_ms, used_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            ))?;
            for ((z, x, y), t) in tiles {
                db(put.execute(params![z, x, y, t.known, &t.body, sql_ms(now_ms)]))?;
            }
            let total: i64 = db(tx.query_row(
                // 64 bytes a row for its key and times, so empty tiles count too.
                "SELECT COALESCE(SUM(LENGTH(body) + 64), 0) FROM map_tiles",
                [],
                |r| r.get(0),
            ))?;
            let total = u64::try_from(total).unwrap_or(0);
            if total > cap_bytes {
                let mut drop = total - cap_bytes / 4 * 3;
                let old: Vec<(i64, i64, i64, i64)> = {
                    let mut q = db(tx.prepare(
                        "SELECT z, x, y, LENGTH(body) + 64 FROM map_tiles ORDER BY used_ms",
                    ))?;
                    let rows =
                        db(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))))?;
                    rows.collect::<std::result::Result<_, _>>()
                        .map_err(|_| Error::Storage)?
                };
                let mut gone = db(
                    tx.prepare_cached("DELETE FROM map_tiles WHERE z = ?1 AND x = ?2 AND y = ?3")
                )?;
                for (z, x, y, size) in old {
                    if drop == 0 {
                        break;
                    }
                    db(gone.execute(params![z, x, y]))?;
                    drop = drop.saturating_sub(u64::try_from(size).unwrap_or(0));
                }
            }
        }
        db(tx.commit())
    }

    /// An attachment's plaintext, if this device has it.
    pub fn file(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        idx: u32,
    ) -> Result<Option<Zeroizing<Vec<u8>>>> {
        db(self
            .db
            .query_row(
                "SELECT bytes FROM files WHERE author = ?1 AND id = ?2 AND idx = ?3",
                params![&author[..], &id[..], i64::from(idx)],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional())
        .map(|v| v.map(Zeroizing::new))
    }

    /// How many of a message's files this device has.
    pub fn files_kept(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<u32> {
        db(self.db.query_row(
            "SELECT COUNT(*) FROM files WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..]],
            |r| r.get::<_, u32>(0),
        ))
    }

    /// The connection (for `crate::backup`).
    pub(crate) fn db_ref(&self) -> &Connection {
        &self.db
    }

    fn put_meta(&self, key: &str, value: &[u8]) -> Result<()> {
        db(self.db.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2",
            params![key, value],
        ))
        .map(|_| ())
    }

    fn meta(&self, key: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        db(self
            .db
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional())
        .map(|v| v.map(Zeroizing::new))
    }

    // Delayed sent transcripts keep only references and the franking key. A restart
    // must not create another copy of a disappearing or deleted message.
    pub(crate) fn queue_transcript(
        &self,
        chat: &[u8; 16],
        id: &[u8; 16],
        key: &[u8; 32],
        now: u64,
        content: &[u8],
    ) -> Result<()> {
        let hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, content);
        let row =
            Zeroizing::new([chat.as_slice(), id, key, &now.to_be_bytes(), hash.as_ref()].concat());
        self.put_meta(&format!("sync.sent.{}", hex(id)), &row)
    }

    pub(crate) fn finish_transcript(&self, id: &[u8; 16]) -> Result<()> {
        self.remove_transcript(&format!("sync.sent.{}", hex(id)))
    }

    fn remove_transcript(&self, name: &str) -> Result<()> {
        db(self.db.execute("DELETE FROM meta WHERE key=?1", [name])).map(|_| ())
    }

    // Peek in enqueue order. A failed submission cannot renew the 60-second
    // window, bypass validation on retry, or move this copy behind later ones.
    pub(crate) fn next_transcript(
        &self,
        author: &[u8; 16],
        now: u64,
    ) -> Result<Option<(MessageRow, Zeroizing<[u8; 32]>)>> {
        loop {
            let item = db(self.db.query_row(
                "SELECT key,value FROM meta WHERE key GLOB 'sync.sent.*' ORDER BY rowid LIMIT 1", [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))).optional())?;
            let Some((name, item)) = item else {
                return Ok(None);
            };
            let item = Zeroizing::new(item);
            if item.len() != 16 + 16 + 32 + 8 + 32 {
                self.remove_transcript(&name)?;
                continue;
            }
            let mut reader = crate::crypto::Reader::new(&item);
            let chat: [u8; 16] = reader.array()?;
            let id: [u8; 16] = reader.array()?;
            let key = Zeroizing::new(reader.array()?);
            let queued = u64::from_be_bytes(reader.array()?);
            if now.abs_diff(queued) > 60_000 || name != format!("sync.sent.{}", hex(&id)) {
                self.remove_transcript(&name)?;
                continue;
            }
            let row = db(self.db.query_row(
                "SELECT chat, author, id, sent_ms, stored_ms, text, content, status, edit_revision FROM messages
                 WHERE author=?1 AND id=?2 AND (expires_ms=0 OR expires_ms>?3)",
                params![author.as_slice(), id.as_slice(), sql_ms(now)], row_message).optional())?.transpose()?;
            if let Some(row) = row
                && row.chat == chat
                && !row.content.is_empty()
                && reader.rest()
                    == aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &row.content).as_ref()
            {
                return Ok(Some((row, key)));
            }
            self.remove_transcript(&name)?;
        }
    }

    // One pending digest per known account. These rows live in SQLCipher, including
    // across a notification extension handing off to the foreground app.
    pub(crate) fn queue_proof(&self, account: &[u8; 16], digest: &[u8; 32]) -> Result<()> {
        self.put_meta(
            &format!("kt.queue.{}", hex(account)),
            &[account.as_slice(), digest].concat(),
        )
    }

    pub(crate) fn next_proof(&self) -> Result<Option<([u8; 16], [u8; 32])>> {
        let row = db(self
            .db
            .query_row(
                "SELECT value FROM meta WHERE key GLOB 'kt.queue.*' ORDER BY rowid LIMIT 1",
                [],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional())?;
        let Some(row) = row else { return Ok(None) };
        let (id, hash) = row.split_at_checked(16).ok_or(Error::Malformed)?;
        Ok(Some((
            id.try_into().map_err(|_| Error::Malformed)?,
            hash.try_into().map_err(|_| Error::Malformed)?,
        )))
    }

    pub(crate) fn finish_proof(&self, account: &[u8; 16], retry: bool) -> Result<()> {
        // Reinsert atomically at the tail so a lagging account never starves the others.
        let sql = if retry {
            "INSERT OR REPLACE INTO meta(key,value) SELECT key,value FROM meta WHERE key=?1"
        } else {
            "DELETE FROM meta WHERE key=?1"
        };
        db(self.db.execute(sql, [format!("kt.queue.{}", hex(account))])).map(|_| ())
    }

    /// Saves this device's identity.
    pub fn save_local(&self, l: &Local) -> Result<()> {
        let mut v = Zeroizing::new(Vec::with_capacity(64));
        v.extend_from_slice(&l.account);
        v.extend_from_slice(&l.device);
        v.extend_from_slice(l.identity.secret());
        self.put_meta("local", &v)
    }

    /// This device's identity, if registered.
    pub fn local(&self) -> Result<Option<Local>> {
        let Some(v) = self.meta("local")? else {
            return Ok(None);
        };
        let mut r = crate::crypto::Reader::new(&v);
        let account = r.array()?;
        let device = r.array()?;
        let secret = Zeroizing::new(r.array::<32>()?);
        r.finish()?;
        Ok(Some(Local {
            account,
            device,
            identity: X25519Pair::from_secret(&secret)?,
        }))
    }

    /// Saves the prekeys.
    pub fn save_prekeys(&self, p: &Prekeys) -> Result<()> {
        self.put_meta("prekeys", &p.encode()?)
    }

    /// The prekeys (empty before the first upload).
    pub fn prekeys(&self) -> Result<Prekeys> {
        match self.meta("prekeys")? {
            Some(v) => Prekeys::decode(&v),
            None => Ok(Prekeys::default()),
        }
    }

    /// A small secret or value under `key` (the profile key, the storage key, …).
    pub fn put_secret(&self, key: &str, value: &[u8]) -> Result<()> {
        self.put_meta(&format!("s.{key}"), value)
    }

    /// Reads what [`Self::put_secret`] stored.
    pub fn secret(&self, key: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        self.meta(&format!("s.{key}"))
    }

    /// Saves the active and archived chains for one device.
    pub fn save_sessions(
        &mut self,
        sessions: &Sessions,
        addr: &([u8; 16], [u8; 16]),
    ) -> Result<()> {
        let tx = db(self.db.transaction())?;
        Self::write_sessions(&tx, sessions, addr)?;
        db(tx.commit())
    }

    /// Commit the receiving chain and any prekey consumption together.
    pub(crate) fn save_received(
        &self,
        sessions: &Sessions,
        addr: &crate::session::Address,
        prekeys: Option<&Prekeys>,
    ) -> Result<()> {
        let tx = db(self.db.unchecked_transaction())?;
        Self::write_sessions(&tx, sessions, addr)?;
        if let Some(keys) = prekeys {
            self.save_prekeys(keys)?;
        }
        db(tx.commit())
    }

    pub(crate) fn write_sessions(
        tx: &rusqlite::Transaction<'_>,
        sessions: &Sessions,
        addr: &([u8; 16], [u8; 16]),
    ) -> Result<()> {
        db(tx.execute(
            "DELETE FROM sessions WHERE account = ?1 AND device = ?2",
            params![&addr.0[..], &addr.1[..]],
        ))?;
        if let Some(s) = sessions.get(addr) {
            db(tx.execute(
                "INSERT INTO sessions (account, device, idx, record) VALUES (?1, ?2, ?3, ?4)",
                params![&addr.0[..], &addr.1[..], 0, s.encode()],
            ))?;
        }
        Ok(())
    }

    /// Every session.
    pub fn sessions(&self) -> Result<Sessions> {
        let mut st = db(self.db.prepare(
            "SELECT account, device, record FROM sessions ORDER BY account, device, idx",
        ))?;
        let rows = db(st.query_map([], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                Zeroizing::new(r.get::<_, Vec<u8>>(2)?),
            ))
        }))?;
        let mut out = Sessions::default();
        for row in rows {
            let (account, device, rec) = db(row)?;
            out.put((arr16(&account)?, arr16(&device)?), Session::decode(&rec)?);
        }
        Ok(out)
    }

    /// Pins an account's identity key on first sight. Answers whether the stored key equals
    /// `key` (false: the account's identity changed, the UI warns and verification is reset).
    pub fn pin_account(&self, account: &[u8; 16], key: &[u8; 32]) -> Result<bool> {
        let cur: Option<Vec<u8>> = db(self
            .db
            .query_row(
                "SELECT identity_key FROM accounts WHERE account = ?1",
                [&account[..]],
                |r| r.get(0),
            )
            .optional())?;
        match cur {
            None => {
                db(self.db.execute(
                    "INSERT INTO accounts (account, identity_key) VALUES (?1, ?2)",
                    params![&account[..], &key[..]],
                ))?;
                Ok(true)
            }
            // A row made by a block before any key was seen: pin now.
            Some(k) if k.is_empty() => {
                db(self.db.execute(
                    "UPDATE accounts SET identity_key = ?2 WHERE account = ?1",
                    params![&account[..], &key[..]],
                ))?;
                Ok(true)
            }
            Some(k) => Ok(crate::crypto::ct_eq(&k, key)),
        }
    }

    /// Replaces a changed identity key after the user accepted the change; unverifies.
    pub fn accept_identity(&self, account: &[u8; 16], key: &[u8; 32]) -> Result<()> {
        db(self.db.execute(
            "UPDATE accounts SET identity_key = ?2, verified = 0, list_version = 0 WHERE account = ?1",
            params![&account[..], &key[..]],
        ))?;
        db(self
            .db
            .execute("DELETE FROM devices WHERE account = ?1", [&account[..]]))
        .map(|_| ())
    }

    /// The pinned identity key of an account.
    pub fn account_key(&self, account: &[u8; 16]) -> Result<Option<[u8; 32]>> {
        let v: Option<Vec<u8>> = db(self
            .db
            .query_row(
                "SELECT identity_key FROM accounts WHERE account = ?1",
                [&account[..]],
                |r| r.get(0),
            )
            .optional())?;
        v.filter(|k| !k.is_empty())
            .map(|k| k.as_slice().try_into().map_err(|_| Error::Storage))
            .transpose()
    }

    /// Whether an account is marked verified.
    pub fn is_verified(&self, account: &[u8; 16]) -> Result<bool> {
        let v: Option<i64> = db(self
            .db
            .query_row(
                "SELECT verified FROM accounts WHERE account = ?1",
                [&account[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(v == Some(1))
    }

    /// Marks an account verified (safety numbers compared) or not.
    pub fn set_verified(&self, account: &[u8; 16], verified: bool) -> Result<()> {
        db(self.db.execute(
            "UPDATE accounts SET verified = ?2 WHERE account = ?1",
            params![&account[..], i64::from(verified)],
        ))
        .map(|_| ())
    }

    /// Records an account's verified device list, refusing a version not higher than the highest
    /// seen (a server cannot roll back to a removed device). Answers the removed devices.
    pub fn set_devices(
        &self,
        account: &[u8; 16],
        version: u64,
        devices: &[([u8; 16], [u8; 32])],
    ) -> Result<Vec<[u8; 16]>> {
        let cur: Option<i64> = db(self
            .db
            .query_row(
                "SELECT list_version FROM accounts WHERE account = ?1",
                [&account[..]],
                |r| r.get(0),
            )
            .optional())?;
        let Some(cur) = cur else {
            return Err(Error::Verify);
        };
        if sql_ms(version) <= cur && cur != 0 {
            return if sql_ms(version) == cur {
                Ok(Vec::new())
            } else {
                Err(Error::Verify)
            };
        }
        let mut st = db(self
            .db
            .prepare("SELECT device FROM devices WHERE account = ?1"))?;
        let old: Vec<[u8; 16]> = db(st.query_map([&account[..]], |r| r.get::<_, Vec<u8>>(0)))?
            .filter_map(|r| r.ok().and_then(|v| v.as_slice().try_into().ok()))
            .collect();
        let removed: Vec<[u8; 16]> = old
            .into_iter()
            .filter(|d| !devices.iter().any(|(n, _)| n == d))
            .collect();
        let tx = db(self.db.unchecked_transaction())?;
        if !removed.is_empty() {
            self.retain_private_bindings(account, &removed)?;
        }
        db(self
            .db
            .execute("DELETE FROM devices WHERE account = ?1", [&account[..]]))?;
        for (d, k) in devices {
            db(self.db.execute(
                "INSERT INTO devices (account, device, identity_key) VALUES (?1, ?2, ?3)",
                params![&account[..], &d[..], &k[..]],
            ))?;
        }
        db(self.db.execute(
            "UPDATE accounts SET list_version = ?2 WHERE account = ?1",
            params![&account[..], sql_ms(version)],
        ))?;
        db(tx.commit())?;
        Ok(removed)
    }

    /// An account's devices with their identity keys, from its last verified list.
    pub fn devices(&self, account: &[u8; 16]) -> Result<Vec<([u8; 16], [u8; 32])>> {
        let mut st = db(self.db.prepare(
            "SELECT device, identity_key FROM devices WHERE account = ?1 ORDER BY device",
        ))?;
        let rows = db(st.query_map([&account[..]], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
        }))?;
        rows.map(|r| {
            let (d, k) = db(r)?;
            Ok((
                arr16(&d)?,
                k.as_slice().try_into().map_err(|_| Error::Storage)?,
            ))
        })
        .collect()
    }

    /// Stores a contact's profile key (from their messages). Answers whether it is another key
    /// than the one held.
    pub fn set_profile_key(&self, account: &[u8; 16], key: &[u8; 32]) -> Result<bool> {
        let n = db(self.db.execute(
            "UPDATE accounts SET profile_key = ?2 WHERE account = ?1 AND profile_key IS NOT ?2",
            params![&account[..], &key[..]],
        ))?;
        Ok(n > 0)
    }

    /// Every account whose profile key this device holds, with the key (a backup carries them,
    /// so a restored or linked device shows them by name).
    pub fn profile_keys(&self) -> Result<Vec<ProfileKeyOf>> {
        let mut st = db(self
            .db
            .prepare("SELECT account, profile_key FROM accounts WHERE profile_key IS NOT NULL"))?;
        let rows = db(st.query_map([], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
        }))?;
        let mut out = Vec::new();
        for row in rows {
            let (account, key) = db(row)?;
            let key = Zeroizing::new(key);
            if let Ok(key) = <[u8; 32]>::try_from(key.as_slice()) {
                out.push((arr16(&account)?, Zeroizing::new(key)));
            }
        }
        Ok(out)
    }

    /// Keeps a profile key that came from a backup or the phone's history, unless this device
    /// already holds one for `account` (learnt from them directly, so as new or newer).
    /// Answers whether it was kept.
    pub fn adopt_profile_key(&self, account: &[u8; 16], key: &[u8; 32]) -> Result<bool> {
        let n = db(self.db.execute(
            "INSERT INTO accounts (account, identity_key, profile_key) VALUES (?1, x'', ?2)
             ON CONFLICT (account) DO UPDATE SET profile_key = excluded.profile_key
             WHERE accounts.profile_key IS NULL",
            params![&account[..], &key[..]],
        ))?;
        Ok(n > 0)
    }

    /// A contact's profile key.
    pub fn profile_key(&self, account: &[u8; 16]) -> Result<Option<Zeroizing<[u8; 32]>>> {
        let v: Option<Option<Vec<u8>>> = db(self
            .db
            .query_row(
                "SELECT profile_key FROM accounts WHERE account = ?1",
                [&account[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(v.flatten()
            .and_then(|k| <[u8; 32]>::try_from(k.as_slice()).ok())
            .map(Zeroizing::new))
    }

    /// Stores a message once: a repeat of (author, id) is dropped (PROTOCOL §5.1). Answers
    /// whether it was new. Updates the chat's preview and, for incoming ones, its unread count.
    pub fn insert_message(&mut self, m: &MessageRow, incoming: bool) -> Result<bool> {
        let tx = db(self.db.transaction())?;
        let inserted = Self::write_message(&tx, m, incoming)?;
        db(tx.commit())?;
        Ok(inserted)
    }

    pub(crate) fn write_message(
        tx: &rusqlite::Transaction<'_>,
        m: &MessageRow,
        incoming: bool,
    ) -> Result<bool> {
        // A disappearing message goes `expire_timer_s` after it is stored here (PROTOCOL §5.9).
        let timer =
            <songbird_content::schema::Content as prost::Message>::decode(m.content.as_slice())
                .ok()
                .and_then(|c| match c.body {
                    Some(songbird_content::schema::content::Body::Data(d)) => {
                        Some(d.expire_timer_s)
                    }
                    _ => None,
                })
                .unwrap_or(0);
        let expires = if timer == 0 {
            0
        } else {
            m.stored_ms.saturating_add(u64::from(timer) * 1000)
        };
        let live = live_start(&m.content);
        let answer = answer_in(&m.content);
        let n = db(tx.execute(
            "INSERT OR IGNORE INTO messages (chat, author, id, sent_ms, stored_ms, text, content, status, expires_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![&m.chat[..], &m.author[..], &m.id[..], sql_ms(m.sent_ms), sql_ms(m.stored_ms), m.text, m.content, m.status.as_i64(), sql_ms(expires)],
        ))?;
        if n == 1 {
            db(tx.execute(
                "INSERT INTO chats (id, is_group, last_ms, preview, unread) VALUES (?1, 0, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET last_ms = max(last_ms, ?2),
                   preview = CASE WHEN ?2 >= last_ms THEN ?3 ELSE preview END, unread = unread + ?4",
                params![&m.chat[..], sql_ms(m.sent_ms), m.text, i64::from(incoming)],
            ))?;
            if let Some((lat, lon, accuracy, live_s)) = live {
                // A share lasts its length from when it was sent, never past that from when it
                // arrived here: a sender's clock far ahead can't stretch it.
                let ends = m
                    .sent_ms
                    .min(m.stored_ms)
                    .saturating_add(u64::from(live_s) * 1000);
                db(tx.execute(
                    "INSERT OR IGNORE INTO live_locations
                     (author, id, chat, lat_e7, lon_e7, accuracy_m, counter, ends_ms, updated_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8)",
                    params![
                        &m.author[..],
                        &m.id[..],
                        &m.chat[..],
                        lat,
                        lon,
                        accuracy,
                        sql_ms(ends),
                        sql_ms(m.sent_ms.min(m.stored_ms))
                    ],
                ))?;
            }
            if let Some((author, id, answer)) = answer {
                put_reply(
                    tx,
                    &author,
                    &id,
                    &m.author,
                    &m.chat,
                    answer,
                    Some(&m.id),
                    m.sent_ms,
                )?;
            }
        }

        Ok(n == 1)
    }

    /// Keeps `responder`'s decline of location request `(author, id)` in `chat`,
    /// unless they answered later. Answers whether it changed.
    pub fn decline_location(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        responder: &[u8; 16],
        chat: &[u8; 16],
        at_ms: u64,
    ) -> Result<bool> {
        put_reply(
            &self.db,
            author,
            id,
            responder,
            chat,
            LocationAnswer::Declined,
            None,
            at_ms,
        )
    }

    /// The answers to location request `(author, id)`, first answered first. The caller keeps
    /// only those in the request's own chat, from someone other than its author.
    pub fn location_replies(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
    ) -> Result<Vec<LocationReplyRow>> {
        let mut st = db(self.db.prepare(
            "SELECT responder, chat, answer, reply, at_ms FROM location_replies
             WHERE author = ?1 AND id = ?2 ORDER BY at_ms, rowid",
        ))?;
        let rows = db(st.query_map(params![&author[..], &id[..]], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Vec<u8>>(3)?,
                r.get::<_, i64>(4)?,
            ))
        }))?;
        let mut out = Vec::new();
        for r in rows {
            let (responder, chat, answer, reply, at) = db(r)?;
            let Some(answer) = LocationAnswer::from_i64(answer) else {
                continue;
            };
            out.push(LocationReplyRow {
                responder: arr16(&responder)?,
                chat: arr16(&chat)?,
                answer,
                reply: <[u8; 16]>::try_from(reply.as_slice()).ok(),
                at_ms: u64::try_from(at).unwrap_or(0),
            });
        }
        Ok(out)
    }

    /// A live location, if `(author, id)` is one.
    pub fn live_location(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<Option<LiveRow>> {
        let r = db(self
            .db
            .query_row(
                &format!("SELECT {LIVE_COLUMNS} FROM live_locations WHERE author = ?1 AND id = ?2"),
                params![&author[..], &id[..]],
                row_live,
            )
            .optional())?;
        r.transpose()
    }

    /// Moves a live location, or ends it (`stop`): only a later `counter` than any applied, and
    /// only while it lasts. Answers whether it changed.
    #[allow(clippy::too_many_arguments, reason = "one update's fields")]
    pub fn update_live_location(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        lat_e7: i32,
        lon_e7: i32,
        accuracy_m: u32,
        counter: u32,
        stop: bool,
        now_ms: u64,
    ) -> Result<bool> {
        let n = db(self.db.execute(
            "UPDATE live_locations SET lat_e7 = ?3, lon_e7 = ?4, accuracy_m = ?5, counter = ?6,
                 updated_ms = ?7, ends_ms = CASE WHEN ?8 THEN min(ends_ms, ?7) ELSE ends_ms END
             WHERE author = ?1 AND id = ?2 AND counter < ?6 AND ends_ms > ?7",
            params![
                &author[..],
                &id[..],
                lat_e7,
                lon_e7,
                i64::from(accuracy_m),
                i64::from(counter),
                sql_ms(now_ms),
                stop
            ],
        ))?;
        Ok(n == 1)
    }

    /// The live locations still running in a chat at `now_ms`, most recently moved first.
    pub fn live_locations_in(&self, chat: &[u8; 16], now_ms: u64) -> Result<Vec<LiveRow>> {
        self.lives(
            &format!(
                "SELECT {LIVE_COLUMNS} FROM live_locations WHERE chat = ?1 AND ends_ms > ?2
                 ORDER BY updated_ms DESC"
            ),
            params![&chat[..], sql_ms(now_ms)],
        )
    }

    /// `author`'s live locations still running at `now_ms` (this device's own shares).
    pub fn live_locations_by(&self, author: &[u8; 16], now_ms: u64) -> Result<Vec<LiveRow>> {
        self.lives(
            &format!(
                "SELECT {LIVE_COLUMNS} FROM live_locations WHERE author = ?1 AND ends_ms > ?2
                 ORDER BY ends_ms"
            ),
            params![&author[..], sql_ms(now_ms)],
        )
    }

    fn lives(&self, sql: &str, p: impl rusqlite::Params) -> Result<Vec<LiveRow>> {
        let mut st = db(self.db.prepare(sql))?;
        let rows = db(st.query_map(p, row_live))?;
        rows.map(|r| db(r).and_then(|r| r)).collect()
    }

    /// Marks a chat a group (before its first message).
    pub fn ensure_group_chat(&self, id: &[u8; 16]) -> Result<()> {
        db(self.db.execute(
            "INSERT INTO chats (id, is_group, last_ms, preview, unread) VALUES (?1, 1, 0, '', 0)
             ON CONFLICT (id) DO UPDATE SET is_group = 1",
            [&id[..]],
        ))
        .map(|_| ())
    }

    /// Moves a message's status forward (never back, except a retried failure). Answers whether
    /// it changed.
    pub fn advance(&self, author: &[u8; 16], id: &[u8; 16], next: Status) -> Result<bool> {
        let cur: Option<i64> = db(self
            .db
            .query_row(
                "SELECT status FROM messages WHERE author = ?1 AND id = ?2",
                params![&author[..], &id[..]],
                |r| r.get(0),
            )
            .optional())?;
        let Some(cur) = cur else { return Ok(false) };
        if !Status::from_i64(cur).may_become(next) {
            return Ok(false);
        }
        db(self.db.execute(
            "UPDATE messages SET status = ?3 WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..], next.as_i64()],
        ))?;
        Ok(true)
    }

    /// Keeps how one of this account's messages reached the server.
    pub fn set_sent_as(&self, author: &[u8; 16], id: &[u8; 16], how: SentAs) -> Result<()> {
        db(self.db.execute(
            "UPDATE messages SET sent_as = ?3 WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..], how.code()],
        ))?;
        Ok(())
    }

    /// How one of this account's messages reached the server ([`SentAs::Unknown`] for one sent
    /// before, by another device, not sent yet, or not there).
    pub fn sent_as(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<SentAs> {
        let v: Option<i64> = db(self
            .db
            .query_row(
                "SELECT sent_as FROM messages WHERE author = ?1 AND id = ?2",
                params![&author[..], &id[..]],
                |r| r.get(0),
            )
            .optional())?;
        Ok(v.map_or(SentAs::Unknown, SentAs::from_i64))
    }

    /// Counts a refusal of a sealed send in `chat` that the server couldn't explain:
    /// whether the user is to be told now (three within a day, at most once a week); telling
    /// starts the count again.
    pub fn note_sealed_refusal(&self, chat: &[u8; 16], now_ms: u64) -> Result<bool> {
        let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
        let row: Option<(i64, i64, i64)> = db(self
            .db
            .query_row(
                "SELECT count, first_ms, told_ms FROM sealed_refusals WHERE chat = ?1",
                [&chat[..]],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional())?;
        let (count, first, told) = match row {
            Some((c, f, t)) if now.saturating_sub(f) <= REFUSAL_WINDOW_MS => (c + 1, f, t),
            Some((_, _, t)) => (1, now, t),
            None => (1, now, 0),
        };
        let tell =
            count >= REFUSALS_TO_TELL && (told == 0 || now.saturating_sub(told) >= TELL_AGAIN_MS);
        let (count, told) = if tell { (0, now) } else { (count, told) };
        db(self.db.execute(
            "INSERT INTO sealed_refusals (chat, count, first_ms, told_ms) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (chat) DO UPDATE SET count = ?2, first_ms = ?3, told_ms = ?4",
            params![&chat[..], count, first, told],
        ))?;
        Ok(tell)
    }

    /// A sealed send in `chat` went through: its count of refusals starts again (the last
    /// time the user was told is kept).
    pub fn clear_sealed_refusals(&self, chat: &[u8; 16]) -> Result<()> {
        db(self.db.execute(
            "UPDATE sealed_refusals SET count = 0 WHERE chat = ?1",
            [&chat[..]],
        ))?;
        Ok(())
    }

    /// The receipts for one of this account's messages, per recipient, with each level's time.
    pub fn receipt_times(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<Vec<ReceiptTimes>> {
        let mut st = db(self.db.prepare(
            "SELECT account, level, delivered_ms, read_ms, played_ms FROM receipts
             WHERE author = ?1 AND id = ?2 ORDER BY level DESC, ms",
        ))?;
        let rows = db(st.query_map(params![&author[..], &id[..]], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        }))?;
        let known = |v: i64| (v > 0).then(|| ms(v));
        rows.map(|r| {
            let (account, level, d, rd, p) = db(r)?;
            Ok(ReceiptTimes {
                account: arr16(&account)?,
                level: Status::from_i64(level),
                delivered_ms: known(d),
                read_ms: known(rd),
                played_ms: known(p),
            })
        })
        .collect()
    }

    /// Records a receipt from `account` for one of our messages. The message's status becomes the
    /// lowest level every one of the `audience` recipient accounts has reached; one that has not
    /// answered counts as `Sent` (1:1: an audience of one).
    pub fn receipt(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        account: &[u8; 16],
        level: Status,
        at_ms: u64,
        audience: usize,
    ) -> Result<()> {
        db(self.db.execute(
            "INSERT INTO receipts (author, id, account, level, ms, delivered_ms, read_ms, played_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5,
                     CASE WHEN ?4 >= 2 THEN ?5 ELSE 0 END,
                     CASE WHEN ?4 >= 3 THEN ?5 ELSE 0 END,
                     CASE WHEN ?4 >= 4 THEN ?5 ELSE 0 END)
             ON CONFLICT (author, id, account) DO UPDATE SET level = max(level, ?4),
                 ms = CASE WHEN ?4 > level THEN ?5 ELSE ms END,
                 delivered_ms = CASE WHEN ?4 >= 2 AND delivered_ms = 0 THEN ?5 ELSE delivered_ms END,
                 read_ms = CASE WHEN ?4 >= 3 AND read_ms = 0 THEN ?5 ELSE read_ms END,
                 played_ms = CASE WHEN ?4 >= 4 AND played_ms = 0 THEN ?5 ELSE played_ms END",
            params![&author[..], &id[..], &account[..], level.as_i64(), sql_ms(at_ms)],
        ))?;
        let (n, min): (i64, Option<i64>) = db(self.db.query_row(
            "SELECT count(*), min(level) FROM receipts WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..]],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ))?;
        if let Some(m) = min
            && usize::try_from(n).unwrap_or(0) >= audience
        {
            self.advance(author, id, Status::from_i64(m))?;
        }
        Ok(())
    }

    /// Keeps who a group message of this account's went to: the members then, the
    /// author left out.
    pub fn set_audience(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        accounts: &[[u8; 16]],
    ) -> Result<()> {
        let mut st = db(self
            .db
            .prepare("INSERT OR IGNORE INTO audiences (author, id, account) VALUES (?1, ?2, ?3)"))?;
        for a in accounts.iter().filter(|a| *a != author) {
            db(st.execute(params![&author[..], &id[..], &a[..]]))?;
        }
        Ok(())
    }

    /// Records a receipt from `account` for one of this account's group messages, then settles
    /// its status ([`Self::settle_group_message`]).
    pub fn group_receipt(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        account: &[u8; 16],
        level: Status,
        at_ms: u64,
        members: &[[u8; 16]],
    ) -> Result<()> {
        // An audience of everyone: the status is settled below, from the members.
        self.receipt(author, id, account, level, at_ms, usize::MAX)?;
        self.settle_group_message(author, id, members)
    }

    /// A group message's status from its receipts (PROTOCOL §5.6): the lowest level of
    /// everyone it went to who is still in the group (`members` now); while one of them hasn't
    /// answered, it stays where it is, but for one the server is now known to have taken, which
    /// becomes Sent. A message sent before its audience was kept waits for every member.
    pub fn settle_group_message(
        &self,
        author: &[u8; 16],
        id: &[u8; 16],
        members: &[[u8; 16]],
    ) -> Result<()> {
        let audience = self.column16(
            "SELECT account FROM audiences WHERE author = ?1 AND id = ?2",
            author,
            id,
        )?;
        let mut st = db(self
            .db
            .prepare("SELECT account, level FROM receipts WHERE author = ?1 AND id = ?2"))?;
        let levels = db(st.query_map(params![&author[..], &id[..]], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?))
        }))?
        .map(|r| {
            let (a, l) = db(r)?;
            Ok((arr16(&a)?, l))
        })
        .collect::<Result<HashMap<[u8; 16], i64>>>()?;
        let sent_to = |m: &[u8; 16]| m != author && (audience.is_empty() || audience.contains(m));
        // Any one receipt proves the server stored it (PROTOCOL §5.6): it lifts a message still
        // sending, or marked failed, without waiting for the others.
        if levels.keys().any(sent_to) {
            self.advance(author, id, Status::Sent)?;
        }
        let waited: Vec<[u8; 16]> = members.iter().filter(|m| sent_to(m)).copied().collect();
        if waited.is_empty() {
            return Ok(());
        }
        let lowest = waited
            .iter()
            .map(|m| levels.get(m).copied())
            .try_fold(i64::MAX, |low, l| l.map(|l| low.min(l)));
        if let Some(level) = lowest {
            self.advance(author, id, Status::from_i64(level))?;
        }
        Ok(())
    }

    /// This account's messages in `chat` whose ticks may still move (sent or delivered), newest
    /// first, at most `limit`.
    pub fn unsettled(
        &self,
        chat: &[u8; 16],
        author: &[u8; 16],
        limit: u32,
    ) -> Result<Vec<[u8; 16]>> {
        let mut st = db(self.db.prepare(
            "SELECT id FROM messages WHERE chat = ?1 AND author = ?2 AND status IN (1, 2)
             ORDER BY sent_ms DESC LIMIT ?3",
        ))?;
        let rows = db(st.query_map(params![&chat[..], &author[..], limit], |r| {
            r.get::<_, Vec<u8>>(0)
        }))?;
        rows.map(|r| arr16(&db(r)?)).collect()
    }

    fn column16(&self, sql: &str, author: &[u8; 16], id: &[u8; 16]) -> Result<Vec<[u8; 16]>> {
        let mut st = db(self.db.prepare(sql))?;
        let rows = db(st.query_map(params![&author[..], &id[..]], |r| r.get::<_, Vec<u8>>(0)))?;
        rows.map(|r| arr16(&db(r)?)).collect()
    }

    /// Keep the original Content and files intact. MLS receives already run in a
    /// transaction. In direct chats the edit and the chat preview commit together too.
    pub(crate) fn apply_edit(&self, row: &MessageRow, text: &str, revision: u32) -> Result<()> {
        let tx = self
            .db
            .is_autocommit()
            .then(|| db(self.db.unchecked_transaction()))
            .transpose()?;
        db(self.db.execute(
            "UPDATE messages SET text = ?3, edit_revision = ?4 WHERE author = ?1 AND id = ?2",
            params![row.author, row.id, text, revision],
        ))?;
        Self::refresh_preview(&self.db, &row.chat)?;
        if let Some(tx) = tx {
            db(tx.commit())?;
        }
        Ok(())
    }

    /// The chat list, newest first.
    pub fn chats(&self) -> Result<Vec<ChatRow>> {
        let mut st = db(self.db.prepare(
            "SELECT id, is_group, last_ms, preview, unread FROM chats ORDER BY last_ms DESC",
        ))?;
        let rows = db(st.query_map([], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        }))?;
        rows.map(|r| {
            let (id, g, last, preview, unread) = db(r)?;
            Ok(ChatRow {
                id: arr16(&id)?,
                group: g == 1,
                last_ms: ms(last),
                preview,
                unread: u32::try_from(unread).unwrap_or(0),
            })
        })
        .collect()
    }

    /// Marks a chat read: unread to zero; answers the incoming messages to send read receipts for.
    pub fn mark_read(&self, chat: &[u8; 16], me: &[u8; 16]) -> Result<Vec<([u8; 16], [u8; 16])>> {
        self.read_and_queue(chat, me, None)
    }

    pub(crate) fn read_and_queue(
        &self,
        chat: &[u8; 16],
        me: &[u8; 16],
        sync_at: Option<u64>,
    ) -> Result<Vec<([u8; 16], [u8; 16])>> {
        let tx = db(self.db.unchecked_transaction())?;
        if let Some(now) = sync_at {
            self.enqueue_reads(chat, me, now)?;
        }
        db(self
            .db
            .execute("UPDATE chats SET unread = 0 WHERE id = ?1", [&chat[..]]))?;
        let mut st = db(self.db.prepare(
            "SELECT author, id FROM messages WHERE chat = ?1 AND author != ?2 AND status < 3",
        ))?;
        let out: Vec<_> = db(st.query_map(params![&chat[..], &me[..]], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
        }))?
        .map(|r| {
            let (author, id) = db(r)?;
            Ok((arr16(&author)?, arr16(&id)?))
        })
        .collect::<Result<_>>()?;
        db(self.db.execute(
            "UPDATE messages SET status = 3 WHERE chat = ?1 AND author != ?2 AND status < 3",
            params![&chat[..], &me[..]],
        ))?;
        db(tx.commit())?;
        Ok(out)
    }

    /// The ids of `author`'s messages in `chat` this account has read: the receipts a message
    /// request held back until it was accepted.
    pub fn read_of(&self, chat: &[u8; 16], author: &[u8; 16]) -> Result<Vec<[u8; 16]>> {
        let mut st = db(self
            .db
            .prepare("SELECT id FROM messages WHERE chat = ?1 AND author = ?2 AND status = 3"))?;
        let out = db(st.query_map(params![&chat[..], &author[..]], |r| r.get::<_, Vec<u8>>(0)))?
            .filter_map(|r| r.ok().and_then(|i| arr16(&i).ok()))
            .collect();
        Ok(out)
    }

    /// A page of a chat's messages, oldest first, before `before_ms` (or the newest page).
    pub fn messages(
        &self,
        chat: &[u8; 16],
        before_ms: Option<u64>,
        limit: u32,
    ) -> Result<Vec<MessageRow>> {
        let mut st = db(self.db.prepare(
            "SELECT chat, author, id, sent_ms, stored_ms, text, content, status, edit_revision FROM messages
             WHERE chat = ?1 AND sent_ms < ?2 ORDER BY sent_ms DESC, rowid DESC LIMIT ?3",
        ))?;
        let rows = db(st.query_map(
            params![
                &chat[..],
                sql_ms(before_ms.unwrap_or(u64::MAX >> 1)),
                i64::from(limit)
            ],
            row_message,
        ))?;
        let mut v: Vec<MessageRow> = rows.map(|r| db(r)?).collect::<Result<_>>()?;
        v.reverse();
        Ok(v)
    }

    /// One message.
    pub fn message(&self, author: &[u8; 16], id: &[u8; 16]) -> Result<Option<MessageRow>> {
        let r = db(self
            .db
            .query_row(
                "SELECT chat, author, id, sent_ms, stored_ms, text, content, status, edit_revision FROM messages WHERE author = ?1 AND id = ?2",
                params![&author[..], &id[..]],
                row_message,
            )
            .optional())?;
        r.transpose()
    }

    /// Full-text search over every chat, newest first.
    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<MessageRow>> {
        // Each word as a quoted prefix term, so user input is never FTS syntax.
        let q: String = query
            .split_whitespace()
            .take(16)
            .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" ");
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let mut st = db(self.db.prepare(
            "SELECT m.chat, m.author, m.id, m.sent_ms, m.stored_ms, m.text, m.content, m.status, m.edit_revision
             FROM search JOIN messages m ON m.rowid = search.rowid WHERE search MATCH ?1
             ORDER BY m.sent_ms DESC LIMIT ?2",
        ))?;
        let rows = db(st.query_map(params![q, i64::from(limit)], row_message))?;
        rows.map(|r| db(r)?).collect()
    }

    /// Queues an accepted-but-unsent message (survives a restart; resent with the same key).
    pub fn outbox_put(
        &self,
        idem: &[u8; 16],
        chat: &[u8; 16],
        message: &[u8; 16],
        content: &[u8],
        now_ms: u64,
    ) -> Result<()> {
        db(self.db.execute(
            "INSERT OR IGNORE INTO outbox (idem, created_ms, chat, message, content) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![&idem[..], sql_ms(now_ms), &chat[..], &message[..], content],
        ))
        .map(|_| ())
    }

    /// The outbox, oldest first: (idempotency key, chat, message id, content).
    pub fn outbox(&self) -> Result<Vec<OutboxEntry>> {
        let mut st = db(self
            .db
            .prepare("SELECT idem, chat, message, content FROM outbox ORDER BY created_ms"))?;
        let rows = db(st.query_map([], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, Vec<u8>>(3)?,
            ))
        }))?;
        rows.map(|r| {
            let (i, c, m, b) = db(r)?;
            Ok((arr16(&i)?, arr16(&c)?, arr16(&m)?, b))
        })
        .collect()
    }

    /// Keeps a photo or file message until its uploads are done and it is sent.
    pub fn pending_media_put(
        &self,
        message: &[u8; 16],
        chat: &[u8; 16],
        is_group: bool,
        content: &[u8],
        preview: &str,
        now_ms: u64,
    ) -> Result<()> {
        db(self.db.execute(
            "INSERT OR REPLACE INTO pending_media (message, chat, is_group, created_ms, content, preview)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![&message[..], &chat[..], i64::from(is_group), sql_ms(now_ms), content, preview],
        ))
        .map(|_| ())
    }

    /// A pending photo or file message: (chat, in a group, content, preview).
    pub fn pending_media_get(&self, message: &[u8; 16]) -> Result<Option<PendingMedia>> {
        let mut st = db(self.db.prepare(
            "SELECT chat, is_group, content, preview FROM pending_media WHERE message = ?1",
        ))?;
        let mut rows = db(st.query([&message[..]]))?;
        let Some(r) = db(rows.next())? else {
            return Ok(None);
        };
        let chat: Vec<u8> = db(r.get(0))?;
        let group: i64 = db(r.get(1))?;
        Ok(Some((
            arr16(&chat)?,
            group != 0,
            db(r.get(2))?,
            db(r.get(3))?,
        )))
    }

    /// The pending photo and file messages, oldest first.
    pub fn pending_media(&self) -> Result<Vec<[u8; 16]>> {
        let mut st = db(self
            .db
            .prepare("SELECT message FROM pending_media ORDER BY created_ms"))?;
        let rows = db(st.query_map([], |r| r.get::<_, Vec<u8>>(0)))?;
        rows.map(|r| arr16(&db(r)?)).collect()
    }

    /// Keeps a pending message's progress: its content with the uploads done so far.
    pub fn pending_media_update(&self, message: &[u8; 16], content: &[u8]) -> Result<()> {
        db(self.db.execute(
            "UPDATE pending_media SET content = ?2 WHERE message = ?1",
            params![&message[..], content],
        ))
        .map(|_| ())
    }

    /// Ends a pending message (sent, moved to the outbox, or given up).
    pub fn pending_media_done(&self, message: &[u8; 16]) -> Result<()> {
        db(self.db.execute(
            "DELETE FROM pending_media WHERE message = ?1",
            [&message[..]],
        ))
        .map(|_| ())
    }

    /// Replaces a stored message's content (a pending photo message, once its uploads are done).
    pub fn set_content(&self, author: &[u8; 16], id: &[u8; 16], content: &[u8]) -> Result<()> {
        db(self.db.execute(
            "UPDATE messages SET content = ?3 WHERE author = ?1 AND id = ?2",
            params![&author[..], &id[..], content],
        ))
        .map(|_| ())
    }

    /// Removes an outbox entry (accepted, or given up).
    pub fn outbox_done(&self, idem: &[u8; 16]) -> Result<()> {
        db(self
            .db
            .execute("DELETE FROM outbox WHERE idem = ?1", [&idem[..]]))
        .map(|_| ())
    }
}

pub(crate) fn row_message(r: &rusqlite::Row<'_>) -> rusqlite::Result<Result<MessageRow>> {
    let chat: Vec<u8> = r.get(0)?;
    let author: Vec<u8> = r.get(1)?;
    let id: Vec<u8> = r.get(2)?;
    let sent: i64 = r.get(3)?;
    let stored: i64 = r.get(4)?;
    let text: String = r.get(5)?;
    let content: Vec<u8> = r.get(6)?;
    let status: i64 = r.get(7)?;
    let edit_revision = r.get(8)?;
    Ok((|| {
        Ok(MessageRow {
            chat: arr16(&chat)?,
            author: arr16(&author)?,
            id: arr16(&id)?,
            sent_ms: ms(sent),
            stored_ms: ms(stored),
            text,
            content,
            status: Status::from_i64(status),
            edit_revision,
        })
    })())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

    use super::*;

    fn msg(chat: u8, author: u8, id: u8, sent: u64, text: &str) -> MessageRow {
        MessageRow {
            chat: [chat; 16],
            author: [author; 16],
            id: [id; 16],
            sent_ms: sent,
            stored_ms: sent,
            text: text.into(),
            content: vec![1, 2, 3],
            edit_revision: 0,
            status: Status::Sending,
        }
    }

    fn live(chat: u8, author: u8, id: u8, sent: u64, stored: u64, live_s: u32) -> MessageRow {
        use songbird_content::schema::{
            Content, DataMessage, LocationPin, Message, content::Body, data_message::Kind,
        };
        let c = Content {
            version: 1,
            message_id: vec![id; 16],
            sent_at_ms: sent,
            body: Some(Body::Data(DataMessage {
                kind: Some(Kind::Message(Message {
                    location: Some(LocationPin {
                        latitude_e7: 444_268_000,
                        longitude_e7: 261_025_000,
                        live_s,
                        accuracy_m: 10,
                        ..LocationPin::default()
                    }),
                    ..Message::default()
                })),
                ..DataMessage::default()
            })),
            ..Content::default()
        };
        MessageRow {
            stored_ms: stored,
            content: prost::Message::encode_to_vec(&c),
            ..msg(chat, author, id, sent, "Live location")
        }
    }

    fn answer(chat: u8, author: u8, id: u8, sent: u64, live_s: u32) -> MessageRow {
        use songbird_content::schema::{
            Content, DataMessage, LocationPin, Message, MessageRef, content::Body,
            data_message::Kind,
        };
        let c = Content {
            version: 1,
            message_id: vec![id; 16],
            sent_at_ms: sent,
            body: Some(Body::Data(DataMessage {
                kind: Some(Kind::Message(Message {
                    location: Some(LocationPin {
                        latitude_e7: 1,
                        longitude_e7: 2,
                        live_s,
                        answers: Some(MessageRef {
                            author: vec![1; 16],
                            message_id: vec![9; 16],
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            })),
            ..Default::default()
        };
        MessageRow {
            content: prost::Message::encode_to_vec(&c),
            ..msg(chat, author, id, sent, "Location")
        }
    }

    #[test]
    fn location_requests_keep_each_persons_last_answer_until_its_message_goes() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let (asker, request) = ([1; 16], [9; 16]);
        // Bob declines, then shares live after all: the later answer wins.
        assert!(
            s.decline_location(&asker, &request, &[2; 16], &[7; 16], 100)
                .unwrap()
        );
        s.insert_message(&answer(7, 2, 20, 200, 900), true).unwrap();
        // Cara sends where she is; an older decline arriving late changes nothing.
        s.insert_message(&answer(7, 3, 30, 300, 0), true).unwrap();
        assert!(
            !s.decline_location(&asker, &request, &[3; 16], &[7; 16], 250)
                .unwrap()
        );
        let r = s.location_replies(&asker, &request).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(
            (r[0].responder, r[0].answer, r[0].reply),
            ([2; 16], LocationAnswer::Live, Some([20; 16]))
        );
        assert_eq!(
            (r[1].responder, r[1].answer, r[1].reply),
            ([3; 16], LocationAnswer::Place, Some([30; 16]))
        );
        // Cara deletes her answer for everyone: it answers nothing.
        s.delete_message(&[3; 16], &[30; 16]).unwrap();
        assert_eq!(s.location_replies(&asker, &request).unwrap().len(), 1);
        // Clearing the chat clears the answers in it.
        s.clear_chat(&[7; 16]).unwrap();
        assert_eq!(s.location_replies(&asker, &request).unwrap(), Vec::new());
    }

    #[test]
    fn live_locations_move_forward_only_while_they_last_and_go_with_their_message() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&dir.path().join("db"), &[7; 32]).unwrap();
        let t0 = 1_800_000_000_000;
        // An hour's share, and a plain place (no live row).
        s.insert_message(&live(1, 2, 3, t0, t0 + 500, 3_600), true)
            .unwrap();
        s.insert_message(&live(1, 2, 4, t0, t0, 0), true).unwrap();
        assert_eq!(s.live_location(&[2; 16], &[4; 16]).unwrap(), None);
        let row = s.live_location(&[2; 16], &[3; 16]).unwrap().unwrap();
        assert_eq!((row.counter, row.ends_ms), (0, t0 + 3_600_000));
        assert_eq!(s.live_locations_in(&[1; 16], t0 + 1).unwrap().len(), 1);
        assert_eq!(s.live_locations_by(&[2; 16], t0 + 1).unwrap().len(), 1);

        let up = |s: &Store, counter, lat, stop, at| {
            s.update_live_location(&[2; 16], &[3; 16], lat, 1, 5, counter, stop, at)
                .unwrap()
        };
        assert!(up(&s, 2, 444_300_000, false, t0 + 60_000));
        // An older or repeated update changes nothing.
        assert!(!up(&s, 1, 0, false, t0 + 61_000));
        assert!(!up(&s, 2, 0, false, t0 + 61_000));
        let row = s.live_location(&[2; 16], &[3; 16]).unwrap().unwrap();
        assert_eq!((row.lat_e7, row.counter), (444_300_000, 2));
        // Past its end nothing moves it, and it no longer counts as running.
        assert!(!up(&s, 9, 1, false, t0 + 3_600_000));
        assert_eq!(
            s.live_locations_in(&[1; 16], t0 + 3_600_000).unwrap(),
            Vec::new()
        );
        // Stopping ends it at once.
        s.insert_message(&live(1, 2, 5, t0, t0, 900), true).unwrap();
        assert!(
            s.update_live_location(&[2; 16], &[5; 16], 1, 1, 0, 1, true, t0 + 10)
                .unwrap()
        );
        assert_eq!(
            s.live_location(&[2; 16], &[5; 16])
                .unwrap()
                .unwrap()
                .ends_ms,
            t0 + 10
        );
        // A sender's clock far ahead can't stretch a share past its length from arrival.
        s.insert_message(&live(1, 2, 6, t0 + 86_400_000, t0, 900), true)
            .unwrap();
        assert_eq!(
            s.live_location(&[2; 16], &[6; 16])
                .unwrap()
                .unwrap()
                .ends_ms,
            t0 + 900_000
        );
        // Deleting the message deletes the share.
        s.delete_message(&[2; 16], &[3; 16]).unwrap();
        assert_eq!(s.live_location(&[2; 16], &[3; 16]).unwrap(), None);
        s.clear_chat(&[1; 16]).unwrap();
        assert_eq!(s.live_location(&[2; 16], &[6; 16]).unwrap(), None);
    }

    #[test]
    fn only_a_new_profile_key_asks_for_a_new_profile() {
        let s = Store::memory(&[1; 32]).unwrap();
        s.set_accepted(&[7; 16]).unwrap();
        assert!(s.set_profile_key(&[7; 16], &[1; 32]).unwrap());
        assert!(!s.set_profile_key(&[7; 16], &[1; 32]).unwrap());
        assert!(s.set_profile_key(&[7; 16], &[2; 32]).unwrap());
        assert_eq!(*s.profile_key(&[7; 16]).unwrap().unwrap(), [2; 32]);
    }

    #[test]
    fn the_file_is_encrypted_and_a_wrong_key_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        {
            let mut s = Store::open(&path, &[7; 32]).unwrap();
            s.insert_message(&msg(1, 2, 3, 10, "a very findable secret phrase"), true)
                .unwrap();
        }
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"secret"));
        assert!(!raw.starts_with(b"SQLite format 3"));
        assert_eq!(Store::open(&path, &[8; 32]).unwrap_err(), Error::Locked);
        let s = Store::open(&path, &[7; 32]).unwrap();
        assert_eq!(s.search("findable", 10).unwrap().len(), 1);
        drop(s);
    }

    #[test]
    fn one_kept_file_goes_and_says_what_it_freed() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let m = msg(1, 2, 3, 10, "");
        s.insert_message(&m, true).unwrap();
        s.put_file(&m.author, &m.id, 0, &[5; 300]).unwrap();
        s.put_file(&m.author, &m.id, 1, &[6; 40]).unwrap();
        assert_eq!(s.file_index().unwrap().len(), 2);
        assert_eq!(s.drop_file(&m.author, &m.id, 0).unwrap(), 300);
        assert_eq!(s.drop_file(&m.author, &m.id, 0).unwrap(), 0);
        let left = s.file_index().unwrap();
        assert_eq!((left.len(), left[0].idx, left[0].bytes), (1, 1, 40));
        assert!(s.message(&m.author, &m.id).unwrap().is_some());
    }

    #[test]
    fn security_lines_are_kept_per_chat_and_go_with_it() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let (chat, other) = ([3; 16], [4; 16]);
        // three unexplained refusals within a day tell the user, then not again for a
        // week; a sealed send starts the count again.
        assert!(!s.note_sealed_refusal(&chat, 1_000).unwrap());
        assert!(!s.note_sealed_refusal(&chat, 2_000).unwrap());
        s.clear_sealed_refusals(&chat).unwrap();
        assert!(!s.note_sealed_refusal(&chat, 3_000).unwrap());
        assert!(!s.note_sealed_refusal(&chat, 4_000).unwrap());
        assert!(
            s.note_sealed_refusal(&chat, 5_000).unwrap(),
            "the third tells"
        );
        for at in [6_000, 7_000, 8_000] {
            assert!(
                !s.note_sealed_refusal(&chat, at).unwrap(),
                "not again within a week"
            );
        }
        let later = 5_000 + 7 * 86_400_000;
        assert!(
            !s.note_sealed_refusal(&chat, later).unwrap(),
            "an old count starts again"
        );
        assert!(!s.note_sealed_refusal(&chat, later + 1).unwrap());
        assert!(
            s.note_sealed_refusal(&chat, later + 2).unwrap(),
            "a week on, told again"
        );
        s.add_chat_notice(&chat, 10, 1, 2).unwrap();
        s.add_chat_notice(&chat, 20, 2, 0).unwrap();
        s.add_chat_notice(&other, 15, 1, 1).unwrap();
        assert_eq!(
            s.chat_notices(&chat, 0).unwrap(),
            [(10, 1, 2, Vec::new()), (20, 2, 0, Vec::new())]
        );
        assert_eq!(s.chat_notices(&chat, 11).unwrap(), [(20, 2, 0, Vec::new())]);
        s.add_chat_notice_by(&chat, 30, 5, 86_400, &[7; 16])
            .unwrap();
        assert_eq!(
            s.chat_notices(&chat, 25).unwrap(),
            [(30, 5, 86_400, vec![7; 16])]
        );
        // The newest 100 stay.
        for at in 100..250 {
            s.add_chat_notice(&chat, at, 1, 1).unwrap();
        }
        let kept = s.chat_notices(&chat, 0).unwrap();
        assert_eq!(kept.len(), 100);
        assert_eq!(kept.first().map(|k| k.0), Some(150));
        s.clear_chat(&chat).unwrap();
        assert_eq!(s.chat_notices(&chat, 0).unwrap(), []);
        assert_eq!(s.chat_notices(&other, 0).unwrap().len(), 1);
    }

    #[test]
    fn read_of_lists_what_was_read_from_one_author() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let me = [9; 16];
        let mut row = msg(5, 5, 1, 10, "hi");
        row.status = Status::Delivered;
        s.insert_message(&row, true).unwrap();
        let mut other = msg(5, 5, 2, 20, "there");
        other.status = Status::Delivered;
        s.insert_message(&other, true).unwrap();
        // Nothing read yet: nothing held back.
        assert_eq!(
            s.read_of(&[5; 16], &[5; 16]).unwrap(),
            Vec::<[u8; 16]>::new()
        );
        s.mark_read(&[5; 16], &me).unwrap();
        let mut read = s.read_of(&[5; 16], &[5; 16]).unwrap();
        read.sort_unstable();
        assert_eq!(read, [[1; 16], [2; 16]]);
        // Another author's chat isn't counted.
        assert_eq!(
            s.read_of(&[6; 16], &[6; 16]).unwrap(),
            Vec::<[u8; 16]>::new()
        );
    }

    #[test]
    fn requests_are_accepted_once_written_to_and_old_accounts_stay_accepted() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let (stranger, friend) = ([5; 16], [6; 16]);
        assert!(!s.is_accepted(&stranger).unwrap());
        // A key pinned on first sight does not accept anyone.
        s.pin_account(&stranger, &[9; 32]).unwrap();
        assert!(!s.is_accepted(&stranger).unwrap());
        s.set_accepted(&stranger).unwrap();
        assert!(s.is_accepted(&stranger).unwrap());
        // ...and keeps the pinned key.
        assert!(s.pin_account(&stranger, &[9; 32]).unwrap());
        // A store from before schema 8: every account it knew counts as accepted.
        s.pin_account(&friend, &[8; 32]).unwrap();
        s.db.execute_batch(
            "UPDATE accounts SET accepted = 0;
             ALTER TABLE accounts DROP COLUMN accepted;
             ALTER TABLE receipts DROP COLUMN delivered_ms;
             ALTER TABLE receipts DROP COLUMN read_ms;
             ALTER TABLE receipts DROP COLUMN played_ms;
             INSERT INTO receipts (author, id, account, level, ms) VALUES (x'01', x'02', x'03', 3, 77);
             DROP TABLE pending_media;
             DROP TABLE rsvps;
             DROP TABLE chat_notices;
             DROP TABLE live_locations;
             DROP TABLE location_replies;
             DROP TABLE map_tiles;
             ALTER TABLE messages DROP COLUMN sent_as;
             DROP TABLE sealed_refusals;
             DROP TABLE audiences;
             PRAGMA user_version = 7;",
        )
        .unwrap();
        s.migrate().unwrap();
        assert!(s.is_accepted(&friend).unwrap() && s.is_accepted(&stranger).unwrap());
        let n: i64 =
            s.db.query_row("SELECT read_ms FROM receipts WHERE ms = 77", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(n, 77);
    }

    #[test]
    fn a_store_at_16_gains_the_later_pack_columns() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        s.db.execute_batch(
            "ALTER TABLE draft_packs DROP COLUMN kind;
             ALTER TABLE draft_items DROP COLUMN shortcodes;
             ALTER TABLE draft_items DROP COLUMN width;
             ALTER TABLE draft_items DROP COLUMN height;
             ALTER TABLE draft_items DROP COLUMN sound;
             ALTER TABLE draft_items DROP COLUMN duration_ms;
             ALTER TABLE saved_stickers DROP COLUMN sound;
             PRAGMA user_version = 16;",
        )
        .unwrap();
        s.migrate().unwrap();
        s.migrate().unwrap();
        let version: i64 =
            s.db.query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
        assert_eq!(version, SCHEMA);
        s.create_draft(
            &[3; 16],
            songbird_content::pack::Kind::Emoticons,
            "Faces",
            "",
            1,
        )
        .unwrap();
        let d = s.draft(&[3; 16]).unwrap().unwrap();
        assert_eq!(d.kind, songbird_content::pack::Kind::Emoticons);
    }

    #[test]
    fn a_store_from_the_sticker_steps_gains_main_steps_16_to_18() {
        // The sticker work numbered its steps 16 to 19 before main's 16 (map tiles), 17
        // (sealed sends) and 18 (group audiences) were merged; such a store reaches 20 with all.
        let mut s = Store::memory(&[1; 32]).unwrap();
        s.db.execute_batch(
            "DROP TABLE map_tiles;
             DROP TABLE sealed_refusals;
             DROP TABLE audiences;
             ALTER TABLE messages DROP COLUMN sent_as;
             PRAGMA user_version = 19;",
        )
        .unwrap();
        s.migrate().unwrap();
        let has = |sql: &str| -> bool { s.db.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert!(has(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'audiences')"
        ));
        assert!(has(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'map_tiles')"
        ));
        assert!(has(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'sealed_refusals')"
        ));
        assert!(has(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('messages') WHERE name = 'sent_as')"
        ));
        let version: i64 =
            s.db.query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
        assert_eq!(version, SCHEMA);
    }

    #[test]
    fn a_store_from_main_step_18_gains_the_sticker_tables() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        s.db.execute_batch(
            "DROP TABLE saved_stickers;
             DROP TABLE draft_items;
             DROP TABLE draft_packs;
             DROP TABLE reaction_art;
             ALTER TABLE packs DROP COLUMN token;
             PRAGMA user_version = 18;",
        )
        .unwrap();
        s.migrate().unwrap();
        let has = |sql: &str| -> bool { s.db.query_row(sql, [], |r| r.get(0)).unwrap() };
        for table in [
            "saved_stickers",
            "draft_packs",
            "draft_items",
            "reaction_art",
        ] {
            assert!(has(&format!(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = '{table}')"
            )));
        }
        assert!(has(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('packs') WHERE name = 'token')"
        ));
        let version: i64 =
            s.db.query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
        assert_eq!(version, SCHEMA);
    }

    #[test]
    fn reactions_come_in_the_order_they_arrived() {
        let s = Store::memory(&[1; 32]).unwrap();
        let (author, id) = ([2; 16], [3; 16]);
        let (ana, bo, cy) = ([4; 16], [5; 16], [6; 16]);
        // Each reactor's counter is their own: Cy's 1 arrives after Ana's 9.
        s.react(&author, &id, &ana, "👍", 9).unwrap();
        s.react(&author, &id, &bo, "❤️", 5).unwrap();
        s.react(&author, &id, &cy, "👍", 1).unwrap();
        let order = |s: &Store| -> Vec<[u8; 16]> {
            s.reactions(&author, &id)
                .unwrap()
                .into_iter()
                .map(|r| r.0)
                .collect()
        };
        assert_eq!(order(&s), vec![ana, bo, cy]);
        // Ana changing hers makes it the newest; a stale one changes nothing.
        s.react(&author, &id, &ana, "😂", 10).unwrap();
        s.react(&author, &id, &bo, "😮", 4).unwrap();
        assert_eq!(order(&s), vec![bo, cy, ana]);
    }

    #[test]
    fn previously_uncovered_tiles_refresh_before_offline_map_data() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let keys = [(14, 1, 1), (14, 1, 2), (14, 2, 1)];
        let rows = [
            (
                keys[0],
                MapTileRow {
                    known: true,
                    body: vec![1],
                },
            ),
            (
                keys[1],
                MapTileRow {
                    known: true,
                    body: Vec::new(),
                },
            ),
            (
                keys[2],
                MapTileRow {
                    known: false,
                    body: Vec::new(),
                },
            ),
        ];
        s.put_map_tiles(&rows, 1_000, 10_000).unwrap();
        let look = |now| {
            s.map_tiles(&keys, 0, now)
                .unwrap()
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>()
        };
        assert_eq!(look(1_000 + 3_600_000), [true, true, true]);
        assert_eq!(look(1_001 + 3_600_000), [true, false, false]);
    }

    #[test]
    fn map_tiles_are_kept_fresh_and_trimmed_least_used_first() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let t = |n: usize| MapTileRow {
            known: true,
            body: vec![7; n],
        };
        let sea = MapTileRow {
            known: false,
            body: Vec::new(),
        };
        s.put_map_tiles(
            &[((14, 1, 1), t(936)), ((14, 1, 2), sea.clone())],
            1_000,
            10_000,
        )
        .unwrap();
        let got = s
            .map_tiles(&[(14, 1, 1), (14, 1, 2), (14, 9, 9)], 0, 2_000)
            .unwrap();
        assert_eq!(got, vec![Some(t(936)), Some(sea), None]);
        // Fetched before the freshness line: asked again.
        assert_eq!(
            s.map_tiles(&[(14, 1, 1)], 1_001, 2_000).unwrap(),
            vec![None]
        );
        // (14, 1, 1) was used at 2,000, (14, 1, 2) too; a third tile used later passes the
        // cap of 2,000 bytes (1,000 + 64 + 1,000): trimmed to 1,500, least used first.
        s.map_tiles(&[(14, 1, 2)], 0, 3_000).unwrap();
        s.put_map_tiles(&[((14, 5, 5), t(936))], 4_000, 2_000)
            .unwrap();
        let got = s
            .map_tiles(&[(14, 1, 1), (14, 1, 2), (14, 5, 5)], 0, 5_000)
            .unwrap();
        assert_eq!(
            got.iter().map(Option::is_some).collect::<Vec<_>>(),
            [false, true, true]
        );
    }

    #[test]
    fn receipt_times_keep_each_level() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let m = msg(1, 2, 3, 10, "hello");
        s.insert_message(&m, false).unwrap();
        let bob = [4; 16];
        s.receipt(&m.author, &m.id, &bob, Status::Delivered, 100, 1)
            .unwrap();
        s.receipt(&m.author, &m.id, &bob, Status::Read, 200, 1)
            .unwrap();
        // A late, lower receipt changes nothing.
        s.receipt(&m.author, &m.id, &bob, Status::Delivered, 300, 1)
            .unwrap();
        let t = s.receipt_times(&m.author, &m.id).unwrap();
        assert_eq!(
            t,
            vec![ReceiptTimes {
                account: bob,
                level: Status::Read,
                delivered_ms: Some(100),
                read_ms: Some(200),
                played_ms: None,
            }]
        );
        // Read first (its delivery never told): delivered then too.
        let carol = [5; 16];
        s.receipt(&m.author, &m.id, &carol, Status::Read, 400, 2)
            .unwrap();
        let c = s
            .receipt_times(&m.author, &m.id)
            .unwrap()
            .into_iter()
            .find(|r| r.account == carol)
            .unwrap();
        assert_eq!((c.delivered_ms, c.read_ms), (Some(400), Some(400)));
    }

    #[test]
    fn deleting_a_chat_leaves_the_others() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let gone = msg(1, 9, 1, 10, "from a stranger");
        let kept = msg(2, 8, 2, 11, "from a friend");
        s.insert_message(&gone, true).unwrap();
        s.insert_message(&kept, true).unwrap();
        s.receipt(&gone.author, &gone.id, &[3; 16], Status::Read, 5, 1)
            .unwrap();
        s.clear_chat(&[1; 16]).unwrap();
        assert_eq!(s.chats().unwrap().len(), 2);
        assert!(s.message(&gone.author, &gone.id).unwrap().is_none());
        s.delete_chat(&[1; 16]).unwrap();
        let chats = s.chats().unwrap();
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].id, [2; 16]);
        assert!(s.message(&gone.author, &gone.id).unwrap().is_none());
        assert!(s.message(&kept.author, &kept.id).unwrap().is_some());
        assert_eq!(s.receipt_times(&gone.author, &gone.id).unwrap(), Vec::new());
        s.delete_message(&kept.author, &kept.id).unwrap();
        assert!(s.message(&kept.author, &kept.id).unwrap().is_none());
    }

    #[test]
    fn messages_are_stored_once_and_status_only_moves_forward() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let m = msg(1, 2, 3, 10, "hello");
        assert!(s.insert_message(&m, false).unwrap());
        assert!(!s.insert_message(&m, false).unwrap());
        assert!(s.advance(&m.author, &m.id, Status::Sent).unwrap());
        assert!(s.advance(&m.author, &m.id, Status::Read).unwrap());
        assert!(!s.advance(&m.author, &m.id, Status::Delivered).unwrap());
        assert_eq!(
            s.message(&m.author, &m.id).unwrap().unwrap().status,
            Status::Read
        );
        let f = msg(1, 2, 4, 11, "x");
        s.insert_message(&f, false).unwrap();
        // A send that fails shows as failed (it stayed "Sending" for good before), may
        // be retried, and a sent message never becomes failed.
        assert!(s.advance(&f.author, &f.id, Status::Failed).unwrap());
        assert_eq!(
            s.message(&f.author, &f.id).unwrap().unwrap().status,
            Status::Failed
        );
        assert!(!s.advance(&f.author, &f.id, Status::Failed).unwrap());
        assert!(s.advance(&f.author, &f.id, Status::Sending).unwrap());
        assert!(s.advance(&f.author, &f.id, Status::Sent).unwrap());
        assert!(!s.advance(&f.author, &f.id, Status::Failed).unwrap());
    }

    #[test]
    fn early_receipts_require_a_linked_account_and_matching_direct_chat() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let me = [8; 16];
        let peer = [1; 16];
        let wrong = [9; 16];
        assert!(s.pin_account(&me, &[2; 32]).unwrap());
        s.set_devices(&me, 1, &[([4; 16], [5; 32])]).unwrap();
        s.direct_receipts(&me, &peer, &[vec![1; 16]], Status::Read, 1)
            .unwrap();
        s.set_devices(&me, 2, &[([4; 16], [5; 32]), ([6; 16], [7; 32])])
            .unwrap();
        s.direct_receipts(&me, &wrong, &[vec![2; 16]], Status::Read, 2)
            .unwrap();
        s.direct_receipts(
            &me,
            &peer,
            &[vec![3; 16], vec![4; 16]],
            Status::Delivered,
            3,
        )
        .unwrap();
        s.direct_receipts(&me, &peer, &[vec![3; 16]], Status::Read, 4)
            .unwrap();
        for (id, now, expected) in [
            (1, 5, Status::Sent),
            (2, 5, Status::Sent),
            (3, 5, Status::Read),
            (4, 60_004, Status::Sent),
        ] {
            let mut row = msg(1, 8, id, now, "test");
            row.status = Status::Sent;
            assert!(s.insert_transcript(&mut row).unwrap());
            assert!(!s.insert_transcript(&mut row).unwrap());
            assert_eq!(row.status, expected);
            assert_eq!(s.message(&me, &row.id).unwrap().unwrap().status, expected);
        }
        let times = s.receipt_times(&me, &[3; 16]).unwrap();
        assert_eq!(times.len(), 1);
        assert_eq!(times[0].delivered_ms, Some(3));
        assert_eq!(times[0].read_ms, Some(4));
        assert!(
            s.direct_receipts(&me, &wrong, &[vec![1; 16]], Status::Read, 6)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn unmatched_receipts_are_bounded_and_expire_with_other_temporary_rows() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let me = [8; 16];
        assert!(s.pin_account(&me, &[2; 32]).unwrap());
        s.set_devices(&me, 2, &[([4; 16], [5; 32]), ([6; 16], [7; 32])])
            .unwrap();
        let count = |s: &Store| -> usize {
            s.db.query_row("SELECT count(*) FROM early_receipts", [], |r| r.get(0))
                .unwrap()
        };
        let ids: Vec<_> = (0..512_u128).map(|id| id.to_be_bytes().to_vec()).collect();
        for peer in 1..=4 {
            s.direct_receipts(&me, &[peer; 16], &ids, Status::Read, 1)
                .unwrap();
        }
        assert_eq!(count(&s), 1536);
        s.delete_chat(&[4; 16]).unwrap();
        assert_eq!(count(&s), 1024);
        s.purge_expired(60_002).unwrap();
        assert_eq!(count(&s), 0);
    }

    #[test]
    fn read_sync_is_exact_once_and_cannot_promote_our_own_messages() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let me = [8; 16];
        let mut source = Store::memory(&[2; 32]).unwrap();
        for row in [
            msg(1, 9, 1, 1, "first"),
            msg(1, 8, 2, 2, "own"),
            msg(1, 7, 3, 3, "missing"),
        ] {
            source.insert_message(&row, true).unwrap();
            if row.author != [7; 16] {
                s.insert_message(&row, row.author != me).unwrap();
            }
        }
        source.read_and_queue(&[1; 16], &[0; 16], Some(4)).unwrap();
        let (_, batch) = source.next_reads().unwrap().unwrap();
        assert_eq!(batch.marks.len(), 3);
        s.insert_message(&msg(1, 9, 4, 5, "later"), true).unwrap();
        assert!(s.apply_reads(&me, &batch).unwrap());
        assert!(!s.apply_reads(&me, &batch).unwrap());
        assert_eq!(s.chats().unwrap()[0].unread, 1);
        assert_eq!(
            s.message(&me, &[2; 16]).unwrap().unwrap().status,
            Status::Sending
        );
        assert!(!s.reads_waiting().unwrap());
    }

    #[test]
    fn read_queue_is_batched_replayable_and_follows_local_deletion() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        for i in 0..513u64 {
            let mut row = msg(1, 9, 1, i, "batch");
            row.id[..8].copy_from_slice(&i.to_be_bytes());
            s.insert_message(&row, true).unwrap();
        }
        s.read_and_queue(&[1; 16], &[0; 16], Some(999)).unwrap();
        let (end, batch) = s.next_reads().unwrap().unwrap();
        assert_eq!(batch.marks.len(), 512);
        assert_eq!(s.next_reads().unwrap().unwrap().1, batch);
        s.finish_reads(end).unwrap();
        assert_eq!(s.next_reads().unwrap().unwrap().1.marks.len(), 1);
        s.delete_chat(&[1; 16]).unwrap();
        assert!(!s.reads_waiting().unwrap());
    }

    #[test]
    fn chats_pages_search_and_read_marks() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        for i in 0..5u8 {
            s.insert_message(
                &msg(1, 9, i, u64::from(i) * 10, &format!("hello number {i}")),
                true,
            )
            .unwrap();
        }
        s.insert_message(&msg(2, 8, 50, 1, "Bună ziua"), true)
            .unwrap();
        let chats = s.chats().unwrap();
        assert_eq!(chats.len(), 2);
        assert_eq!(chats[0].unread, 5);
        assert_eq!(chats[0].preview, "hello number 4");
        let page = s.messages(&[1; 16], Some(30), 2).unwrap();
        assert_eq!(page.iter().map(|m| m.id[0]).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(s.search("buna", 10).unwrap().len(), 1, "diacritics folded");
        assert_eq!(
            s.search("number \"", 10).unwrap().len(),
            5,
            "input is never FTS syntax"
        );
        s.apply_edit(&page[0], "edited", 1).unwrap();
        assert_eq!(s.search("edited", 10).unwrap().len(), 1);
        assert_eq!(s.mark_read(&[1; 16], &[0; 16]).unwrap().len(), 5);
        assert_eq!(
            s.chats()
                .unwrap()
                .iter()
                .find(|c| c.id == [1; 16])
                .unwrap()
                .unread,
            0
        );
    }

    #[test]
    fn receipts_take_the_lowest_level_of_every_recipient() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let m = msg(1, 2, 3, 10, "x");
        s.insert_message(&m, false).unwrap();
        s.advance(&m.author, &m.id, Status::Sent).unwrap();
        s.receipt(&m.author, &m.id, &[5; 16], Status::Read, 1, 2)
            .unwrap();
        assert_eq!(
            s.message(&m.author, &m.id).unwrap().unwrap().status,
            Status::Sent
        );
        s.receipt(&m.author, &m.id, &[6; 16], Status::Delivered, 2, 2)
            .unwrap();
        assert_eq!(
            s.message(&m.author, &m.id).unwrap().unwrap().status,
            Status::Delivered
        );
        s.receipt(&m.author, &m.id, &[6; 16], Status::Read, 3, 2)
            .unwrap();
        assert_eq!(
            s.message(&m.author, &m.id).unwrap().unwrap().status,
            Status::Read
        );
    }

    #[test]
    fn group_ticks_wait_for_the_audience_and_not_for_who_left_or_joined() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let m = msg(9, 2, 3, 10, "x");
        let (ana, ben, cy, dee) = ([5; 16], [6; 16], [7; 16], [8; 16]);
        s.insert_message(&m, false).unwrap();
        s.advance(&m.author, &m.id, Status::Sent).unwrap();
        // Sent to Ana, Ben and Cy (the author's own account is never waited for).
        s.set_audience(&m.author, &m.id, &[m.author, ana, ben, cy])
            .unwrap();
        let status = |s: &Store| s.message(&m.author, &m.id).unwrap().unwrap().status;
        let members = [m.author, ana, ben, cy, dee];
        s.group_receipt(&m.author, &m.id, &ana, Status::Read, 1, &members)
            .unwrap();
        s.group_receipt(&m.author, &m.id, &ben, Status::Delivered, 2, &members)
            .unwrap();
        assert_eq!(status(&s), Status::Sent, "cy hasn't answered");
        // Dee joined later: not waited for.
        s.group_receipt(&m.author, &m.id, &cy, Status::Delivered, 3, &members)
            .unwrap();
        assert_eq!(status(&s), Status::Delivered);
        s.group_receipt(&m.author, &m.id, &ben, Status::Read, 4, &members)
            .unwrap();
        assert_eq!(status(&s), Status::Delivered, "cy hasn't read it");
        // Cy leaves: read by everyone still there.
        s.settle_group_message(&m.author, &m.id, &[m.author, ana, ben, dee])
            .unwrap();
        assert_eq!(status(&s), Status::Read);
        assert_eq!(
            s.unsettled(&m.chat, &m.author, 10).unwrap(),
            Vec::<[u8; 16]>::new()
        );
        // Message info: each who answered, once.
        assert_eq!(s.receipt_times(&m.author, &m.id).unwrap().len(), 3);
        s.delete_chat(&m.chat).unwrap();
        let left: i64 =
            s.db.query_row("SELECT count(*) FROM audiences", [], |r| r.get(0))
                .unwrap();
        assert_eq!(left, 0, "the audience goes with its chat");
    }

    #[test]
    fn delayed_transcripts_require_unchanged_unexpired_content() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let m = msg(1, 2, 3, 10, "hello");
        s.insert_message(&m, false).unwrap();
        s.queue_transcript(&m.chat, &m.id, &[7; 32], 11, &m.content)
            .unwrap();
        s.set_content(&m.author, &m.id, b"changed").unwrap();
        assert!(s.next_transcript(&m.author, 12).unwrap().is_none());
        s.queue_transcript(&m.chat, &m.id, &[7; 32], 11, b"changed")
            .unwrap();
        s.db.execute("UPDATE messages SET expires_ms=12", [])
            .unwrap();
        assert!(s.next_transcript(&m.author, 12).unwrap().is_none());
    }

    #[test]
    fn delayed_transcripts_do_not_keep_deleted_content_or_cross_chats() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let m = msg(1, 2, 3, 10, "hello");
        s.insert_message(&m, false).unwrap();
        s.queue_transcript(&m.chat, &m.id, &[7; 32], 11, &m.content)
            .unwrap();
        assert!(s.next_transcript(&[4; 16], 12).unwrap().is_none());
        s.queue_transcript(&m.chat, &m.id, &[7; 32], 11, &m.content)
            .unwrap();
        assert!(s.next_transcript(&m.author, 60012).unwrap().is_none());
        s.queue_transcript(&m.chat, &m.id, &[7; 32], 11, &m.content)
            .unwrap();
        let (row, key) = s.next_transcript(&m.author, 12).unwrap().unwrap();
        assert_eq!(row, m);
        assert_eq!(*key, [7; 32]);
        assert!(s.next_transcript(&m.author, 13).unwrap().is_some());
        s.finish_transcript(&m.id).unwrap();
        assert!(s.next_transcript(&m.author, 12).unwrap().is_none());
        s.queue_transcript(&m.chat, &m.id, &[7; 32], 11, &m.content)
            .unwrap();
        s.mark_deleted(&m.author, &m.id).unwrap();
        assert!(s.next_transcript(&m.author, 12).unwrap().is_none());
    }

    #[test]
    fn deferred_proofs_keep_only_the_latest_hash_and_rotate_retries() {
        let s = Store::memory(&[1; 32]).unwrap();
        s.queue_proof(&[1; 16], &[3; 32]).unwrap();
        s.queue_proof(&[2; 16], &[4; 32]).unwrap();
        s.queue_proof(&[1; 16], &[5; 32]).unwrap();
        assert_eq!(s.next_proof().unwrap(), Some(([1; 16], [5; 32])));
        s.finish_proof(&[1; 16], true).unwrap();
        assert_eq!(s.next_proof().unwrap(), Some(([2; 16], [4; 32])));
        s.finish_proof(&[2; 16], false).unwrap();
        assert_eq!(s.next_proof().unwrap(), Some(([1; 16], [5; 32])));
        s.finish_proof(&[1; 16], false).unwrap();
        assert_eq!(s.next_proof().unwrap(), None);
    }

    #[test]
    fn identities_pin_and_device_lists_never_roll_back() {
        let s = Store::memory(&[1; 32]).unwrap();
        let a = [1u8; 16];
        assert!(s.pin_account(&a, &[2; 32]).unwrap());
        assert!(s.pin_account(&a, &[2; 32]).unwrap());
        assert!(!s.pin_account(&a, &[3; 32]).unwrap());
        s.set_devices(&a, 2, &[([4; 16], [5; 32]), ([6; 16], [7; 32])])
            .unwrap();
        assert_eq!(
            s.set_devices(&a, 3, &[([4; 16], [5; 32])]).unwrap(),
            vec![[6; 16]]
        );
        assert_eq!(s.set_devices(&a, 2, &[]).unwrap_err(), Error::Verify);
        assert_eq!(s.devices(&a).unwrap().len(), 1);
    }

    #[test]
    fn a_stranger_not_answered_yet_is_no_contact() {
        let s = Store::memory(&[1; 32]).unwrap();
        let (stranger, friend) = ([5; 16], [6; 16]);
        for who in [&stranger, &friend] {
            s.pin_account(who, &[9; 32]).unwrap();
            // Their first message brings their profile key.
            assert!(s.set_profile_key(who, &[1; 32]).unwrap());
        }
        s.set_accepted(&friend).unwrap();
        assert_eq!(s.contacts().unwrap(), [friend]);
        s.set_accepted(&stranger).unwrap();
        s.set_blocked(&friend, true).unwrap();
        assert_eq!(s.contacts().unwrap(), [stranger]);
    }

    #[test]
    fn a_message_deleted_for_everyone_leaves_its_proof_but_no_words() {
        let mut s = Store::memory(&[1; 32]).unwrap();
        let m = msg(1, 2, 3, 10, "gone soon");
        s.insert_message(&m, true).unwrap();
        let stamp = Stamp::from_bytes(&[7; 80]);
        s.put_frank(&m.author, &m.id, &stamp, &[8; 32], b"gone soon")
            .unwrap();
        s.mark_deleted(&m.author, &m.id).unwrap();
        let [proof] = s.proofs(&m.author).unwrap().try_into().ok().unwrap();
        assert_eq!((proof.id, proof.stamp), (m.id, stamp));
        assert!(proof.content.is_empty() && proof.franking_key.is_empty());
    }

    #[test]
    fn upgrading_to_libsignal_discards_only_pairwise_chains() {
        let mut store = Store::memory(&[1; 32]).unwrap();
        let local = Local {
            account: [1; 16],
            device: [2; 16],
            identity: X25519Pair::generate().unwrap(),
        };
        store.save_local(&local).unwrap();
        let mut keys = Prekeys::default();
        keys.upload(&local, true, 1, 1).unwrap();
        let mut legacy = keys.encode().unwrap();
        *legacy.first_mut().unwrap() = 1;
        store.put_meta("prekeys", &legacy).unwrap();
        let saved = msg(1, 2, 3, 10, "before upgrade");
        store.insert_message(&saved, false).unwrap();
        store
            .outbox_put(&[1; 16], &[2; 16], &[3; 16], b"pending", 5)
            .unwrap();
        store
            .db
            .execute_batch(
                "INSERT INTO sessions VALUES (zeroblob(16), zeroblob(16), 0, x'01');
            PRAGMA user_version=22;",
            )
            .unwrap();
        store
            .put_frank(
                &saved.author,
                &saved.id,
                &Stamp::from_bytes(&[7; 80]),
                &[8; 32],
                b"a copy",
            )
            .unwrap();
        store.migrate().unwrap();
        assert_eq!(store.proofs(&saved.author).unwrap(), []);
        assert_eq!(store.sessions().unwrap().addresses().count(), 0);
        assert_eq!(
            store.local().unwrap().unwrap().identity.public(),
            local.identity.public()
        );
        assert_eq!(store.prekeys().unwrap().counts(), (1, 1));
        assert_eq!(
            store
                .message(&saved.author, &saved.id)
                .unwrap()
                .unwrap()
                .text,
            saved.text
        );
        assert_eq!(store.outbox().unwrap().len(), 1);
    }

    #[test]
    fn keys_and_sessions_survive_a_reopen() {
        let s = Store::memory(&[1; 32]).unwrap();
        let local = Local {
            account: [1; 16],
            device: [2; 16],
            identity: X25519Pair::generate().unwrap(),
        };
        s.save_local(&local).unwrap();
        let mut p = Prekeys::default();
        p.upload(&local, true, 3, 3).unwrap();
        s.save_prekeys(&p).unwrap();
        assert_eq!(
            s.local().unwrap().unwrap().identity.public(),
            local.identity.public()
        );
        assert_eq!(s.prekeys().unwrap().counts(), (3, 3));
        assert_eq!(s.sessions().unwrap().addresses().count(), 0);
        s.outbox_put(&[1; 16], &[2; 16], &[3; 16], b"c", 5).unwrap();
        assert_eq!(s.outbox().unwrap().len(), 1);
        s.outbox_done(&[1; 16]).unwrap();
        assert_eq!(s.outbox().unwrap().len(), 0);
    }
}

#[cfg(test)]
mod block_tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    #[test]
    fn a_block_before_any_key_does_not_fake_an_identity_change() {
        let s = Store::memory(&[1; 32]).unwrap();
        let a = [9u8; 16];
        s.set_blocked(&a, true).unwrap();
        assert!(s.is_blocked(&a).unwrap());
        assert_eq!(s.account_key(&a).unwrap(), None);
        assert!(s.pin_account(&a, &[3; 32]).unwrap());
        assert!(s.pin_account(&a, &[3; 32]).unwrap());
        assert!(s.is_blocked(&a).unwrap());
        s.set_blocked(&a, false).unwrap();
        assert!(!s.is_blocked(&a).unwrap());
    }
}
