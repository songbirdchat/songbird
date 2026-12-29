//! The chats and messages a device just linked starts with (PROTOCOL §11.10).
//!
//! **On the main phone**, once the signed device list names the new device: a few seconds
//! later, when every sender's server has the new list (so from then on every message reaches
//! the new device by itself), it writes its chats and messages as a one-time backup (§11) under
//! a fresh recovery key, in the single-file form (§11.8), encrypts that as an attachment (§7.1),
//! uploads it for one fetch, and sends its own devices a `HistoryTransfer` naming the new device,
//! the attachment and the key. A message that came in while the new device was linking is in it,
//! so nothing sent at the linking moment is lost to the new device.
//!
//! - It holds no account identity seed and no settings (the new device has the record store's
//!   key from the link, so the synced records follow by themselves), and never a disappearing or
//!   view-once message (a backup never does).
//! - Files go with it while the whole stays under [`MOST`]; past that it goes without them.
//!
//! **On the new device**, once: the archive is downloaded, verified whole (the attachment's
//! digest, then every chunk and the manifest under the one-time key) and merged into the store
//! (a message already here stays as it is).

use std::sync::Arc;
use std::time::Duration;

use songbird_app_core::attachments::{self, FileMeta};
use songbird_app_core::messenger::HistoryArchive;
use songbird_backup_format::{OsRng, RecoveryKey};
use songbird_backup_storage::local::{ArchiveStore, LocalStore, export_archive};
use songbird_backup_storage::run;
use zeroize::Zeroizing;

use crate::actor::Actor;
use crate::backup::{Restored, Snapshot, fetch, import_into, options, refused, write_all};
use crate::core::{CoreError, Session, Shared, item};
use crate::kv;
use crate::net::CoreNet;
use crate::views::Views;
use crate::wire;

/// How long after the list is signed the history is written: longer than the server's device
/// directory takes to tell every node (a second by default), so every message from then on
/// reaches the new device by itself.
const SETTLE: Duration = Duration::from_secs(5);
/// The most an archive may be (the attachment format's cap is higher; the phone holds it in
/// memory to encrypt it).
const MOST: usize = 128 * 1024 * 1024;
/// When a failed send or take is tried again, after the first.
const AGAIN: [u64; 3] = [30, 120, 600];
/// The archive's media type.
const MIME: &str = "application/vnd.songbird.history";

/// What the new device's screens say about the history coming over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryState {
    /// None is coming (this device wasn't just linked, or it is here).
    #[default]
    Idle,
    /// The main phone's history is on its way: this many messages.
    Coming {
        /// How many messages it holds.
        messages: u32,
    },
    /// It came: this many messages were new here.
    Done {
        /// How many were new.
        added: u32,
    },
    /// It couldn't be brought over (after trying again).
    Failed,
}

// ---------------------------------------------------------------------- the main phone

/// Sends the history to `device`, just linked, in the background: after [`SETTLE`], tried
/// again on failure.
pub(crate) fn send_after_link(shared: Arc<Shared>, session: Arc<Session>, device: [u8; 16]) {
    let handle = shared.handle.clone();
    handle.spawn(async move {
        tokio::time::sleep(SETTLE).await;
        let mut waits = AGAIN.iter();
        loop {
            match send(&shared, &session, device).await {
                Ok(n) => {
                    log::info!("history sent to a new device: {n} messages");
                    // Send live own posts separately. They never enter a backup or chat history.
                    if let Ok(Ok(frames)) = session
                        .actor
                        .with(|m| m.store.my_stories(m.local().account, wire::now_ms()))
                        .await
                    {
                        for frame in frames {
                            let _ = session
                                .actor
                                .run(move |m| {
                                    Box::pin(async move { m.sync_own_story(frame.id, false).await })
                                })
                                .await;
                        }
                    }
                    return;
                }
                Err(e) => {
                    log::info!("the history for a new device wasn't sent: {e}");
                    let Some(wait) = waits.next() else { return };
                    tokio::time::sleep(Duration::from_secs(*wait)).await;
                }
            }
        }
    });
}

/// Writes, uploads and announces the history: answers how many messages it holds.
async fn send(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    device: [u8; 16],
) -> Result<u32, CoreError> {
    let key = RecoveryKey::generate(&mut OsRng)
        .map_err(|_| refused("This device couldn't make a key for the history."))?;
    let (mut archive, mut messages) = write(shared, session, &key, true).await?;
    if archive.len() > MOST {
        // Too much with the files: the messages alone.
        (archive, messages) = write(shared, session, &key, false).await?;
    }
    if archive.len() > MOST {
        return Err(refused("There's too much history to send."));
    }
    let meta = FileMeta {
        content_type: MIME.into(),
        ..FileMeta::default()
    };
    let (mut pointer, ciphertext) = attachments::encrypt(&archive, &meta)?;
    drop(archive);
    // One fetch: only the new device takes it; its confirmation deletes the object.
    let id = upload(&session.net, ciphertext).await?;
    pointer.object_id = id.to_vec();
    pointer.uploaded_at_ms = wire::now_ms();
    let secret = Zeroizing::new(*key.secret());
    session
        .actor
        .run(move |m| {
            Box::pin(async move { m.send_history(device, pointer, &secret, messages).await })
        })
        .await??;
    Ok(messages)
}

/// The chats and messages as one archive under `key`, with the files when `media`: the archive
/// and how many messages it holds.
async fn write(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    key: &RecoveryKey,
    media: bool,
) -> Result<(Zeroizing<Vec<u8>>, u32), CoreError> {
    let keys = Arc::new(
        key.derive()
            .map_err(|_| refused("The history's key couldn't be made."))?,
    );
    let vault = shared.vault().ok_or(CoreError::NotReady)?;
    let store_key = vault
        .get_array::<32>(item::STORE_KEY)
        .ok_or(CoreError::NotReady)?;
    let messages = session
        .actor
        .with(|m| m.store.backup_count().unwrap_or(0))
        .await?;
    let chats = shared
        .views
        .chats
        .get()
        .into_iter()
        .map(|c| {
            (
                c.id,
                (
                    c.title,
                    c.state.archived,
                    c.state.pinned,
                    c.state.muted_until,
                ),
            )
        })
        .collect();
    let snap = Snapshot {
        // No account record and no settings: the new device has its account, and the synced
        // records come to it by themselves.
        records: Vec::new(),
        core: Some((shared.store_path(), store_key)),
        chats,
        media,
        total: messages,
    };
    let archive = archive(shared.data_dir(), keys, snap).await?;
    Ok((archive, messages))
}

/// Writes `snap` under `keys` as one archive, through a folder in `base` that is gone after.
async fn archive(
    base: &std::path::Path,
    keys: Arc<songbird_backup_format::BackupKeys>,
    snap: Snapshot,
) -> Result<Zeroizing<Vec<u8>>, CoreError> {
    let dir = base.join(format!("history-{}", wire::hex(&wire::random::<8>())));
    let file = dir.with_extension("sbx");
    let result = async {
        let local = Arc::new(LocalStore::new(&dir));
        let store: Arc<dyn songbird_backup_storage::BackupStore> = local.clone();
        let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
        run::backup(store, keys, None, options(), move |w| {
            write_all(w, snap, &done)
        })
        .await
        .map_err(|e| {
            log::info!("the history wasn't written: {e}");
            refused("The history couldn't be written.")
        })?;
        export_archive(local.as_ref(), &file)
            .await
            .map_err(|_| refused("The history couldn't be written."))?;
        let bytes = tokio::fs::read(&file)
            .await
            .map_err(|_| refused("The history couldn't be read back."))?;
        Ok::<_, CoreError>(Zeroizing::new(bytes))
    }
    .await;
    // Nothing of it stays behind.
    let _ = tokio::fs::remove_dir_all(&dir).await;
    let _ = tokio::fs::remove_file(&file).await;
    result
}

/// Opens and verifies an archive under `secret`, through a file in `base` that is gone after.
async fn open(
    base: &std::path::Path,
    bytes: &[u8],
    secret: [u8; 32],
) -> Result<Restored, CoreError> {
    tokio::fs::create_dir_all(base)
        .await
        .map_err(|_| refused("The history couldn't be kept while it is read."))?;
    let file = base.join(format!("history-{}.sbx", wire::hex(&wire::random::<8>())));
    let result = async {
        tokio::fs::write(&file, bytes)
            .await
            .map_err(|_| refused("The history couldn't be kept while it is read."))?;
        let store = ArchiveStore::open_file(&file)
            .await
            .map_err(|_| refused("The history isn't readable."))?;
        let keys = Arc::new(
            RecoveryKey::from_secret(secret)
                .derive()
                .map_err(|_| refused("The history's key isn't valid."))?,
        );
        let (restored, _) = fetch(Arc::new(store), keys, None).await.map_err(|e| {
            log::info!("the history didn't verify: {e}");
            refused("The history didn't verify.")
        })?;
        Ok::<_, CoreError>(restored)
    }
    .await;
    let _ = tokio::fs::remove_file(&file).await;
    result
}

/// Merges a verified history into `store`: answers how many messages were new here. What is
/// here already stays as it is.
/// Answers how many messages were new here, and the accounts whose profile keys came with it.
fn merge(
    store: &mut songbird_app_core::store::Store,
    restored: &Restored,
) -> songbird_app_core::Result<(u32, Vec<[u8; 16]>)> {
    let before = store.backup_count()?;
    let fresh = import_into(store, &restored.records, &restored.media)?;
    Ok((store.backup_count()?.saturating_sub(before), fresh))
}

/// Uploads `ciphertext` for one fetch, off the actor: answers its object ID.
async fn upload(net: &CoreNet, ciphertext: Vec<u8>) -> Result<[u8; 32], CoreError> {
    let net = net.clone();
    let handle = tokio::runtime::Handle::current();
    let h = handle.clone();
    Ok(handle
        .spawn_blocking(move || {
            h.block_on(async move { attachments::upload(&net, &ciphertext, 1).await })
        })
        .await
        .map_err(|_| CoreError::Stopped(crate::actor::Stopped))??)
}

// ---------------------------------------------------------------------- the new device

/// What taking the history needs, from the delivery connection.
#[derive(Clone)]
pub(crate) struct Taker {
    pub(crate) actor: Actor,
    pub(crate) net: CoreNet,
    pub(crate) views: Arc<Views>,
    pub(crate) events: tokio::sync::broadcast::Sender<crate::core::CoreEvent>,
    /// Where the archive waits while it is read.
    pub(crate) dir: std::path::PathBuf,
}

/// Takes the history `archive` names, once, in the background: tried again on failure.
pub(crate) fn take(t: Taker, archive: HistoryArchive) {
    tokio::spawn(async move {
        let taken = t
            .actor
            .with(|m| kv::get::<bool>(&m.store, kv::key::HISTORY_TAKEN))
            .await
            .ok()
            .flatten()
            .unwrap_or(false);
        if taken {
            return;
        }
        t.views.history.set(HistoryState::Coming {
            messages: archive.messages,
        });
        let mut waits = AGAIN.iter();
        loop {
            match take_once(&t, &archive).await {
                Ok(added) => {
                    let _ = t
                        .actor
                        .with(|m| kv::put(&m.store, kv::key::HISTORY_TAKEN, &true))
                        .await;
                    t.views.history.set(HistoryState::Done { added });
                    return;
                }
                Err(e) => {
                    log::info!("the history wasn't taken: {e}");
                    let Some(wait) = waits.next() else {
                        t.views.history.set(HistoryState::Failed);
                        return;
                    };
                    tokio::time::sleep(Duration::from_secs(*wait)).await;
                }
            }
        }
    });
}

/// Downloads, verifies and merges the history once: answers how many messages were new here.
async fn take_once(t: &Taker, archive: &HistoryArchive) -> Result<u32, CoreError> {
    let net = t.net.clone();
    let pointer = archive.pointer.clone();
    let handle = tokio::runtime::Handle::current();
    let h = handle.clone();
    let bytes = handle
        .spawn_blocking(move || {
            h.block_on(async move { attachments::download(&net, &pointer).await })
        })
        .await
        .map_err(|_| CoreError::Stopped(crate::actor::Stopped))??;
    let restored = open(&t.dir, &bytes, *archive.secret).await?;
    drop(bytes);
    let (added, fresh) = t
        .actor
        .with(move |m| merge(&mut m.store, &restored))
        .await?
        .map_err(|_| refused("The history couldn't be written on this device."))?;
    // The people in it by name and photo, as the phone shows them.
    let asker = crate::lookup::Asker::new(&t.actor, &t.net, &t.views, &t.events);
    for account in fresh {
        crate::lookup::ask(&asker, account, crate::lookup::Why::News);
    }
    // A copy of history grants no membership. Only a verified Welcome can join.
    crate::groups::sync(&t.actor, &crate::groups::Limit::none()).await;
    t.views.touch();
    Ok(added)
}

impl crate::core::Core {
    /// The history coming from the main phone to this device, just linked, now and
    /// from now on.
    #[must_use]
    pub fn history(&self) -> &crate::observable::Observable<HistoryState> {
        &self.shared().views.history
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use prost::Message as _;
    use songbird_app_core::store::{Status, Store};
    use songbird_content::schema::{
        Content, DataMessage, Message, Text, content::Body, data_message,
    };

    use super::*;

    fn content(id: u8, text: &str, timer: u32) -> Vec<u8> {
        Content {
            required_version: 1,
            message_id: vec![id; 16],
            sent_at_ms: u64::from(id) * 1000,
            body: Some(Body::Data(DataMessage {
                expire_timer_s: timer,
                kind: Some(data_message::Kind::Message(Message {
                    text: Some(Text {
                        body: text.into(),
                        ..Text::default()
                    }),
                    ..Message::default()
                })),
                ..DataMessage::default()
            })),
            ..Content::default()
        }
        .encode_to_vec()
    }

    fn dessert_poll() -> Content {
        let mut poll = Content::decode(content(4, "", 0).as_slice()).unwrap();
        if let Some(Body::Data(data)) = &mut poll.body {
            data.kind = Some(data_message::Kind::Message(Message {
                poll: Some(songbird_content::schema::PollCreate {
                    question: "Dessert".into(),
                    options: vec!["Cake".into(), "Fruit".into()],
                    multiple_choice: false,
                    correct_option: None,
                }),
                ..Message::default()
            }));
        }
        poll
    }

    #[test]
    fn old_poll_history_cannot_replace_live_votes_or_close_an_unrelated_message() {
        use songbird_backup_format::schema::{self, record::Body as Rec};
        let (chat, me, voter, id) = ([5; 16], [6; 16], [7; 16], [4; 16]);
        let mut desk = Store::memory(&[9; 32]).unwrap();
        desk.restore_chat(&chat, false).unwrap();
        let body = dessert_poll().encode_to_vec();
        desk.restore_message(&chat, &me, &body, 4, Status::Read)
            .unwrap();
        desk.put_vote(&me, &id, &voter, 8, &[0]).unwrap();
        let archive = |options: Vec<u32>, counter, closed, content| {
            Rec::Message(schema::Message {
                chat_id: chat.to_vec(),
                sender: me.to_vec(),
                message_id: id.to_vec(),
                content,
                poll: Some(schema::PollState {
                    votes: vec![schema::PollVote {
                        voter: voter.to_vec(),
                        counter,
                        options,
                    }],
                    closed,
                    heads: vec![],
                }),
                ..Default::default()
            })
        };
        let records = [
            archive(vec![1], 7, false, body.clone()),
            archive(vec![0, 1], 9, true, body.clone()),
            archive(vec![2], 10, true, body),
            archive(vec![1], 11, true, content(4, "different", 0)),
        ];
        import_into(&mut desk, &records, &std::collections::HashMap::new()).unwrap();
        assert_eq!(desk.votes(&me, &id).unwrap(), vec![(voter, 8, vec![0])]);
        assert_eq!(desk.poll_heads(&me, &id).unwrap(), None);
    }

    /// The phone's chats go into one archive that only its one-time key opens; the new device
    /// merges them, keeping what it has, with the chat accepted and the photo along.
    #[tokio::test]
    async fn the_history_goes_over_whole_and_merges() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, me, peer) = ([5; 16], [6; 16], [7; 16]);
        let phone_path = dir.path().join("phone.db");
        let store_key = [9u8; 32];
        {
            let mut phone = Store::open(&phone_path, &store_key).unwrap();
            phone.restore_chat(&chat, false).unwrap();
            phone.set_accepted(&chat).unwrap();
            phone
                .restore_message(&chat, &peer, &content(1, "hi", 0), 1, Status::Read)
                .unwrap();
            phone
                .restore_message(&chat, &me, &content(2, "hey", 0), 2, Status::Read)
                .unwrap();
            phone.put_file(&me, &[2; 16], 0, b"photo").unwrap();
            let poll = dessert_poll();
            phone
                .restore_message(&chat, &me, &poll.encode_to_vec(), 4, Status::Read)
                .unwrap();
            phone.put_vote(&me, &[4; 16], &peer, 7, &[1]).unwrap();
            phone.close_poll(&me, &[4; 16], &[(peer, 7)]).unwrap();
            // A disappearing message never leaves the phone this way.
            phone
                .restore_message(&chat, &peer, &content(3, "gone soon", 60), 3, Status::Read)
                .ok();
        }
        let key = RecoveryKey::generate(&mut OsRng).unwrap();
        let snap = Snapshot {
            records: Vec::new(),
            core: Some((phone_path, Zeroizing::new(store_key))),
            chats: std::collections::HashMap::new(),
            media: true,
            total: 3,
        };
        let bytes = archive(dir.path(), Arc::new(key.derive().unwrap()), snap)
            .await
            .unwrap();
        // Nothing of the writing stays behind.
        let left: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| n.to_string_lossy().starts_with("history-"))
            .collect();
        assert!(left.is_empty(), "{left:?}");

        // Another key opens nothing; a changed byte is refused.
        let other = RecoveryKey::generate(&mut OsRng).unwrap();
        assert!(open(dir.path(), &bytes, *other.secret()).await.is_err());
        let mut bad = bytes.to_vec();
        if let Some(b) = bad.last_mut() {
            *b ^= 1;
        }
        assert!(open(dir.path(), &bad, *key.secret()).await.is_err());

        // The new device had the latest one already: it stays, the rest comes.
        let mut desk = Store::memory(&[1; 32]).unwrap();
        desk.restore_chat(&chat, false).unwrap();
        desk.restore_message(&chat, &me, &content(2, "hey", 0), 2, Status::Read)
            .unwrap();
        assert!(!desk.is_accepted(&chat).unwrap());
        let restored = open(dir.path(), &bytes, *key.secret()).await.unwrap();
        assert_eq!(merge(&mut desk, &restored).unwrap().0, 2);
        assert_eq!(desk.votes(&me, &[4; 16]).unwrap(), vec![(peer, 7, vec![1])]);
        assert_eq!(
            desk.poll_heads(&me, &[4; 16]).unwrap(),
            Some(vec![(peer, 7)])
        );
        assert_eq!(desk.message(&peer, &[1; 16]).unwrap().unwrap().text, "hi");
        assert!(desk.message(&peer, &[3; 16]).unwrap().is_none());
        assert_eq!(
            desk.file(&me, &[2; 16], 0).unwrap().unwrap().as_slice(),
            b"photo"
        );
        assert!(desk.is_accepted(&chat).unwrap());
        // Again: nothing new.
        assert_eq!(merge(&mut desk, &restored).unwrap().0, 0);
    }
}
