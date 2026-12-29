//! Exercise the real session against an unreachable loopback endpoint. Any
//! attempted device lookup for a receipt here would fail the operation.
use super::{Account, Core, Lifecycle, config, keep_linked, keychain, settled};
use songbird_app_core::store::{MessageRow, Status};
use songbird_content::schema::receipt_message::Kind;

const ME: [u8; 16] = [1; 16];
const PEER: [u8; 16] = [2; 16];
const ID: [u8; 16] = [3; 16];

fn local(dir: &std::path::Path) -> super::Config {
    let mut c = config(dir);
    c.endpoint.api = "http://127.0.0.1:0".into();
    c.endpoint.billing.clone_from(&c.endpoint.api);
    c.endpoint.ws_addr = "127.0.0.1:0".into();
    c.endpoint.ws_name = "localhost".into();
    c.endpoint.content_relay = None;
    c
}

fn offline(dir: &std::path::Path) -> Core {
    let core = Core::start(keychain(Ok([7; 32])), local(dir)).unwrap();
    assert_eq!(settled(&core), Some(Lifecycle::Ready));
    // This fixture represents an existing device. First-link publication would
    // schedule unrelated work on the store actor against a deliberately offline
    // endpoint, racing immediate stop() checks on busy runners. Keep the real
    // session, network failure behavior and shutdown deadline for these tests.
    core.shared_arc()
        .vault()
        .unwrap()
        .put(super::item::PUBLISHED, &[1])
        .unwrap();
    let account = Account {
        id: ME,
        device: [9; 16],
    };
    core.handle()
        .block_on(keep_linked(
            &core.shared_arc(),
            account,
            &[7; 32],
            &[8; 32],
            None,
        ))
        .unwrap();
    core
}

fn message(author: [u8; 16]) -> MessageRow {
    MessageRow {
        chat: PEER,
        author,
        id: ID,
        sent_ms: 10,
        stored_ms: 10,
        content: vec![],
        text: String::new(),
        status: Status::Delivered,
        edit_revision: 0,
    }
}

#[test]
fn receipts_off_hides_outgoing_status_and_times_but_keeps_local_playback() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        session
            .actor
            .with(|m| {
                m.store.set_accepted(&PEER).unwrap();
                m.store.insert_message(&message(PEER), true).unwrap();
                m.store.insert_message(&message(ME), false).unwrap();
                for level in [Status::Delivered, Status::Read, Status::Played] {
                    m.store.receipt(&ME, &ID, &PEER, level, 42, 1).unwrap();
                }
            })
            .await
            .unwrap();
        let mut settings = core.settings().get();
        settings.read_receipts = false;
        core.set_settings(settings.clone()).await.unwrap();
        assert_eq!(
            core.message(ME, ID).await.unwrap().unwrap().status,
            Status::Delivered
        );
        let got = core.receipts(ME, ID).await.unwrap();
        assert_eq!(got[0].level, Status::Delivered);
        assert_eq!(got[0].delivered_ms, Some(42));
        assert_eq!((got[0].read_ms, got[0].played_ms), (None, None));
        core.mark_played(PEER, ID).await.unwrap();
        assert_eq!(
            core.message(PEER, ID).await.unwrap().unwrap().status,
            Status::Played
        );
        settings.read_receipts = true;
        core.set_settings(settings).await.unwrap();
        assert_eq!(
            core.message(ME, ID).await.unwrap().unwrap().status,
            Status::Played
        );
        assert_eq!(core.receipts(ME, ID).await.unwrap()[0].played_ms, Some(42));
    });
    core.stop();
}

#[test]
fn receipts_off_discards_pending_group_reads_and_plays_but_keeps_deliveries() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        const KEY: &str = "core.pending_group_receipts";
        let session = core.session().unwrap();
        let entry = |kind: Kind| {
            let mut row = [[4; 16], PEER, ID].concat();
            row.push(u8::try_from(i32::from(kind)).unwrap());
            row
        };
        let queue = [
            entry(Kind::Read),
            entry(Kind::Delivered),
            entry(Kind::Played),
        ]
        .concat();
        session
            .actor
            .with(move |m| m.store.put_secret(KEY, &queue))
            .await
            .unwrap()
            .unwrap();
        let mut settings = core.settings().get();
        settings.read_receipts = false;
        core.set_settings(settings).await.unwrap();
        let pending = session
            .actor
            .with(|m| m.store.secret(KEY))
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(pending.as_slice(), entry(Kind::Delivered));
    });
    core.stop();
}

#[test]
fn playback_of_a_request_does_not_contact_its_sender() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        session
            .actor
            .with(|m| m.store.insert_message(&message(PEER), true))
            .await
            .unwrap()
            .unwrap();
        assert!(core.is_request(PEER).await.unwrap());
        core.mark_played(PEER, ID).await.unwrap();
        assert_eq!(
            core.message(PEER, ID).await.unwrap().unwrap().status,
            Status::Played
        );
    });
    core.stop();
}

#[test]
fn blocking_removes_pending_direct_sends_and_survives_chat_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        let pending = core.send_text(PEER, "offline".into(), None).await.unwrap();
        session
            .actor
            .with(|m| {
                assert_eq!(m.store.outbox().unwrap().len(), 1);
                m.store
                    .pending_media_put(&ID, &PEER, false, &[], "", 1)
                    .unwrap();
                m.store
                    .pending_media_put(&[8; 16], &[9; 16], false, &[], "", 1)
                    .unwrap();
                m.store.set_blocked(&PEER, true).unwrap();
                assert_eq!(m.store.pending_media().unwrap(), vec![[8; 16]]);
                assert_eq!(m.store.outbox().unwrap().len(), 0);
            })
            .await
            .unwrap();
        assert_eq!(
            core.message(ME, pending).await.unwrap().unwrap().status,
            Status::Failed
        );
        assert!(core.send_text(PEER, "blocked".into(), None).await.is_err());
        core.delete_chat(PEER).await.unwrap();
        assert_eq!(core.blocked().await.unwrap(), vec![PEER]);
    });
    core.stop();
}

#[test]
fn story_shortcut_requires_distinct_and_currently_available_people() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        session
            .actor
            .with(|m| {
                m.store.set_accepted(&PEER).unwrap();
                m.store.set_profile_key(&PEER, &[4; 32]).unwrap();
            })
            .await
            .unwrap();
        assert!(core.set_close_friends(vec![ME]).await.is_err());
        assert!(core.set_close_friends(vec![PEER, PEER]).await.is_err());
        assert!(core.set_close_friends(vec![PEER; 65]).await.is_err());
        core.set_close_friends(vec![PEER]).await.unwrap();
        assert_eq!(core.close_friends().await.unwrap(), vec![PEER]);
        core.set_locked(PEER, true).await.unwrap();
        assert_eq!(core.close_friends().await.unwrap().len(), 0);
        core.set_locked(PEER, false).await.unwrap();
        session
            .actor
            .with(|m| m.store.set_blocked(&PEER, true))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(core.close_friends().await.unwrap().len(), 0);
        assert!(
            core.post_story(vec![PEER], "closed".into(), 1, 0, String::new(), vec![])
                .await
                .is_err()
        );
    });
    core.stop();
}

#[test]
fn blocked_contacts_get_no_playback_or_calls_and_stay_manageable_without_a_chat() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        session
            .actor
            .with(|m| {
                m.store.set_accepted(&PEER).unwrap();
                m.store.set_blocked(&PEER, true).unwrap();
            })
            .await
            .unwrap();
        assert_eq!(core.blocked().await.unwrap(), vec![PEER]);
        session
            .actor
            .with(|m| m.store.insert_message(&message(PEER), true))
            .await
            .unwrap()
            .unwrap();
        core.mark_played(PEER, ID).await.unwrap();
        session
            .actor
            .run(|m| {
                Box::pin(async move {
                    assert_eq!(
                        m.accept_request(&PEER).await,
                        Err(songbird_app_core::Error::Blocked)
                    );
                    assert_eq!(
                        m.start_call(&PEER, false).await.err(),
                        Some(songbird_app_core::Error::Blocked)
                    );
                    assert_eq!(
                        m.nudge(&PEER).await.err(),
                        Some(songbird_app_core::Error::Blocked)
                    );
                })
            })
            .await
            .unwrap();
    });
    core.stop();
}

fn photo(once: bool, timer: u32) -> MessageRow {
    use prost::Message as _;
    use songbird_content::schema::{self, content::Body, data_message::Kind as Data};
    let post = schema::Message {
        view_once: once,
        attachments: vec![schema::AttachmentPointer {
            content_type: "image/jpeg".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let content = schema::Content {
        version: songbird_content::VERSION,
        required_version: 1,
        message_id: ID.to_vec(),
        sent_at_ms: 10,
        body: Some(Body::Data(schema::DataMessage {
            kind: Some(Data::Message(post)),
            expire_timer_s: timer,
            ..Default::default()
        })),
    };
    MessageRow {
        content: content.encode_to_vec(),
        ..message(PEER)
    }
}

#[test]
fn view_once_has_one_consumer_and_rejects_late_downloads() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        session
            .actor
            .with(|m| {
                m.store.insert_message(&photo(true, 0), true).unwrap();
                m.keep_file(&PEER, &ID, 0, b"photo").unwrap();
            })
            .await
            .unwrap();
        let (a, b) = tokio::join!(
            core.consume_view_once(PEER, ID),
            core.consume_view_once(PEER, ID)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        session
            .actor
            .with(|m| {
                assert!(m.keep_file(&PEER, &ID, 0, b"late").is_err());
                assert_eq!(m.files_kept(&PEER, &ID).unwrap(), 0);
            })
            .await
            .unwrap();
        assert!(core.file(PEER, ID, 0).await.is_err());
    });
    core.stop();
}

#[test]
fn deleted_and_expired_media_cannot_be_restored_by_late_downloads() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        session
            .actor
            .with(|m| {
                m.store.insert_message(&photo(true, 5), true).unwrap();
                m.store.put_file(&PEER, &ID, 0, b"photo").unwrap();
                assert!(m.file_here(&PEER, &ID, 0).is_err());
                assert!(m.consume_view_once(&PEER, &ID).is_err());
                assert!(m.keep_file(&PEER, &ID, 0, b"late").is_err());
                m.store.delete_chat(&PEER).unwrap();
                assert!(m.keep_file(&PEER, &ID, 0, b"late").is_err());
                m.store.insert_message(&photo(false, 0), true).unwrap();
                m.keep_file(&PEER, &ID, 0, b"ordinary").unwrap();
                assert!(m.consume_view_once(&PEER, &ID).is_err());
                assert_eq!(m.files_kept(&PEER, &ID).unwrap(), 1);
            })
            .await
            .unwrap();
    });
    core.stop();
}

#[test]
fn synced_receipt_preference_controls_playback_and_message_info() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        session
            .actor
            .with(|m| {
                m.store.set_accepted(&PEER).unwrap();
                m.store.insert_message(&message(ME), false).unwrap();
                m.store.insert_message(&message(PEER), true).unwrap();
                m.store
                    .receipt(&ME, &ID, &PEER, Status::Read, 42, 1)
                    .unwrap();
            })
            .await
            .unwrap();
        for (value, status) in [("0", Status::Delivered), ("1", Status::Read)] {
            let key = "s/read_receipts";
            session.records.put(key, Some(value.to_owned()));
            crate::services::apply_synced(
                &session.actor,
                &session.records,
                &session.net,
                &core.shared().views,
                &[key.to_owned()],
            )
            .await;
            assert_eq!(core.receipts(ME, ID).await.unwrap()[0].level, status);
            if value == "0" {
                assert!(!core.settings().get().read_receipts);
                core.mark_played(PEER, ID).await.unwrap();
            }
        }
    });
    core.stop();
}

#[test]
fn headless_pass_honors_privacy_after_stopping_during_record_sync() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    // Simulate a sync which never comes back before the app stops.
    let _in_flight = core.session().unwrap().records.hold_for_test();
    let mut settings = core.settings().get();
    settings.hide_notification_content = true;
    settings.read_receipts = false;
    settings.app_icon = 1;
    core.handle().block_on(core.set_settings(settings)).unwrap();
    assert!(core.stop());

    let mut config = local(dir.path());
    config.runs = crate::Runs::Pass;
    let pass = Core::start(keychain(Ok([7; 32])), config).unwrap();
    assert_eq!(settled(&pass), Some(Lifecycle::Ready));
    let restored = pass.settings().get();
    assert!(restored.hide_notification_content);
    assert_eq!(restored.app_icon, 1);
    assert!(!restored.read_receipts);
    assert!(pass.stop());
}

#[test]
fn delayed_save_cannot_restore_an_older_notification_preference() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        let delayed = session.records.save_job();
        let mut settings = core.settings().get();
        settings.hide_notification_content = true;
        core.set_settings(settings).await.unwrap();
        // Drain a current save before letting an older task run.
        session.records.save_job().await;
        delayed.await;
        session
            .actor
            .with(|m| {
                let bytes = crate::kv::get_bytes(&m.store, crate::kv::key::RECORDS).unwrap();
                let saved = songbird_sync::Replica::load(&bytes).unwrap();
                assert_eq!(saved.get("s/hide_content"), Some(&b"1"[..]));
            })
            .await
            .unwrap();
    });
    assert!(core.stop());
}

#[test]
fn deleting_a_contact_during_sync_hides_it_and_keeps_the_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    let saved = |name: &str| crate::contacts::SavedContact {
        name: name.into(),
        ..Default::default()
    };
    let removed = core.save_contact(saved("Remove")).unwrap();
    let kept = core.save_contact(saved("Keep")).unwrap();
    let session = core.session().unwrap();
    let _in_flight = session.records.hold_for_test();
    core.delete_contact(&removed).unwrap();
    assert_eq!(core.contacts().get().len(), 1);
    assert_eq!(core.contacts().get()[0].id, kept);
    core.handle().block_on(session.records.save_job());
    drop(session);
    assert!(core.stop());

    let mut config = local(dir.path());
    config.runs = crate::Runs::Pass;
    let pass = Core::start(keychain(Ok([7; 32])), config).unwrap();
    assert_eq!(settled(&pass), Some(Lifecycle::Ready));
    let contacts = pass.contacts().get();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].id, kept);
    assert!(pass.stop());
}

#[test]
fn oversized_settings_are_rejected_before_applying_any_change() {
    use songbird_sync::record::MAX_VALUE;
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        let before = core.settings().get();
        let mut next = before.clone();
        next.hide_notification_content = true;
        next.discoverable = !before.discoverable;
        next.links = vec![format!("example.org/{}", "a".repeat(MAX_VALUE))];
        assert!(matches!(
            core.set_settings(next).await,
            Err(super::CoreError::Invalid(_))
        ));
        assert_eq!(core.settings().get(), before);
        assert!(session.records.get("s/hide_content").is_none());
        assert!(session.records.get("s/links").is_none());
    });
    assert!(core.stop());
}

#[test]
fn oversized_saved_contact_is_not_reported_as_saved() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    let mut contact = crate::contacts::SavedContact {
        name: "Group member".into(),
        groups: vec![String::new()],
        ..Default::default()
    };
    let available = songbird_sync::record::MAX_VALUE - contact.encode().len();
    contact.groups[0] = "x".repeat(available + 1);
    assert!(matches!(
        core.save_contact(contact.clone()),
        Err(super::CoreError::Invalid(_))
    ));
    assert_eq!(core.contacts().get().len(), 0);
    contact.groups[0].pop();
    assert_eq!(contact.encode().len(), songbird_sync::record::MAX_VALUE);
    let id = core.save_contact(contact).unwrap();
    assert_eq!(core.contacts().get()[0].id, id);
    assert!(core.stop());
}

#[test]
#[allow(
    clippy::manual_assert_eq,
    reason = "assert_eq would log storage keys on failure"
)]
fn provisioning_uses_the_account_key_when_a_record_sync_has_the_replica() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    let session = core.session().unwrap();
    let before = core.handle().block_on(session.records.storage_key());
    assert!(before.is_some());
    let _in_flight = session.records.hold_for_test();
    // Never print storage keys, including on failure.
    assert!(core.handle().block_on(session.records.storage_key()) == before);
    session.records.adopt_key([11; 32]);
    assert!(core.handle().block_on(session.records.storage_key()) == Some([11; 32]));
    drop(session);
    assert!(core.stop());
}

#[test]
fn linked_send_before_record_sync_does_not_invent_an_account_profile_key() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    core.handle().block_on(async {
        let session = core.session().unwrap();
        core.send_text(PEER, "before sync".into(), None)
            .await
            .unwrap();
        let (queued, waiting) = session
            .actor
            .with(|m| {
                (
                    m.store.outbox().unwrap().len(),
                    matches!(m.profile_key(), Err(songbird_app_core::Error::KeysPending)),
                )
            })
            .await
            .unwrap();
        assert_eq!(queued, 1);
        assert!(waiting);

        let key = [47; 32];
        session.records.put(
            crate::profile::RECORD_PROFILE_KEY,
            Some(crate::wire::hex(&key)),
        );
        crate::profile::adopt(
            &session.actor,
            &session.records,
            &core.shared_arc().views.profile,
        )
        .await;
        core.send_text(PEER, "after sync".into(), None)
            .await
            .unwrap();
        let adopted = session
            .actor
            .with(move |m| m.profile_key().is_ok_and(|k| *k == key))
            .await
            .unwrap();
        assert!(adopted);
    });
    core.stop();
}

#[test]
fn linked_restart_can_use_a_profile_record_saved_before_adoption() {
    let dir = tempfile::tempdir().unwrap();
    let core = offline(dir.path());
    let session = core.session().unwrap();
    let key = [73; 32];
    session.records.put(
        crate::profile::RECORD_PROFILE_KEY,
        Some(crate::wire::hex(&key)),
    );
    core.handle().block_on(session.records.save_job());
    drop(session);
    assert!(core.stop());

    let mut config = local(dir.path());
    config.runs = crate::Runs::Pass;
    let pass = Core::start(keychain(Ok([7; 32])), config).unwrap();
    assert_eq!(settled(&pass), Some(Lifecycle::Ready));
    let adopted = pass
        .handle()
        .block_on(
            pass.session()
                .unwrap()
                .actor
                .with(move |m| m.profile_key().is_ok_and(|k| *k == key)),
        )
        .unwrap();
    assert!(adopted);
    assert!(pass.stop());
}
