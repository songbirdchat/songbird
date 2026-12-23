//! Real mobile cores and the local service binaries. Only the test's own
//! loopback child processes are interrupted, with the original storage intact.
//! Run with the core CI environment and `SONGBIRD_REQUIRE_STACK=1`.
#![allow(
    clippy::indexing_slicing,
    clippy::manual_assert_eq,
    clippy::assert_is_empty,
    reason = "fixed fixture positions and assertions that must not print keys, identifiers or media"
)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "live tests with an explicit sequence of steps"
)]

mod common;

use common::{listed, phone::Phone, random_key, servers, until};
use songbird_session::{
    Audience, BackupConfig, BackupDestination, CoreError, CoreEvent, Link, LinkStep, MessageBody,
    MessageItem, OutgoingFile, PlanLevel, Received, Status, TicketKind,
};
use std::time::Duration;
use tokio::time::{sleep, timeout};

type Id = [u8; 16];

// Exercise the client's connection transition without restarting its peer.
async fn cycle_link(phone: &Phone) {
    phone.core.go_offline().unwrap();
    assert_eq!(phone.core.link().get(), Link::Off);
    phone.core.reconnect().unwrap();
    connected(phone).await;
}

/// Device-local state that should survive a wakeup or a full restart.
struct DeviceChoices {
    ticket: String,
    call: String,
}

impl DeviceChoices {
    async fn save(phone: &Phone) -> Self {
        let c = &phone.core;
        let call = c
            .create_call_link("Cobalt meeting".into(), true, true)
            .await
            .unwrap();
        c.set_backup_config(BackupConfig {
            destination: BackupDestination::Folder,
            include_media: false,
            ..BackupConfig::default()
        })
        .await
        .unwrap();
        assert!(
            c.set_backup_config(BackupConfig {
                destination: BackupDestination::Dropbox,
                ..BackupConfig::default()
            })
            .await
            .is_err()
        );
        let ticket = c
            .open_ticket(TicketKind::Help, "Cobalt suggestion".into(), None, false)
            .await
            .unwrap();
        Self {
            ticket: ticket.id,
            call: call.url,
        }
    }

    async fn check(&self, phone: &Phone) {
        let c = &phone.core;
        let me = c.account().get().unwrap();
        let devices = c.devices().await.unwrap();
        assert!(devices[0].this_device && devices[0].id == me.device);
        assert_eq!(devices[0].primary, c.is_main_device());
        assert_eq!(c.refresh_plan().await.unwrap().level, PlanLevel::Free);
        assert!(!c.invite_allowance().await.unwrap().invite_only);
        assert_eq!(c.factors().await.unwrap().passkeys, 0);
        let config = c.backup_config().await.unwrap();
        assert_eq!(config.destination, BackupDestination::Folder);
        assert!(!config.include_media);
        let links = c.call_links().await.unwrap();
        assert_eq!(links.len(), 1);
        assert!(links[0].url == self.call && links[0].lobby && links[0].video);
        assert!(
            c.tickets()
                .await
                .unwrap()
                .iter()
                .any(|t| t.id == self.ticket)
        );
        let thread = c.read_ticket(self.ticket.clone()).await.unwrap();
        assert!(thread.len() == 1 && !thread[0].from_support && thread[0].text.is_none());
        log::info!("Checking local device choices");
        let log = songbird_session::support_log();
        assert!(log.contains("Checking local device choices"));
        for value in [
            "Cobalt meeting",
            "Cobalt suggestion",
            &self.call,
            &self.ticket,
        ] {
            assert!(!log.contains(value), "support log included private data");
        }
    }

    async fn finish(self, phone: &Phone) {
        phone.core.close_ticket(self.ticket).await.unwrap();
        assert!(phone.core.tickets().await.unwrap().is_empty());
        phone.core.revoke_call_link(self.call).await.unwrap();
        assert!(phone.core.call_links().await.unwrap().is_empty());
    }
}

fn suffix() -> String {
    format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    )
}

async fn wait_for(what: &str, check: impl AsyncFn() -> bool) {
    timeout(Duration::from_secs(30), async {
        while !check().await {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

async fn connected(phone: &Phone) {
    until(&mut phone.core.link().changes(), 30, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
}

async fn contacts(a: &mut Phone, b: &mut Phone) -> (Id, Id) {
    let suffix = suffix();
    let first = a.register(&format!("anna{suffix}")).await.id;
    let second = b.register(&format!("bert{suffix}")).await.id;
    a.core
        .set_profile("Ana".into(), "Before".into())
        .await
        .unwrap();
    b.core
        .set_profile("Ben".into(), String::new())
        .await
        .unwrap();
    let message = a
        .core
        .send_text(second, "hello".into(), None)
        .await
        .unwrap();
    assert_eq!(b.receives(first).await, message);
    assert!(b.core.is_request(first).await.unwrap());
    b.core.accept_request(first).await.unwrap();
    let reply = b
        .core
        .send_text(first, "accepted".into(), None)
        .await
        .unwrap();
    assert_eq!(a.receives(second).await, reply);
    (first, second)
}

fn gif() -> Vec<u8> {
    // One transparent pixel, stored locally as a favorite and as a recent.
    b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;".to_vec()
}

fn photo() -> OutgoingFile {
    OutgoingFile {
        bytes: vec![7; 16_384],
        mime: "image/jpeg".into(),
        name: "test.jpg".into(),
        width: 40,
        height: 30,
        ..OutgoingFile::default()
    }
}

fn words() -> String {
    "مرحبا שלום 🐦\n".repeat(90)
}

struct Batch {
    text: Id,
    quiz: Id,
    place: Id,
    sticker: Id,
    photo: Id,
}

async fn send_batch(sender: &Phone, chat: Id) -> Batch {
    let core = &sender.core;
    let text = core.send_text(chat, words(), None).await.unwrap();
    let quiz = core
        .send_poll(
            chat,
            "Pick one".into(),
            vec!["East".into(), "West".into()],
            false,
            Some(1),
        )
        .await
        .unwrap();
    let place = core
        .send_location(chat, 40.125, -30.5, "Marker".into(), "Test address".into())
        .await
        .unwrap();
    let sticker = core.send_sticker(chat, None, 0).await.unwrap();
    let photo = core
        .send_files(chat, vec![photo()], "Test photo".into())
        .await
        .unwrap()[0];
    Batch {
        text,
        quiz,
        place,
        sticker,
        photo,
    }
}

async fn verify_batch(reader: &Phone, chat: Id, sender: Id, batch: &Batch) {
    let ids = [
        batch.text,
        batch.quiz,
        batch.place,
        batch.sticker,
        batch.photo,
    ];
    wait_for("the five stored messages", async || {
        reader
            .core
            .messages(chat, None, 50)
            .await
            .unwrap()
            .iter()
            .filter(|m| ids.contains(&m.id))
            .count()
            >= ids.len()
    })
    .await;
    let rows = reader.core.messages(chat, None, 50).await.unwrap();
    let page: Vec<&MessageItem> = rows.iter().filter(|m| ids.contains(&m.id)).collect();
    assert!(
        page.iter().map(|m| m.id).eq(ids),
        "duplicate or out-of-order delivery"
    );
    assert!(page.iter().all(|m| m.author == sender && m.chat == chat));
    assert!(matches!(&page[0].body, MessageBody::Text {text, ..} if text == &words()));
    assert!(
        matches!(&page[1].body, MessageBody::Poll { options, correct_option: Some(1), .. } if options.len()==2)
    );
    assert!(
        matches!(&page[2].body, MessageBody::Location { label, address, lat, lon, live: None }
        if label == "Marker" && address == "Test address" && (*lat-40.125).abs()<1e-6 && (*lon+30.5).abs()<1e-6)
    );
    assert!(matches!(&page[3].body, MessageBody::Sticker { emoji, .. } if !emoji.is_empty()));
    assert!(
        matches!(&page[4].body, MessageBody::Image {caption, width: 40, height: 30, ..} if caption == "Test photo")
    );
    let bytes = reader.core.file(sender, batch.photo, 0).await.unwrap();
    assert!(bytes == photo().bytes, "wrong media after delivery");
}

async fn save_preferences(phone: &Phone, chat: Id) {
    let core = &phone.core;
    core.set_favourite(chat, true).unwrap();
    core.set_chat_tone(chat, "Pip".into()).unwrap();
    core.set_pinned(chat, true).unwrap();
    assert!(matches!(
        core.set_chat_theme(chat, 1),
        Err(CoreError::Refused(_))
    ));
    assert!(matches!(
        core.set_chat_bubble(chat, 41),
        Err(CoreError::Invalid(_))
    ));
    core.set_chat_theme(chat, 0).unwrap();
    core.set_chat_bubble(chat, 0).unwrap();
    core.set_draft(chat, "Draft 🎨".into()).await.unwrap();
    let me = core.account().get().unwrap().id;
    for favorites in [false, true] {
        let saved = core
            .gif_shelf(me, favorites, Some(("sample".into(), gif())))
            .await
            .unwrap();
        assert_eq!(saved.len(), 1);
    }
    assert!(core.gif_shelf([0; 16], true, None).await.is_err());
}

async fn verify_preferences(phone: &Phone, chat: Id, local: bool) {
    let core = &phone.core;
    let row = phone
        .chats_until(|list| {
            list.iter()
                .find(|c| {
                    c.id == chat && c.state.favourite && c.state.pinned && c.state.tone == "Pip"
                })
                .cloned()
        })
        .await;
    assert_eq!((row.state.theme, row.state.bubble), (0, 0));
    assert_eq!(row.draft, if local { "Draft 🎨" } else { "" });
    let me = core.account().get().unwrap().id;
    for favorites in [false, true] {
        let saved = core.gif_shelf(me, favorites, None).await.unwrap();
        if local {
            assert_eq!(saved.len(), 1);
            assert!(saved[0].id == "sample" && saved[0].bytes == gif());
        } else {
            assert_eq!(saved.len(), 0, "another device's GIF shelf leaked");
        }
    }
}

async fn locked_files(reader: &Phone, chat: Id, author: Id, file: Id) {
    let core = &reader.core;
    core.set_locked(chat, true).await.unwrap();
    assert!(core.export_chat(chat, 0).await.is_err());
    assert!(
        core.stored_files()
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == file && f.locked)
    );
    assert_eq!(
        core.delete_stored_files(vec![(author, file, 0)])
            .await
            .unwrap(),
        0
    );
    core.set_locked(chat, false).await.unwrap();
    assert!(core.export_chat(chat, 0).await.unwrap().contains("Photo"));
}

async fn story_pair(sender: &Phone, audience: &[Id]) -> Id {
    let core = &sender.core;
    core.set_close_friends(audience.to_vec()).await.unwrap();
    assert_eq!(core.close_friends().await.unwrap(), audience);
    assert!(
        core.set_close_friends(vec![audience[0], audience[0]])
            .await
            .is_err()
    );
    assert!(
        core.post_story(
            audience.to_vec(),
            String::new(),
            0,
            0,
            String::new(),
            vec![]
        )
        .await
        .is_err()
    );
    let count = core
        .post_story(
            audience.to_vec(),
            "🎨".into(),
            1,
            0,
            "image/jpeg".into(),
            photo().bytes,
        )
        .await
        .unwrap();
    assert_eq!(usize::try_from(count).unwrap(), audience.len());
    let frame = core
        .stories()
        .await
        .unwrap()
        .into_iter()
        .find(|f| f.post.text == "🎨")
        .unwrap();
    assert!(core.story_media(frame.author, frame.id).await.unwrap() == photo().bytes);
    frame.id
}

async fn view_story(reader: &Phone, author: Id, frame: Id) {
    let core = &reader.core;
    wait_for("private frame", async || {
        core.stories()
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == frame && f.author == author && f.post.text == "🎨")
    })
    .await;
    assert!(core.story_media(author, frame).await.unwrap() == photo().bytes);
    core.view_story(author, frame).await.unwrap();
    core.view_story(author, frame).await.unwrap();
}

async fn wait_story_viewers(sender: &Phone, frame: Id, viewers: &[Id]) {
    wait_for("distinct viewers", async || {
        let actual = sender.core.story_viewers(frame).await.unwrap();
        actual.len() == viewers.len() && viewers.iter().all(|id| actual.contains(id))
    })
    .await;
}

async fn wait_retracted(reader: &Phone, author: Id, frame: Id) {
    wait_for("frame retraction", async || {
        !reader
            .core
            .stories()
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == frame)
    })
    .await;
    assert!(reader.core.story_media(author, frame).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn background_contact_and_reopened_store_preserve_privacy_and_content() {
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let key = random_key();
    let dir = data.path().join("b");
    let mut a = Phone::start("Ana", data.path().join("a"), ep).await;
    let mut b = Phone::start_keyed("Ben", dir.clone(), ep, key).await;
    b.core.set_app_focused(false);
    let (author, peer) = contacts(&mut a, &mut b).await;
    let batch = send_batch(&a, peer).await;
    verify_batch(&b, author, author, &batch).await;
    b.core
        .vote(author, author, batch.quiz, vec![1])
        .await
        .unwrap();
    wait_for("quiz vote", async || {
        matches!(a.core.message(author, batch.quiz).await.unwrap().unwrap().body,
            MessageBody::Poll { options, .. } if options[1].voters == [peer])
    })
    .await;
    b.core.mark_read(author).await.unwrap();
    wait_for("read receipt", async || {
        a.core
            .message(author, batch.text)
            .await
            .unwrap()
            .unwrap()
            .status
            == Status::Read
    })
    .await;
    let frame = story_pair(&a, &[peer]).await;
    view_story(&b, author, frame).await;
    wait_story_viewers(&a, frame, &[peer]).await;
    b.core.set_close_friends(vec![author]).await.unwrap();
    save_preferences(&b, author).await;
    verify_preferences(&b, author, true).await;
    locked_files(&b, author, author, batch.photo).await;
    let once = a.core.send_view_once(peer, photo()).await.unwrap();
    wait_for("single-open photo", async || {
        b.core.message(author, once).await.unwrap().is_some()
    })
    .await;
    assert!(b.core.file(author, once, 0).await.unwrap() == photo().bytes);
    b.core.consume_view_once(author, once).await.unwrap();
    assert!(b.core.file(author, once, 0).await.is_err());
    b.core
        .set_profile("Ben".into(), "After".into())
        .await
        .unwrap();
    b.core
        .set_status("Training".into(), "🐦".into(), 0, Audience::Contacts)
        .await
        .unwrap();
    b.core.set_avatar(photo().bytes).await.unwrap();
    assert!(b.core.set_avatar(vec![0; 524_289]).await.is_err());
    assert!(b.core.avatar(peer).await.unwrap().unwrap() == photo().bytes);
    b.core.set_verified(author, true).await.unwrap();
    assert!(b.core.set_pin("123".into()).await.is_err());
    b.core.set_pin("814295".into()).await.unwrap();
    b.core.set_locked(author, true).await.unwrap();
    assert!(b.core.close_friends().await.unwrap().is_empty());
    assert!(b.core.stories().await.unwrap().is_empty());
    assert!(b.core.story_media(author, frame).await.is_err());
    let choices = DeviceChoices::save(&b).await;
    choices.check(&b).await;
    let recovery = b.core.recovery_key().unwrap();
    b.stop().await;

    let b = Phone::start_keyed("Ben", dir, ep, key).await;
    connected(&b).await;
    choices.check(&b).await;
    choices.finish(&b).await;
    assert!(b.core.recovery_key().unwrap() == recovery);
    assert!(b.core.factors().await.unwrap().pin);
    b.core.clear_pin().await.unwrap();
    assert!(!b.core.factors().await.unwrap().pin);
    assert!(b.core.account().get().is_some_and(|p| p.id == peer));
    assert!(
        b.core
            .register_with_username(None, format!("other{}", suffix()))
            .await
            .is_err()
    );
    assert_eq!(b.core.profile().get().about, "After");
    assert_eq!(b.core.profile().get().status.unwrap().text, "Training");
    assert!(b.core.avatar(peer).await.unwrap().unwrap() == photo().bytes);
    b.core.remove_avatar().await.unwrap();
    assert!(b.core.avatar(peer).await.unwrap().is_none());
    assert!(b.core.export_chat(author, 0).await.is_err());
    assert!(b.core.story_media(author, frame).await.is_err());
    assert!(b.core.consume_view_once(author, once).await.is_err());
    assert!(b.core.file(author, once, 0).await.is_err());
    assert!(
        b.core
            .post_story(vec![author], "Locked".into(), 0, 0, String::new(), vec![])
            .await
            .is_err()
    );
    b.core.set_locked(author, false).await.unwrap();
    verify_batch(&b, author, author, &batch).await;
    verify_preferences(&b, author, true).await;
    b.chats_until(|list| {
        list.iter()
            .any(|c| c.id == author && c.verified && !c.locked)
            .then_some(())
    })
    .await;
    assert!(
        matches!(b.core.message(author, batch.quiz).await.unwrap().unwrap().body, MessageBody::Poll {mine, ..} if mine == [1])
    );
    assert_eq!(b.core.close_friends().await.unwrap(), vec![author]);
    assert!(
        b.core
            .stories()
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == frame)
    );
    assert_eq!(a.core.delete_story(frame).await.unwrap(), 0);
    wait_retracted(&b, author, frame).await;
    assert_eq!(
        b.core
            .delete_stored_files(vec![(author, batch.photo, 0)])
            .await
            .unwrap(),
        16_384
    );
    assert!(b.core.file(author, batch.photo, 0).await.is_err());
    b.stop().await;
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn three_accounts_converge_after_a_background_disconnect() {
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut a = Phone::start("Ana", data.path().join("a"), ep).await;
    let mut b = Phone::start("Ben", data.path().join("b"), ep).await;
    let mut c = Phone::start("Cy", data.path().join("c"), ep).await;
    let suffix = suffix();
    let author = a.register(&format!("anna{suffix}")).await.id;
    let peer = b.register(&format!("bert{suffix}")).await.id;
    let other = c.register(&format!("cara{suffix}")).await.id;
    common::phone::group_contacts(&mut a, &mut b, &mut c).await;
    let group = listed(|| a.core.create_group("Trail".into(), vec![peer, other])).await;
    for phone in [&mut b, &mut c] {
        phone.event(30, |e| matches!(e, CoreEvent::Received(Received::GroupUpdated { group: g, .. }) if *g == group).then_some(())).await;
    }
    c.core
        .set_status("Field trip".into(), "🌳".into(), 0, Audience::Nobody)
        .await
        .unwrap();
    let space = a
        .core
        .create_community("Trips".into(), vec![peer, other])
        .await
        .unwrap();
    for phone in [&b, &c] {
        wait_for("Space membership", async || {
            phone.core.group_info(space).await.is_ok()
        })
        .await;
    }
    cycle_link(&c).await;
    let choices = DeviceChoices::save(&c).await;
    for reconnect in [false, true] {
        if reconnect {
            a.core.set_timer(group, 86_400).await.unwrap();
            c.chats_until(|list| {
                list.iter()
                    .any(|r| r.id == group && r.timer_secs == 86_400)
                    .then_some(())
            })
            .await;
            c.core.set_app_focused(false);
            c.core.go_offline().unwrap();
        }
        let batch = send_batch(&a, group).await;
        let frame = story_pair(&a, &[peer, other]).await;
        verify_batch(&b, group, author, &batch).await;
        view_story(&b, author, frame).await;
        if reconnect {
            assert!(c.core.message(author, batch.text).await.unwrap().is_none());
            assert!(
                !c.core
                    .stories()
                    .await
                    .unwrap()
                    .iter()
                    .any(|f| f.id == frame)
            );
            c.core.reconnect().unwrap();
            connected(&c).await;
        }
        choices.check(&c).await;
        assert_eq!(c.core.profile().get().status.unwrap().text, "Field trip");
        assert!(
            matches!(c.core.find(format!("anna{suffix}")).await.unwrap(),songbird_session::Found::Account{account,..} if account==author)
        );
        assert_eq!(c.core.group_info(space).await.unwrap().members.len(), 3);
        if reconnect {
            verify_preferences(&c, group, true).await;
            assert!(
                c.core
                    .chats()
                    .get()
                    .iter()
                    .any(|r| r.id == group && r.timer_secs == 86_400)
            );
            a.core.set_timer(group, 0).await.unwrap();
        }
        verify_batch(&c, group, author, &batch).await;
        view_story(&c, author, frame).await;
        wait_story_viewers(&a, frame, &[peer, other]).await;
        if reconnect {
            locked_files(&c, group, author, batch.photo).await;
        }
        // The returning reader is now actively voting. Polling for missed
        // private group wakes runs only while the app is in the foreground.
        c.core.set_app_focused(true);
        let (one, two) = tokio::join!(
            b.core.vote(group, author, batch.quiz, vec![0]),
            c.core.vote(group, author, batch.quiz, vec![1])
        );
        one.unwrap();
        two.unwrap();
        wait_for("both quiz votes", async || matches!(
            a.core.message(author,batch.quiz).await.unwrap().unwrap().body,
            MessageBody::Poll { options, .. } if options[0].voters == [peer] && options[1].voters == [other]
        )).await;
        a.core.close_poll(group, batch.quiz).await.unwrap();
        for phone in [&b, &c] {
            let result = timeout(Duration::from_secs(30), async {
                loop {
                    if let MessageBody::Poll {
                        closed, options, ..
                    } = phone
                        .core
                        .message(author, batch.quiz)
                        .await
                        .unwrap()
                        .unwrap()
                        .body
                        && closed
                        && options[0].votes == 1
                        && options[1].votes == 1
                    {
                        return;
                    }
                    sleep(Duration::from_millis(100)).await;
                }
            })
            .await;
            if result.is_err() {
                let MessageBody::Poll {
                    closed, options, ..
                } = phone
                    .core
                    .message(author, batch.quiz)
                    .await
                    .unwrap()
                    .unwrap()
                    .body
                else {
                    panic!("quiz changed type");
                };
                panic!(
                    "quiz mismatch, reconnect={reconnect}, closed={closed}, votes=({}, {})",
                    options[0].votes, options[1].votes
                );
            }
            phone.core.mark_read(group).await.unwrap();
        }
        wait_for("read on both devices", async || {
            a.core
                .message(author, batch.text)
                .await
                .unwrap()
                .unwrap()
                .status
                == Status::Read
        })
        .await;
        save_preferences(&c, group).await;
        verify_preferences(&c, group, true).await;
        locked_files(&c, group, author, batch.photo).await;
        assert_eq!(a.core.delete_story(frame).await.unwrap(), 0);
        for phone in [&b, &c] {
            wait_retracted(phone, author, frame).await;
        }
        a.core.set_timer(group, 86_400).await.unwrap();
        c.chats_until(|list| {
            list.iter()
                .any(|r| r.id == group && r.timer_secs == 86_400)
                .then_some(())
        })
        .await;
        a.core.set_timer(group, 0).await.unwrap();
        c.chats_until(|list| {
            list.iter()
                .any(|r| r.id == group && r.timer_secs == 0)
                .then_some(())
        })
        .await;
    }
    choices.finish(&c).await;
    c.stop().await;
    b.stop().await;
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn linked_device_keeps_its_local_choices_and_receives_what_it_missed() {
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let key = random_key();
    let dir = data.path().join("desk");
    let mut a = Phone::start("Ana", data.path().join("a"), ep).await;
    let mut b = Phone::start("Ben", data.path().join("b"), ep).await;
    let (main, peer) = contacts(&mut a, &mut b).await;
    let mut desk = Phone::start_keyed("Desk", dir.clone(), ep, key).await;
    let code = desk.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(desk.core.accept_link(), a.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(),LinkStep::Linked(account) if account.id == main));
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    connected(&desk).await;
    for phone in [&a, &desk, &b] {
        phone.core.set_app_focused(true);
    }
    desk.core.sync_now();
    until(&mut desk.core.profile().changes(), 60, |p| {
        (p.name == "Ana" && p.about == "Before").then_some(())
    })
    .await;
    until(&mut desk.core.history().changes(), 60, |state| {
        matches!(state, songbird_session::HistoryState::Done { .. }).then_some(())
    })
    .await;
    assert!(!desk.core.is_request(peer).await.unwrap());
    cycle_link(&desk).await;
    let choices = DeviceChoices::save(&desk).await;
    choices.check(&desk).await;
    assert_eq!(
        a.core.backup_config().await.unwrap().destination,
        BackupDestination::Server
    );
    assert!(a.core.tickets().await.unwrap().is_empty());
    assert!(a.core.call_links().await.unwrap().is_empty());
    assert!(!desk.core.is_main_device());
    assert!(desk.core.set_pin("814295".into()).await.is_err());
    a.core.set_avatar(photo().bytes).await.unwrap();
    a.core.sync_now();
    wait_for("the linked avatar", async || {
        desk.core.sync_now();
        desk.core.profile().get().avatar.is_some()
    })
    .await;
    assert!(desk.core.avatar(main).await.unwrap().unwrap() == photo().bytes);
    let channel = desk.core.create_channel("Companion".into()).await.unwrap();
    assert!(desk.core.group_info(channel).await.unwrap().channel);
    desk.core.set_timer(peer, 86_400).await.unwrap();
    desk.chats_until(|list| {
        list.iter()
            .any(|r| r.id == peer && r.timer_secs == 86_400)
            .then_some(())
    })
    .await;
    let first = send_batch(&b, main).await;
    verify_batch(&a, peer, peer, &first).await;
    verify_batch(&desk, peer, peer, &first).await;
    let frame = story_pair(&b, &[main]).await;
    view_story(&a, peer, frame).await;
    view_story(&desk, peer, frame).await;
    wait_story_viewers(&b, frame, &[main]).await;
    desk.core.set_stories_enabled(false).await.unwrap();
    assert!(desk.core.stories().await.unwrap().is_empty());
    assert!(
        a.core
            .stories()
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == frame)
    );
    assert_eq!(b.core.delete_story(frame).await.unwrap(), 0);
    wait_retracted(&a, peer, frame).await;
    save_preferences(&a, peer).await;
    verify_preferences(&a, peer, true).await;
    a.core.sync_now();
    wait_for("synced chat state", async || {
        desk.core.sync_now();
        desk.core
            .chats()
            .get()
            .iter()
            .any(|c| c.id == peer && c.state.tone == "Pip")
    })
    .await;
    verify_preferences(&desk, peer, false).await;
    locked_files(&desk, peer, peer, first.photo).await;
    desk.core.set_locked(peer, true).await.unwrap();
    assert!(a.core.export_chat(peer, 0).await.is_ok());
    desk.stop().await;

    a.core.remove_avatar().await.unwrap();
    a.core
        .set_status("Outside".into(), "🌳".into(), 0, Audience::Nobody)
        .await
        .unwrap();
    let mut settings = a.core.settings().get();
    settings.read_receipts = false;
    a.core.set_settings(settings).await.unwrap();
    a.core.sync_now();
    let later = send_batch(&b, main).await;
    verify_batch(&a, peer, peer, &later).await;
    let frame = story_pair(&b, &[main]).await;
    view_story(&a, peer, frame).await;
    let desk = Phone::start_keyed("Desk", dir, ep, key).await;
    connected(&desk).await;
    desk.core.sync_now();
    choices.check(&desk).await;
    choices.finish(&desk).await;
    assert!(!desk.core.is_request(peer).await.unwrap());
    assert!(desk.core.clear_pin().await.is_err());
    verify_batch(&desk, peer, peer, &later).await;
    verify_preferences(&desk, peer, false).await;
    assert!(desk.core.group_info(channel).await.unwrap().channel);
    desk.chats_until(|list| {
        list.iter()
            .any(|r| r.id == peer && r.timer_secs == 86_400)
            .then_some(())
    })
    .await;
    assert!(
        desk.core
            .stored_files()
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == first.photo && f.locked)
    );
    assert!(desk.core.export_chat(peer, 0).await.is_err());
    desk.core.set_locked(peer, false).await.unwrap();
    assert!(desk.core.export_chat(peer, 0).await.is_ok());
    assert!(!desk.core.stories_enabled().await.unwrap());
    assert!(
        desk.core
            .post_story(vec![peer], "Disabled".into(), 0, 0, String::new(), vec![])
            .await
            .is_err()
    );
    assert!(desk.core.stories().await.unwrap().is_empty());
    assert!(desk.core.story_media(peer, frame).await.is_err());
    until(&mut desk.core.settings().changes(), 60, |s| {
        (!s.read_receipts).then_some(())
    })
    .await;
    until(&mut desk.core.profile().changes(), 60, |p| {
        p.status
            .as_ref()
            .is_some_and(|s| s.text == "Outside")
            .then_some(())
    })
    .await;
    assert!(desk.core.avatar(main).await.unwrap().is_none());
    assert_eq!(desk.core.settings().get().status, Audience::Nobody);
    assert!(b.core.story_viewers(frame).await.unwrap().is_empty());
    assert_eq!(a.core.devices().await.unwrap().len(), 2);
    desk.stop().await;
    b.stop().await;
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn interrupted_upload_and_outbox_survive_a_cold_sender_restart() {
    let Some(mut stack) = servers().await else {
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let key = random_key();
    let dir = data.path().join("a");
    let mut a = Phone::start_keyed("Ana", dir.clone(), &stack.endpoint, key).await;
    let mut b = Phone::start("Ben", data.path().join("b"), &stack.endpoint).await;
    let (author, peer) = contacts(&mut a, &mut b).await;
    a.core.set_avatar(photo().bytes).await.unwrap();
    let before = a.core.profile().get().avatar;
    let committed = a
        .core
        .send_files(peer, vec![photo()], "original".into())
        .await
        .unwrap()[0];
    assert_eq!(b.receives(author).await, committed);
    let choices = DeviceChoices::save(&a).await;
    a.core.go_offline().unwrap();
    b.core.go_offline().unwrap();
    stack.stop_lab();
    assert!(a.core.close_ticket(choices.ticket.clone()).await.is_err());
    assert!(a.core.revoke_call_link(choices.call.clone()).await.is_err());
    assert!(a.core.devices().await.is_err());
    assert!(a.core.factors().await.is_err());
    assert!(a.core.invite_allowance().await.is_err());
    assert!(a.core.refresh_plan().await.is_err());
    assert!(a.core.set_avatar(vec![3; 4096]).await.is_err());
    assert!(a.core.profile().get().avatar == before);
    let mut changed = a.core.settings().get();
    let old = changed.discoverable;
    changed.discoverable = !old;
    assert!(a.core.set_settings(changed).await.is_err());
    assert_eq!(a.core.settings().get().discoverable, old);
    a.core
        .edit(peer, committed, "offline".into())
        .await
        .unwrap();
    save_preferences(&a, peer).await;
    locked_files(&a, peer, author, committed).await;
    let pending = send_batch(&a, peer).await;
    for id in [
        pending.text,
        pending.sticker,
        pending.quiz,
        pending.place,
        pending.photo,
    ] {
        assert_eq!(
            a.core.message(author, id).await.unwrap().unwrap().status,
            Status::Sending
        );
    }
    a.core.set_close_friends(vec![peer]).await.unwrap();
    assert!(
        a.core
            .post_story(
                vec![peer],
                "No network".into(),
                1,
                0,
                "image/jpeg".into(),
                photo().bytes
            )
            .await
            .is_err()
    );
    assert!(a.core.stories().await.unwrap().is_empty());
    a.stop().await;
    stack.launch_all().await;
    b.core.reconnect().unwrap();
    connected(&b).await;
    let a = Phone::start_keyed("Ana", dir, &stack.endpoint, key).await;
    connected(&a).await;
    choices.check(&a).await;
    choices.finish(&a).await;
    verify_preferences(&a, peer, true).await;
    assert_eq!(a.core.close_friends().await.unwrap(), vec![peer]);
    assert!(a.core.avatar(author).await.unwrap().unwrap() == photo().bytes);
    assert_eq!(a.core.settings().get().discoverable, old);
    verify_batch(&b, author, author, &pending).await;
    verify_batch(&a, peer, author, &pending).await;
    for phone in [&a, &b] {
        wait_for("the queued caption", async || {
            matches!(
                phone.core.message(author,committed).await.unwrap().unwrap().body,
                MessageBody::Image{caption,..} if caption=="offline"
            )
        })
        .await;
    }
    assert!(b.core.stories().await.unwrap().is_empty());
    b.stop().await;
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn group_and_channel_resume_without_reopening_consumed_media() {
    use songbird_session::{Found, Role};
    let Some(mut stack) = servers().await else {
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("reader");
    let key = random_key();
    let mut a = Phone::start("Ana", data.path().join("owner"), &stack.endpoint).await;
    let mut b = Phone::start_keyed("Ben", dir.clone(), &stack.endpoint, key).await;
    a.core.set_app_focused(true);
    b.core.set_app_focused(true);
    let (author, peer) = contacts(&mut a, &mut b).await;
    a.core.refresh_profile(peer).await.unwrap();
    b.core.refresh_profile(author).await.unwrap();
    let group = listed(|| a.core.create_group("Trail".into(), vec![peer])).await;
    let channel = a.core.create_channel("Forecast".into()).await.unwrap();
    let link = a
        .core
        .create_group_link(channel, false, 86400, 1)
        .await
        .unwrap();
    assert_eq!(
        b.core.join_by_link(link).await.unwrap(),
        Found::WaitingForApproval
    );
    for chat in [group, channel] {
        wait_for(
            if chat == group {
                "group membership"
            } else {
                "channel membership"
            },
            async || b.core.group_info(chat).await.is_ok(),
        )
        .await;
    }
    let once = a.core.send_view_once(peer, photo()).await.unwrap();
    wait_for("view once", async || {
        b.core.message(author, once).await.unwrap().is_some()
    })
    .await;
    assert!(b.core.file(author, once, 0).await.unwrap() == photo().bytes);
    b.core.consume_view_once(author, once).await.unwrap();
    let frame = story_pair(&a, &[peer]).await;
    view_story(&b, author, frame).await;
    wait_story_viewers(&a, frame, &[peer]).await;
    b.core.set_app_focused(false);
    cycle_link(&b).await;
    assert_eq!(b.core.group_info(group).await.unwrap().members.len(), 2);
    assert_eq!(
        b.core.group_info(channel).await.unwrap().my_role,
        Role::ReadOnly
    );
    b.core.go_offline().unwrap();
    a.core.go_offline().unwrap();
    stack.stop_lab();
    assert!(b.core.file(author, once, 0).await.is_err());
    assert!(b.core.consume_view_once(author, once).await.is_err());
    assert_eq!(a.core.story_viewers(frame).await.unwrap(), vec![peer]);
    assert_eq!(a.core.close_friends().await.unwrap(), vec![peer]);
    save_preferences(&b, channel).await;
    verify_preferences(&b, channel, true).await;
    assert!(
        b.core
            .send_text(channel, "denied".into(), None)
            .await
            .is_err()
    );
    let reply = b
        .core
        .send_text(group, "queued".into(), None)
        .await
        .unwrap();
    let post = a
        .core
        .send_text(channel, "rain".into(), None)
        .await
        .unwrap();
    for (phone, sender, id) in [(&b, peer, reply), (&a, author, post)] {
        assert_eq!(
            phone
                .core
                .message(sender, id)
                .await
                .unwrap()
                .unwrap()
                .status,
            Status::Sending
        );
    }
    b.stop().await;
    stack.launch_all().await;
    a.core.reconnect().unwrap();
    connected(&a).await;
    let b = Phone::start_keyed("Ben", dir.clone(), &stack.endpoint, key).await;
    b.core.set_app_focused(true);
    connected(&b).await;
    verify_preferences(&b, channel, true).await;
    assert_eq!(
        b.core.group_info(channel).await.unwrap().my_role,
        Role::ReadOnly
    );
    assert_eq!(b.core.group_info(group).await.unwrap().members.len(), 2);
    assert!(
        b.core
            .send_text(channel, "still denied".into(), None)
            .await
            .is_err()
    );
    assert!(b.core.file(author, once, 0).await.is_err());
    assert!(b.core.consume_view_once(author, once).await.is_err());
    assert_eq!(a.core.close_friends().await.unwrap(), vec![peer]);
    view_story(&b, author, frame).await;
    for (reader, sender, id, chat) in [(&b, author, post, channel), (&a, peer, reply, group)] {
        wait_for("queued group delivery", async || {
            reader
                .core
                .message(sender, id)
                .await
                .unwrap()
                .is_some_and(|row| row.chat == chat)
        })
        .await;
    }
    assert_eq!(a.core.story_viewers(frame).await.unwrap(), vec![peer]);
    assert_eq!(a.core.delete_story(frame).await.unwrap(), 0);
    wait_retracted(&b, author, frame).await;
    b.stop().await;
    // A second cold start while the service remains available.
    let b = Phone::start_keyed("Ben", dir, &stack.endpoint, key).await;
    connected(&b).await;
    assert_eq!(b.core.group_info(group).await.unwrap().members.len(), 2);
    assert_eq!(
        b.core.group_info(channel).await.unwrap().my_role,
        Role::ReadOnly
    );
    b.stop().await;
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_read_and_lock_state_survive_a_cold_reconnect() {
    use songbird_session::Unlock;
    let Some(mut stack) = servers().await else {
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("reader");
    let key = random_key();
    let mut a = Phone::start("Ana", data.path().join("owner"), &stack.endpoint).await;
    let mut b = Phone::start_keyed("Ben", dir.clone(), &stack.endpoint, key).await;
    let (author, peer) = contacts(&mut a, &mut b).await;
    let mut settings = b.core.settings().get();
    settings.read_receipts = false;
    b.core.set_settings(settings).await.unwrap();
    let code: String = random_key()
        .iter()
        .take(6)
        .map(|byte| char::from(b'0' + byte % 10))
        .collect();
    let wrong: String = code
        .bytes()
        .map(|b| char::from(b'0' + (b - b'0' + 1) % 10))
        .collect();
    b.core.set_app_passcode(code.clone()).await.unwrap();
    assert!(b.core.app_lock_status().await.unwrap().on);
    let id = a
        .core
        .send_text(peer, "private read".into(), None)
        .await
        .unwrap();
    assert_eq!(b.receives(author).await, id);
    wait_for("delivery", async || {
        a.core.message(author, id).await.unwrap().unwrap().status == Status::Delivered
    })
    .await;
    b.core.set_app_focused(false);
    b.core.go_offline().unwrap();
    a.core.go_offline().unwrap();
    stack.stop_lab();
    assert!(
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, stack.api_admin))
            .await
            .is_err()
    );
    b.core.mark_read(author).await.unwrap();
    b.chats_until(|list| {
        list.iter()
            .any(|r| r.id == author && r.unread == 0)
            .then_some(())
    })
    .await;
    assert!(matches!(
        b.core.check_app_passcode(wrong).await.unwrap(),
        Unlock::Wrong { wrong: 1, .. }
    ));
    b.stop().await;
    stack.launch_all().await;
    a.core.reconnect().unwrap();
    connected(&a).await;
    let b = Phone::start_keyed("Ben", dir, &stack.endpoint, key).await;
    connected(&b).await;
    let status = b.core.app_lock_status().await.unwrap();
    assert!(status.on && status.wrong == 1);
    assert_eq!(
        b.core.check_app_passcode(code).await.unwrap(),
        Unlock::Opened
    );
    assert_eq!(b.core.app_lock_status().await.unwrap().wrong, 0);
    assert!(!b.core.settings().get().read_receipts);
    b.chats_until(|list| {
        list.iter()
            .any(|r| r.id == author && r.unread == 0)
            .then_some(())
    })
    .await;
    let reply = b
        .core
        .send_text(author, "online".into(), None)
        .await
        .unwrap();
    assert_eq!(a.receives(peer).await, reply);
    assert_eq!(
        a.core.message(author, id).await.unwrap().unwrap().status,
        Status::Delivered
    );
    b.stop().await;
    a.stop().await;
}

/// A backup can be the first consumer of an account change. Park delivery
/// while leaving the API reachable, as on a phone backgrounded during export.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn backup_applies_new_records_even_when_delivery_is_parked() {
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let key = random_key();
    let dir = data.path().join("desk");
    let mut phone = Phone::start("primary", data.path().join("phone"), ep).await;
    let account = phone.register(&format!("bird{}", suffix())).await;
    phone
        .core
        .set_profile("Sandpiper".into(), "Before".into())
        .await
        .unwrap();
    let mut desk = Phone::start_keyed("linked", dir.clone(), ep, key).await;
    let code = desk.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(desk.core.accept_link(), phone.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(),LinkStep::Linked(a) if a.id == account.id));
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    connected(&desk).await;
    for (device, folder) in [(&phone, "first"), (&desk, "second")] {
        device.core.set_app_focused(true);
        device
            .core
            .set_backup_config(BackupConfig {
                destination: BackupDestination::Folder,
                folder: data.path().join(folder).display().to_string(),
                ..BackupConfig::default()
            })
            .await
            .unwrap();
    }
    desk.core.sync_now();
    until(&mut desk.core.profile().changes(), 60, |p| {
        (p.about == "Before").then_some(())
    })
    .await;
    until(&mut desk.core.history().changes(), 60, |state| {
        matches!(state, songbird_session::HistoryState::Done { .. }).then_some(())
    })
    .await;
    desk.core.go_offline().unwrap();
    // Drain any earlier sync and write a baseline snapshot before changing the phone.
    desk.core.back_up_now().await.unwrap();
    phone
        .core
        .set_profile("Sandpiper".into(), "After".into())
        .await
        .unwrap();
    let mut settings = phone.core.settings().get();
    settings.read_receipts = false;
    phone.core.set_settings(settings).await.unwrap();
    // This first backup flushes the primary's pending edits through the API.
    phone.core.back_up_now().await.unwrap();
    assert_eq!(desk.core.link().get(), Link::Off);
    assert_eq!(desk.core.profile().get().about, "Before");
    assert!(desk.core.settings().get().read_receipts);
    desk.core.back_up_now().await.unwrap();
    let adopted = desk.core.profile().get().about == "After";
    let private = !desk.core.settings().get().read_receipts;
    desk.stop().await;
    let reopened = Phone::start_keyed("reopened", dir, ep, key).await;
    let persisted = reopened.core.profile().get().about == "After";
    reopened.stop().await;
    phone.stop().await;
    assert!(
        adopted,
        "backup left profile stale (privacy updated={private}, persisted profile={persisted})"
    );
    assert!(private, "backup consumed a change in receipt privacy");
    assert!(persisted, "profile remained stale after restart");
}
