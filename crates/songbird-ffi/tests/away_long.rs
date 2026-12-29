//! A phone that was away until entries it hadn't read were deleted (30 days): it says so, and
//! gets back into the group. Against the real API and delivery service.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "synthetic test accounts"
)]
#[allow(clippy::too_many_lines, reason = "shared test stack startup")]
mod common;
use common::{
    phone::{Closed, Phone},
    random_key, servers,
};
use songbird_session::{
    Account, ChatItem, ChatNoticeKind, CoreError, CoreEvent, Received, Role, WayBack,
};
use std::time::Duration;

struct Trip {
    stack: common::Servers,
    ana: Phone,
    /// Open, or `away`.
    ben: Option<Phone>,
    away: Option<Closed>,
    a: Account,
    b: Account,
    g: [u8; 16],
    _data: tempfile::TempDir,
}

/// Ana's group with Ben in it, and one message Ben has read.
async fn trip() -> Option<Trip> {
    let stack = servers().await?;
    let data = tempfile::tempdir().unwrap();
    let mut ana = Phone::start("ana", data.path().join("a"), &stack.endpoint).await;
    let mut ben = Phone::start("ben", data.path().join("b"), &stack.endpoint).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("anna{suffix}")).await;
    let b = ben.register(&format!("benn{suffix}")).await;
    for (p, name) in [(&ana, "Ana"), (&ben, "Ben")] {
        p.core
            .set_profile(name.into(), String::new())
            .await
            .unwrap();
        p.core.set_app_focused(true);
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    ben.core
        .send_text(a.id, "hello".into(), None)
        .await
        .unwrap();
    ana.receives(b.id).await;
    ana.core.accept_request(b.id).await.unwrap();
    let g = ana
        .core
        .create_group("Trip".into(), vec![b.id])
        .await
        .unwrap();
    ben.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::GroupUpdated { group, .. }) if *group == g)
            .then_some(())
    })
    .await;
    let trip = Trip {
        stack,
        ana,
        ben: Some(ben),
        away: None,
        a,
        b,
        g,
        _data: data,
    };
    let first = trip.post("before").await;
    trip.arrives(first).await;
    Some(trip)
}

impl Trip {
    /// Ana writes to the group.
    async fn post(&self, text: &str) -> [u8; 16] {
        self.ana
            .core
            .send_text(self.g, text.into(), None)
            .await
            .unwrap()
    }

    async fn has(&self, id: [u8; 16]) -> bool {
        self.ben()
            .core
            .message(self.a.id, id)
            .await
            .unwrap()
            .is_some()
    }

    fn ben(&self) -> &Phone {
        self.ben.as_ref().expect("Ben's app is open")
    }

    /// Ben's app is closed. Only without a connection, it would still read the group when it has
    /// something else to do there.
    async fn ben_goes_away(&mut self) {
        let ben = self.ben.take().expect("Ben's app is open");
        self.away = Some(ben.close().await);
    }

    async fn ben_returns(&mut self) {
        let away = self.away.take().expect("Ben's app is closed");
        self.ben = Some(away.open(&self.stack.endpoint).await);
    }

    async fn arrives(&self, id: [u8; 16]) {
        tokio::time::timeout(Duration::from_secs(40), async {
            while !self.has(id).await {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("the message arrives");
    }

    async fn bens_chat(&self, pick: impl Fn(&ChatItem) -> bool) -> ChatItem {
        self.ben()
            .chats_until(|rows| rows.iter().find(|r| r.id == self.g && pick(r)).cloned())
            .await
    }

    async fn missed_lines(&self) -> Vec<bool> {
        self.ben().core.open_chat(self.g, 50).await.unwrap();
        self.ben()
            .core
            .conversation()
            .get()
            .notices
            .iter()
            .filter_map(|n| match n.kind {
                ChatNoticeKind::Missed { certain } => Some(certain),
                _ => None,
            })
            .collect()
    }

    /// Ben's phone finds out, says so, and asks for nothing it can't do.
    async fn finds_out(&self) {
        // The user writes, and the log refuses the place.
        let _ = self
            .ben()
            .core
            .send_text(self.g, "am I back?".into(), None)
            .await;
        let chat = self.bens_chat(|c| c.missed).await;
        assert!(chat.left_group, "read-only: nothing sent would arrive");
        assert_eq!(chat.preview, "Messages are missing", "the list says so too");
        assert!(chat.last_author.is_empty() && !chat.last_mine);
        assert_eq!(self.missed_lines().await, [true]);
        assert!(matches!(
            self.ben()
                .core
                .send_text(self.g, "again".into(), None)
                .await,
            Err(CoreError::Invalid(_))
        ));
    }

    /// Ben asks, Ana adds him again, and both can talk.
    async fn comes_back(&self) {
        let way = self.ben().core.ask_to_return(self.g).await.unwrap();
        assert_eq!(
            way,
            WayBack::Ask {
                account: self.a.id,
                name: "Ana".into()
            }
        );
        // Asking twice doesn't write the note twice.
        self.ben().core.ask_to_return(self.g).await.unwrap();
        let draft = self
            .ben()
            .chats_until(|rows| {
                rows.iter()
                    .find(|r| r.id == self.a.id && !r.draft.is_empty())
                    .map(|r| r.draft.clone())
            })
            .await;
        assert_eq!(draft.matches("Trip").count(), 1);

        self.ana.core.add_again(self.g, self.b.id).await.unwrap();
        self.bens_chat(|c| !c.left_group && !c.missed).await;
        let after = self.post("welcome back").await;
        self.arrives(after).await;
        // What was read before is still there, and so is the line about what is missing.
        assert_eq!(self.missed_lines().await, [true]);
        self.ben()
            .core
            .send_text(self.g, "thanks".into(), None)
            .await
            .unwrap();
        let members = self.ana.core.group_info(self.g).await.unwrap().members;
        assert_eq!(members.len(), 2);
    }

    async fn stop(self) {
        if let Some(ben) = self.ben {
            ben.stop().await;
        }
        self.ana.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deleted_messages_are_reported_and_the_member_returns() {
    let Some(mut t) = trip().await else { return };
    t.ben_goes_away().await;
    let lost = t.post("nobody will read this").await;
    t.stack.expire_group_entries();
    let kept = t.post("written after").await;
    t.ben_returns().await;
    t.finds_out().await;
    assert!(!t.has(lost).await && !t.has(kept).await);
    t.comes_back().await;
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_missed_change_of_members_is_reported_and_the_member_returns() {
    let Some(mut t) = trip().await else { return };
    t.ben_goes_away().await;
    // Every change of roles or members closes the epoch Ben's keys can read.
    t.ana.core.set_role(t.g, t.b.id, Role::Admin).await.unwrap();
    t.stack.expire_group_entries();
    t.ben_returns().await;
    t.finds_out().await;
    t.comes_back().await;
    t.stop().await;
}

/// The invitation was sent while Ben was still away: it is in his mailbox before his phone
/// can know that it needs one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invitation_that_came_first_brings_the_member_back() {
    let Some(mut t) = trip().await else { return };
    t.ben_goes_away().await;
    let lost = t.post("nobody will read this").await;
    t.ana.core.add_again(t.g, t.b.id).await.unwrap();
    t.stack.expire_group_entries();
    t.ben_returns().await;
    let after = t.post("welcome back").await;
    t.arrives(after).await;
    assert!(!t.has(lost).await);
    assert_eq!(t.missed_lines().await, [true], "never shown as complete");
    let chat = t.bens_chat(|c| !c.missed).await;
    assert!(!chat.left_group);
    t.stop().await;
}

/// Taken out and invited again within the 30 days: nothing is missing, and it says nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn added_again_in_time_nothing_is_reported() {
    let Some(mut t) = trip().await else { return };
    t.ben_goes_away().await;
    let read_later = t.post("still kept").await;
    t.ana.core.add_again(t.g, t.b.id).await.unwrap();
    t.ben_returns().await;
    let after = t.post("welcome back").await;
    t.arrives(after).await;
    t.arrives(read_later).await;
    assert_eq!(t.missed_lines().await, Vec::<bool>::new());
    t.stop().await;
}

/// Leaving a group this device can no longer follow closes it here.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_group_that_moved_on_can_be_left() {
    let Some(mut t) = trip().await else { return };
    t.ben_goes_away().await;
    t.post("nobody will read this").await;
    t.stack.expire_group_entries();
    t.post("written after").await;
    t.ben_returns().await;
    t.finds_out().await;
    t.ben().core.leave_group(t.g).await.unwrap();
    t.bens_chat(|c| c.left_group && !c.missed).await;
    t.stop().await;
}

/// Ana's phone dies while it adds Ben again. Wherever that was, he isn't left outside: her phone
/// finishes when it runs again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phone_that_dies_while_adding_again_finishes_later() {
    let Some(mut t) = trip().await else { return };
    let mut stopped_outside = 0;
    for ms in [0, 15, 40, 70, 110, 170] {
        let _ = tokio::time::timeout(Duration::from_millis(ms), t.ana.core.add_again(t.g, t.b.id))
            .await;
        let half = t.ana.core.group_info(t.g).await.unwrap().members.len() == 1;
        stopped_outside += u32::from(half);
        println!("after {ms} ms: half-way {half}");
        t.ana = t.ana.restart(&t.stack.endpoint).await;
        // One sent while Ben is outside isn't for him, so write until one arrives.
        tokio::time::timeout(Duration::from_secs(40), async {
            loop {
                let after = t.post("still with us?").await;
                tokio::time::sleep(Duration::from_secs(2)).await;
                if t.has(after).await {
                    break;
                }
            }
        })
        .await
        .expect("Ben is back in the group");
        let members = t.ana.core.group_info(t.g).await.unwrap().members;
        assert_eq!(members.len(), 2);
    }
    println!("stopped half-way {stopped_outside} times of 5");
    assert_eq!(t.missed_lines().await, Vec::<bool>::new());
    t.stop().await;
}
