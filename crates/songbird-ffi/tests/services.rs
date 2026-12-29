//! The core's services with no UI: real cores against the real `songbird-api` and
//! `songbird-delivery` on the compose stack, as the phones will use them: onboarding with a
//! username, finding each other by username and by link, the chat list and its state, the
//! conversation (replies, reactions, edits, deletes, polls, places, contacts, events, stars),
//! contacts, groups, settings and files.
//!
//! Needs the stack and its settings in the environment (see `common`); skipped without them
//! unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod common;

use common::phone::{Phone, text};
use common::{listed, random_key, servers, until};
use songbird_session::{
    Audience, CoreError, CoreEvent, Found, MessageBody, MessageItem, NoticeKind, OutgoingFile,
    Received, Rsvp, SavedContact,
};
use std::time::Duration;
use tokio::time::timeout;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_services_work_end_to_end_with_no_ui() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let mut cy = Phone::start("cy", data.path().join("cy"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let (ana_name, ben_name, cy_name) = (
        format!("ana{suffix}"),
        format!("ben{suffix}"),
        format!("cy{suffix}"),
    );

    // --- Onboarding: an account with its username; a name taken is refused, in words.
    let a = ana.register(&ana_name).await;
    let b = ben.register(&ben_name).await;
    let c = cy.register(&cy_name).await;
    assert_eq!(
        ana.core.profile().get().username.as_deref(),
        Some(ana_name.as_str())
    );
    let taken = ben.core.claim_username(ana_name.clone()).await;
    assert_eq!(
        taken,
        Err(CoreError::Refused(
            "That username is taken. Try another one.".into()
        ))
    );
    assert!(matches!(
        ben.core.claim_username("1bad".into()).await,
        Err(CoreError::Invalid(_))
    ));
    ana.core
        .set_profile("Ana".into(), "Architect".into())
        .await
        .unwrap();
    ben.core
        .set_profile("Ben".into(), String::new())
        .await
        .unwrap();

    // --- Finding someone: by username, by @username, by link; never oneself.
    assert_eq!(
        ana.core.find(format!("@{ben_name}")).await.unwrap(),
        Found::Account {
            account: b.id,
            username: ben_name.clone()
        }
    );
    assert_eq!(
        ana.core.find(ana_name.clone()).await,
        Err(CoreError::Refused("That's you.".into()))
    );
    assert_eq!(
        ana.core.find(format!("nobody{suffix}")).await,
        Err(CoreError::Refused(
            "No one on Songbird has that username.".into()
        ))
    );
    let link = cy.core.make_username_link().await.unwrap();
    assert_eq!(cy.core.username_link().await.unwrap(), Some(link.clone()));
    assert_eq!(
        ben.core.find(link.clone()).await.unwrap(),
        Found::Account {
            account: c.id,
            username: cy_name.clone()
        }
    );
    // A new link retires the old one.
    let again = cy.core.make_username_link().await.unwrap();
    assert_ne!(again, link);
    assert_eq!(
        ben.core.find(link).await,
        Err(CoreError::Refused(
            "This link no longer works. Ask them for a new one.".into()
        ))
    );
    let invites = ana.core.invite_allowance().await.unwrap();
    assert!(!invites.invite_only);

    // --- The conversation: a text, its request, a reply, the list and its state.
    let hello = ana
        .core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    let got = ben.receives(a.id).await;
    assert_eq!(got, hello);
    // Ben's app isn't in front: the message notifies, as the rules decide.
    let notice = ben
        .event(30, |e| match e {
            CoreEvent::Notice(n) if n.chat == a.id => Some(n.clone()),
            _ => None,
        })
        .await;
    assert_eq!(
        (notice.kind, notice.body.as_str()),
        (NoticeKind::Message, "hello ben")
    );
    assert!(!notice.silent);
    let row = ben
        .chats_until(|l| l.iter().find(|c| c.id == a.id && c.unread == 1).cloned())
        .await;
    assert!(row.request);
    // Ana's profile reached ben with her first message.
    let known = timeout(Duration::from_secs(20), async {
        loop {
            let k = ben.core.known(a.id).await.unwrap();
            if k.name == "Ana" {
                return k;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("ana's profile didn't reach ben");
    assert_eq!(known.about, "Architect");
    ben.core.accept_request(a.id).await.unwrap();
    let reply = ben
        .core
        .send_text(a.id, "hi ana".into(), Some((a.id, hello)))
        .await
        .unwrap();
    ana.receives(b.id).await;
    ben.core.mark_read(a.id).await.unwrap();
    ben.chats_until(|l| {
        l.iter()
            .find(|c| c.id == a.id && c.unread == 0 && !c.request)
            .map(|_| ())
    })
    .await;
    ana.core.open_chat(b.id, 50).await.unwrap();
    let shown = ana
        .conversation_until(|m| (m.len() == 2).then(|| m.to_vec()))
        .await;
    assert_eq!(text(&shown[0]), "hello ben");
    assert!(shown[0].mine);
    assert_eq!(text(&shown[1]), "hi ana");
    let quote = shown[1].reply_to.clone().expect("the reply quotes");
    assert_eq!(
        (quote.author, quote.id, quote.text.as_str()),
        (a.id, hello, "hello ben")
    );

    // A reaction, an edit and a delete reach the other side and show in the conversation.
    ana.core
        .react(b.id, b.id, reply, "👍".into())
        .await
        .unwrap();
    ben.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::Reaction { id, .. }) if *id == reply)
            .then_some(())
    })
    .await;
    // A reaction to one of ben's messages notifies him.
    let notice = ben
        .event(30, |e| match e {
            CoreEvent::Notice(n) if n.kind == NoticeKind::Reaction => Some(n.clone()),
            _ => None,
        })
        .await;
    assert_eq!(notice.chat, a.id);
    assert_eq!(notice.body, "Ana reacted 👍 to your message");
    ana.conversation_until(|m| {
        m.iter()
            .find(|x| x.id == reply && x.reactions.iter().any(|r| r.emoji == "👍" && r.mine))
            .map(|_| ())
    })
    .await;
    ana.core
        .edit(b.id, hello, "hello there, ben".into())
        .await
        .unwrap();
    ben.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::Edited { id, .. }) if *id == hello).then_some(())
    })
    .await;
    let edited = ben.core.message(a.id, hello).await.unwrap().unwrap();
    assert_eq!(text(&edited), "hello there, ben");
    assert!(edited.edited);
    ana.core.delete_for_everyone(b.id, hello).await.unwrap();
    ben.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::Deleted { id, .. }) if *id == hello).then_some(())
    })
    .await;
    let gone = ben.core.message(a.id, hello).await.unwrap().unwrap();
    assert_eq!(gone.body, MessageBody::Deleted);

    // A poll and a vote.
    let poll = ana
        .core
        .send_poll(
            b.id,
            "Lunch?".into(),
            vec!["Pizza".into(), "Sushi".into()],
            false,
            None,
        )
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.vote(a.id, a.id, poll, vec![1]).await.unwrap();
    let tally = timeout(Duration::from_secs(30), async {
        loop {
            let m = ana.core.message(a.id, poll).await.unwrap().unwrap();
            if let MessageBody::Poll { options, .. } = &m.body
                && options
                    .get(1)
                    .is_some_and(|o| o.votes == 1 && o.voters == [b.id])
            {
                return m;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("ben's vote didn't reach ana");
    assert!(matches!(
        tally.body,
        MessageBody::Poll { closed: false, .. }
    ));
    assert!(matches!(
        ana.core
            .send_poll(b.id, "?".into(), vec!["one".into()], false, None)
            .await,
        Err(CoreError::Invalid(_))
    ));

    for (multiple, answer) in [(true, 0), (false, 2)] {
        assert!(matches!(
            ana.core
                .send_poll(
                    b.id,
                    "Quiz?".into(),
                    vec!["A".into(), "B".into()],
                    multiple,
                    Some(answer)
                )
                .await,
            Err(CoreError::Invalid(_))
        ));
    }
    let quiz = ana
        .core
        .send_poll(
            b.id,
            "Quiz?".into(),
            vec!["A".into(), "B".into()],
            false,
            Some(0),
        )
        .await
        .unwrap();
    ben.receives(a.id).await;
    assert!(matches!(
        ben.core.message(a.id, quiz).await.unwrap().unwrap().body,
        MessageBody::Poll {
            correct_option: Some(0),
            multiple: false,
            ..
        }
    ));

    // Stars follow the account (a record), the chat's state too.
    ana.core.set_starred(b.id, b.id, reply, true).unwrap();
    let starred = ana.core.starred().await.unwrap();
    assert_eq!(starred.iter().map(|m| m.id).collect::<Vec<_>>(), [reply]);
    // A pinned message: the chat's pinned list on both sides.
    ana.core
        .pin(b.id, b.id, reply, 24 * 3600, false)
        .await
        .unwrap();
    let pins = ana.core.pinned(b.id).await.unwrap();
    assert_eq!(pins.iter().map(|m| m.id).collect::<Vec<_>>(), [reply]);
    assert!(pins[0].pinned && pins[0].starred);
    let at_ben = timeout(Duration::from_secs(20), async {
        loop {
            let p = ben.core.pinned(a.id).await.unwrap();
            if !p.is_empty() {
                return p;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the pin didn't reach ben");
    assert_eq!(at_ben[0].id, reply);
    ana.core.set_pinned(b.id, true).unwrap();
    ana.core.set_muted_until(b.id, u64::MAX).unwrap();
    // Chat themes are Plus's (tests/plans.rs sets one on Plus); the default is everyone's.
    assert!(matches!(
        ana.core.set_chat_theme(b.id, 3),
        Err(CoreError::Refused(_))
    ));
    ana.core.set_chat_theme(b.id, 0).unwrap();
    let row = ana
        .chats_until(|l| l.iter().find(|c| c.id == b.id && c.state.pinned).cloned())
        .await;
    assert!(row.muted && row.state.theme == 0);
    assert!(ana.core.set_chat_theme(b.id, 99).is_err());
    ana.core
        .set_draft(b.id, "half a thought".into())
        .await
        .unwrap();
    ana.chats_until(|l| {
        l.iter()
            .find(|c| c.id == b.id && c.draft == "half a thought")
            .map(|_| ())
    })
    .await;
    let found = ana.core.search("ana".into(), 10).await.unwrap();
    assert!(found.iter().any(|h| h.id == reply && h.chat == b.id));

    // --- Groups: created, a place, a contact and an event reach every member.
    cy.core.find(ana_name.clone()).await.unwrap();
    ana.core.find(cy_name.clone()).await.unwrap();
    common::phone::group_contacts(&mut ana, &mut ben, &mut cy).await;
    let gid = listed(|| ana.core.create_group("Weekend".into(), vec![b.id, c.id])).await;
    ben.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::GroupUpdated { group, .. }) if *group == gid)
            .then_some(())
    })
    .await;
    cy.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::GroupUpdated { group, .. }) if *group == gid)
            .then_some(())
    })
    .await;
    let info = ana.core.group_info(gid).await.unwrap();
    let mut defaults = ben.core.settings().get();
    defaults.group_tone = "Pip".into();
    ben.core.set_settings(defaults).await.unwrap();
    for (choice, expected) in [
        ("", "Pip"),
        ("Flutter", "Flutter"),
        ("None", "None"),
        ("", "Pip"),
    ] {
        ben.core.set_chat_tone(gid, choice.into()).unwrap();
        ana.core
            .send_text(gid, "Group sound".into(), None)
            .await
            .unwrap();
        let notice = ben
            .event(30, |e| match e {
                CoreEvent::Notice(n) if n.chat == gid => Some(n.clone()),
                _ => None,
            })
            .await;
        assert!(notice.group);
        assert_eq!(notice.tone, expected);
        assert_eq!(notice.silent, expected == "None");
    }
    assert_eq!(info.title, "Weekend");
    assert_eq!(info.members.len(), 3);
    ana.core
        .send_location(gid, 44.4268, 26.1025, "Old Town".into(), String::new())
        .await
        .unwrap();
    ana.core
        .send_contact(gid, Some(c.id), "Cy".into(), cy_name.clone())
        .await
        .unwrap();
    let hike = ana
        .core
        .send_event(
            gid,
            "Hike".into(),
            String::new(),
            1_900_000_000_000,
            0,
            "Bucegi".into(),
        )
        .await
        .unwrap();
    ben.core.open_chat(gid, 50).await.unwrap();
    ben
        .conversation_until(|m| {
            let place = m.iter().any(|x| {
                matches!(&x.body, MessageBody::Location { label, .. } if label == "Old Town")
            });
            let card = m.iter().any(|x| {
                matches!(&x.body, MessageBody::Contact { account, .. } if *account == Some(c.id))
            });
            let event = m.iter().any(|x| {
                matches!(&x.body, MessageBody::Event { title, place, .. } if title == "Hike" && place == "Bucegi")
            });
            (place && card && event).then_some(())
        })
        .await;
    // Answers to the event reach everyone; each person's last answer counts.
    ben.core.rsvp(gid, a.id, hike, Rsvp::Maybe).await.unwrap();
    ben.core.rsvp(gid, a.id, hike, Rsvp::Going).await.unwrap();
    cy.event(30, |e| {
        matches!(e,CoreEvent::Received(Received::Message(m)) if m.chat == gid && m.id == hike)
            .then_some(())
    })
    .await;
    cy.core.rsvp(gid, a.id, hike, Rsvp::Declined).await.unwrap();
    let answers = |m: &MessageItem| match &m.body {
        MessageBody::Event {
            going,
            maybe,
            declined,
            mine,
            ..
        } => (*going, *maybe, *declined, *mine),
        _ => (0, 0, 0, None),
    };
    timeout(Duration::from_secs(30), async {
        loop {
            let m = ana.core.message(a.id, hike).await.unwrap().unwrap();
            if answers(&m) == (1, 0, 1, None) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the answers didn't reach ana");
    let at_ben = ben.core.message(a.id, hike).await.unwrap().unwrap();
    assert_eq!(answers(&at_ben).3, Some(Rsvp::Going));
    assert!(matches!(
        ana.core.rsvp(gid, a.id, gid, Rsvp::Going).await,
        Err(CoreError::Invalid(_))
    ));
    ana.core
        .set_group_info(gid, Some("Long weekend".into()), None)
        .await
        .unwrap();
    ben.chats_until(|l| {
        l.iter()
            .find(|c| c.id == gid && c.title == "Long weekend")
            .map(|_| ())
    })
    .await;

    // A group upload is already in local history before the MLS send.
    // The completed object must reach both devices with the original id.
    ana.core.set_timer(gid, 86400).await.unwrap();
    ben.event(30, |e| matches!(e, CoreEvent::Received(Received::TimerChanged { chat, secs:86400, .. }) if *chat == gid).then_some(())).await;
    let bytes = vec![19u8; 128_000];
    let file = ana
        .core
        .send_files(
            gid,
            vec![OutgoingFile {
                bytes: bytes.clone(),
                mime: "application/octet-stream".into(),
                name: "group.bin".into(),
                ..OutgoingFile::default()
            }],
            "group file".into(),
        )
        .await
        .unwrap()[0];
    for phone in [&mut ben, &mut cy] {
        phone.event(30, |e| matches!(e, CoreEvent::Received(Received::Message(m)) if m.id == file && m.chat == gid).then_some(())).await;
        assert_eq!(phone.core.file(a.id, file, 0).await.unwrap(), bytes);
    }
    assert!(matches!(
        ana.core.message(a.id, file).await.unwrap().unwrap().status,
        songbird_session::Status::Sent
            | songbird_session::Status::Delivered
            | songbird_session::Status::Read
    ));
    ana.core.set_timer(gid, 0).await.unwrap();

    // --- Contacts: saved as records, A to Z.
    let id = ana
        .core
        .save_contact(SavedContact {
            name: "Ben B".into(),
            username: ben_name.clone(),
            groups: vec!["Work".into()],
            ..SavedContact::default()
        })
        .unwrap();
    ana.core
        .save_contact(SavedContact {
            name: "aaron".into(),
            ..SavedContact::default()
        })
        .unwrap();
    let names: Vec<String> = ana
        .core
        .contacts()
        .get()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(names, ["aaron", "Ben B"]);
    assert_eq!(
        ana.core.saved_by_username(&ben_name).unwrap().map(|c| c.id),
        Some(id)
    );

    // After both sides have accepted each other, a custom absolute deadline must
    // survive encryption and profile refresh. Narrowing must not expose the new text.
    let deadline = 4_102_444_860_000;
    for (audience, expect_visible) in [(Audience::Contacts, true), (Audience::Nobody, false)] {
        let previous = ben.core.known(a.id).await.unwrap().version;
        let words = if expect_visible { "Focus" } else { "Private" };
        ana.core
            .set_status(words.into(), "💼".into(), deadline, audience)
            .await
            .unwrap();
        assert_eq!(ana.core.settings().get().status, audience);
        timeout(Duration::from_secs(20), async {
            loop {
                let profile = ben.core.known(a.id).await.unwrap();
                assert_ne!(
                    profile.status.as_ref().map(|line| line.text.as_str()),
                    Some("Private")
                );
                if profile.version > previous && profile.status.is_some() == expect_visible {
                    if let Some(line) = profile.status {
                        assert_eq!(
                            (line.text.as_str(), line.emoji.as_str(), line.expires_ms),
                            ("Focus", "💼", deadline)
                        );
                    }
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!("status change did not reach contact, expected visible = {expect_visible}")
        });
    }
    ana.core.clear_status().await.unwrap();

    // A private story has no chat row, recipient list, or automatic media download.
    assert_eq!(
        ben.core.story_contacts(1).await.unwrap(),
        Vec::<[u8; 16]>::new()
    );
    assert_eq!(ana.core.story_policy().await.unwrap(), 3);
    ana.core.set_story_policy(2).await.unwrap();
    let before = ben
        .core
        .chats()
        .get()
        .into_iter()
        .find(|c| c.id == a.id)
        .unwrap()
        .unread;
    ana.core.set_close_friends(vec![b.id]).await.unwrap();
    assert_eq!(ana.core.close_friends().await.unwrap(), vec![b.id]);
    assert!(
        ana.core
            .post_story(vec![], "story".into(), 1, 0, String::new(), vec![])
            .await
            .is_err()
    );
    let media = vec![7u8; 16_384];
    assert_eq!(
        ana.core
            .post_story(
                vec![b.id],
                "story".into(),
                1,
                0,
                "image/jpeg".into(),
                media.clone()
            )
            .await
            .unwrap(),
        1
    );
    let frame = timeout(Duration::from_secs(20), async {
        loop {
            if let Some(frame) = ben.core.stories().await.unwrap().pop() {
                break frame;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(frame.author, a.id);
    assert_eq!(frame.post.text, "story");
    assert_eq!(
        ben.core.story_media(frame.author, frame.id).await.unwrap(),
        media
    );
    assert!(cy.core.stories().await.unwrap().is_empty());
    assert_eq!(
        ben.core
            .chats()
            .get()
            .into_iter()
            .find(|c| c.id == a.id)
            .unwrap()
            .unread,
        before
    );
    let own = ana.core.stories().await.unwrap().pop().unwrap();
    assert_eq!((own.author, own.id), (a.id, frame.id));
    assert!(!own.seen && !frame.seen);
    assert_eq!(ana.core.story_media(a.id, own.id).await.unwrap(), media);
    assert!(ben.core.delete_story(own.id).await.is_err());
    let mut prefs = ben.core.settings().get();
    let receipts = prefs.read_receipts;
    prefs.read_receipts = false;
    ben.core.set_settings(prefs.clone()).await.unwrap();
    ben.core.view_story(a.id, frame.id).await.unwrap();
    assert!(frame.post.allow_likes && frame.post.allow_replies);
    assert_eq!(
        ben.core.take_story_alerts().await.unwrap(),
        Vec::<[u8; 16]>::new()
    );
    ben.core
        .respond_story(a.id, frame.id, Some(true), String::new())
        .await
        .unwrap();
    ben.core
        .respond_story(a.id, frame.id, None, "👏".into())
        .await
        .unwrap();
    timeout(Duration::from_secs(15), async {
        while ana.core.story_responses(own.id).await.unwrap().len() != 2 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(ana.core.new_story_likes().await.unwrap(), 1);
    let activity = ana.core.story_activity(own.id).await.unwrap();
    assert_eq!(activity.len(), 1, "one row for each person");
    assert!(activity[0].liked && !activity[0].seen && activity[0].answers == ["👏"]);
    assert_eq!(ana.core.new_story_likes().await.unwrap(), 0, "looked at");
    assert!(
        cy.core
            .respond_story(a.id, frame.id, None, "hello".into())
            .await
            .is_err()
    );
    let target = songbird_session::SendTarget::Story {
        author: a.id,
        id: frame.id,
    };
    assert!(cy.core.send_sticker(target, None, 0).await.is_err());
    let sticker = ben.core.send_sticker(target, None, 0).await.unwrap();
    let poll = ben
        .core
        .send_poll(
            target,
            "Coffee?".into(),
            vec!["Yes".into(), "No".into()],
            false,
            None,
        )
        .await
        .unwrap();
    let doc = ben
        .core
        .send_files(
            target,
            vec![OutgoingFile {
                bytes: bytes.clone(),
                mime: "application/octet-stream".into(),
                name: "story.bin".into(),
                ..OutgoingFile::default()
            }],
            "Here you go".into(),
        )
        .await
        .unwrap()[0];
    for id in [sticker, poll, doc] {
        timeout(Duration::from_secs(30), async {
            loop {
                if let Some(message) = ana.core.message(b.id, id).await.unwrap() {
                    let quote = message.reply_to.unwrap();
                    assert!(quote.story);
                    assert_eq!((quote.author, quote.id), (a.id, frame.id));
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap();
    }
    assert_eq!(ana.core.file(b.id, doc, 0).await.unwrap(), bytes);
    ben.core.set_story_delivery(a.id, 2).await.unwrap();
    assert!(ben.core.send_sticker(target, None, 0).await.is_err());
    assert!(ben.core.stories().await.unwrap().is_empty());
    assert!(
        ben.core
            .respond_story(a.id, frame.id, None, "hidden".into())
            .await
            .is_err()
    );
    ben.core.set_story_delivery(a.id, 0).await.unwrap();
    let local = ben.core.stories().await.unwrap();
    assert!(local.iter().any(|f| f.id == frame.id && f.liked));
    assert!(local.iter().any(|f| f.id == frame.id && f.seen));
    assert_eq!(
        ana.core.story_viewers(own.id).await.unwrap(),
        Vec::<[u8; 16]>::new()
    );
    prefs.read_receipts = true;
    ben.core.set_settings(prefs.clone()).await.unwrap();
    for _ in 0..2 {
        ben.core.view_story(a.id, frame.id).await.unwrap();
    }
    timeout(Duration::from_secs(15), async {
        while ana.core.story_viewers(own.id).await.unwrap() != vec![b.id] {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    prefs.read_receipts = receipts;
    ben.core.set_settings(prefs).await.unwrap();
    assert_eq!(
        ana.core
            .post_story(vec![b.id], "second".into(), 1, 0, String::new(), vec![])
            .await
            .unwrap(),
        1
    );
    assert_eq!(ana.core.stories().await.unwrap().len(), 2);
    assert_eq!(ana.core.delete_story(own.id).await.unwrap(), 0);
    assert!(ana.core.story_media(a.id, own.id).await.is_err());
    timeout(Duration::from_secs(15), async {
        loop {
            let posts = ben.core.stories().await.unwrap();
            if posts.len() == 1 && posts[0].post.text == "second" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert!(ben.core.stories_enabled_now());
    ben.core.set_stories_enabled(false).await.unwrap();
    assert!(!ben.core.stories_enabled_now());
    assert!(ben.core.stories().await.unwrap().is_empty());
    assert!(ben.core.story_media(frame.author, frame.id).await.is_err());
    assert!(
        ben.core
            .post_story(vec![a.id], "off".into(), 0, 0, String::new(), vec![])
            .await
            .is_err()
    );
    ben.core.set_stories_enabled(true).await.unwrap();
    assert!(ben.core.stories_enabled_now());
    assert!(ben.core.stories().await.unwrap().is_empty());

    // --- Settings: checked, written, and what the profile holds follows the audiences.
    let mut s = ana.core.settings().get();
    s.about = Audience::Nobody;
    s.read_receipts = false;
    ana.core.set_settings(s.clone()).await.unwrap();
    assert_eq!(ana.core.settings().get(), s);
    let mut bad = s.clone();
    bad.default_reactions.pop();
    assert!(matches!(
        ana.core.set_settings(bad).await,
        Err(CoreError::Invalid(_))
    ));
    let mut server = s.clone();
    server.discoverable = false;
    ana.core.set_settings(server).await.unwrap();
    assert!(!ana.core.server_settings().await.unwrap().discoverable);
    // Not discoverable: nobody finds her by username any more.
    assert!(ben.core.find(ana_name.clone()).await.is_err());

    // --- Files: a photo goes up off the actor and comes down on the other side. Its upload
    // shows in `uploads` while it goes and leaves the list once sent.
    let photo = vec![7u8; 400_000];
    let mut ups = ana.core.uploads().changes();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = std::sync::Arc::clone(&seen);
    let watching = tokio::spawn(async move {
        while let Some(list) = ups.next().await {
            record.lock().unwrap().extend(list);
        }
    });
    let ids = ana
        .core
        .send_files(
            b.id,
            vec![OutgoingFile {
                bytes: photo.clone(),
                mime: "application/octet-stream".into(),
                name: "notes.bin".into(),
                ..OutgoingFile::default()
            }],
            "the notes".into(),
        )
        .await
        .unwrap();
    let got = ids[0];
    ben.event(30, |e| match e {
        CoreEvent::Received(Received::Message(m)) if m.id == got => Some(()),
        _ => None,
    })
    .await;
    until(&mut ana.core.uploads().changes(), 30, |l| {
        l.is_empty().then_some(())
    })
    .await;
    watching.abort();
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .any(|u| u.message == got && u.files == 1 && u.size > 400_000 && !u.paused),
        "the upload never showed: {seen:?}"
    );
    assert!(seen.iter().all(|u| u.sent <= u.size));
    // A document on Wi-Fi downloads by itself (the default setting): no tap needed.
    timeout(Duration::from_secs(30), async {
        loop {
            if ben
                .core
                .message(a.id, got)
                .await
                .unwrap()
                .unwrap()
                .downloaded
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the document didn't download by itself");
    let file = ben.core.file(a.id, got, 0).await.unwrap();
    assert_eq!(file, photo);
    let shown = ben.core.message(a.id, got).await.unwrap().unwrap();
    assert!(
        matches!(&shown.body, MessageBody::File { name, size, .. } if name == "notes.bin" && *size == 400_000)
    );

    // On a metered link, documents wait for a tap (the default): fetched only when asked.
    ben.core.set_metered(true);
    let second = ana
        .core
        .send_files(
            b.id,
            vec![OutgoingFile {
                bytes: vec![9u8; 2_000],
                mime: "application/pdf".into(),
                name: "plan.pdf".into(),
                ..OutgoingFile::default()
            }],
            String::new(),
        )
        .await
        .unwrap()[0];
    ben.event(30, |e| match e {
        CoreEvent::Received(Received::Message(m)) if m.id == second => Some(()),
        _ => None,
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        !ben.core
            .message(a.id, second)
            .await
            .unwrap()
            .unwrap()
            .downloaded
    );
    assert_eq!(
        ben.core.file(a.id, second, 0).await.unwrap(),
        vec![9u8; 2_000]
    );
    assert!(
        ben.core
            .message(a.id, second)
            .await
            .unwrap()
            .unwrap()
            .downloaded
    );

    // --- Call links: made, listed, described, revoked.
    let link = ana
        .core
        .create_call_link("Standup".into(), true, true)
        .await
        .unwrap();
    assert!(link.url.contains('#') && link.lobby && link.video);
    let links = ana.core.call_links().await.unwrap();
    assert_eq!(
        links.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        ["Standup"]
    );
    let described = ana
        .core
        .describe_call_link(link.url.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(described.name, "Standup");
    let elsewhere = ben
        .core
        .describe_call_link(link.url.clone())
        .await
        .unwrap()
        .unwrap();
    assert!(elsewhere.name.is_empty(), "only its maker knows its name");
    assert_eq!(
        ana.core.describe_call_link("hello".into()).await.unwrap(),
        None
    );
    assert!(matches!(
        ana.core.create_call_link("  ".into(), false, false).await,
        Err(CoreError::Invalid(_))
    ));
    ana.core.revoke_call_link(link.url).await.unwrap();

    // The core owns a runtime, so it stops (and drops) off the test's async threads.
    for p in [ana, ben, cy] {
        let Phone { core, .. } = p;
        tokio::task::spawn_blocking(move || {
            core.stop();
        })
        .await
        .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replies_to_long_unicode_messages_keep_the_target_and_a_bounded_preview() {
    let Some(stack) = servers().await else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut sender = Phone::start("sender", dir.path().join("sender"), &stack.endpoint).await;
    let mut peer = Phone::start("peer", dir.path().join("peer"), &stack.endpoint).await;
    let suffix = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    let author = sender.register(&format!("sender{suffix:x}")).await.id;
    let viewer = peer.register(&format!("peer{suffix:x}")).await.id;
    let source = format!("Tern 🐦 {}", "مرحبا 👩🏽‍🚀 ".repeat(100));
    let original = sender
        .core
        .send_text(viewer, source.clone(), None)
        .await
        .unwrap();
    assert_eq!(peer.receives(author).await, original);
    peer.core.accept_request(author).await.unwrap();
    let reply = peer
        .core
        .send_text(author, "Reply".into(), Some((author, original)))
        .await
        .unwrap();
    assert_eq!(sender.receives(viewer).await, reply);
    let shown = sender.core.message(viewer, reply).await.unwrap().unwrap();
    let quote = shown.reply_to.unwrap();
    assert_eq!((quote.author, quote.id), (author, original));
    assert!(quote.text.len() <= 2048);
    let excerpt = quote.text.strip_suffix('…').unwrap();
    assert!(excerpt.len() > 2000 && source.starts_with(excerpt));
    assert_eq!(
        text(&peer.core.message(author, original).await.unwrap().unwrap()),
        source
    );
    peer.stop().await;
    sender.stop().await;
}
