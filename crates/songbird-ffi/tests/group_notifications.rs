//! Private groups while the app is closed: the phone is woken, reads the group, and says who
//! wrote. Against the real API, delivery and push services; only Apple is a stand-in.
//!
//! The server can't know who is in a private group, so each phone leaves a sealed address with
//! it, and a change of members takes all of them away. These tests are about what a phone that
//! nobody opens keeps receiving.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "synthetic test accounts"
)]
#[allow(clippy::too_many_lines, reason = "shared test stack startup")]
mod common;
use common::{
    phone::{Closed, Phone},
    push::PushService,
    random_key, servers, until,
};
use songbird_session::{Account, CoreEvent, Link, MUTED_ALWAYS, NoticeKind, Received};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};

type Token = [u8; 32];

/// The queue of the push service is one for the whole machine: one test at a time reads it.
static QUEUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Ben's way to delivery. It can hold the next connection up.
#[derive(Clone, Default)]
struct Way {
    hold_next: Arc<Mutex<Duration>>,
}

impl Way {
    async fn to(&self, address: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let here = listener.local_addr().unwrap();
        let hold_next = Arc::clone(&self.hold_next);
        tokio::spawn(async move {
            while let Ok((mut phone, _)) = listener.accept().await {
                let held = std::mem::take(&mut *hold_next.lock().unwrap());
                let address = address.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(held).await;
                    if let Ok(mut server) = TcpStream::connect(address).await {
                        let _ = tokio::io::copy_bidirectional(&mut phone, &mut server).await;
                    }
                });
            }
        });
        here.to_string()
    }
}

struct Trip {
    stack: common::Servers,
    push: PushService,
    /// The administrator, whose app is open.
    ana: Phone,
    /// Two members whose apps are closed.
    ben: Closed,
    cara: Closed,
    b: (Account, Token),
    c: (Account, Token),
    g: [u8; 16],
    way: Way,
    _data: tempfile::TempDir,
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

async fn joins(p: &mut Phone, g: [u8; 16]) {
    p.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::GroupUpdated { group, .. }) if *group == g)
            .then_some(())
    })
    .await;
}

/// Ana's group with Ben and Cara, whose phones left their addresses and were put away.
async fn trip() -> Option<Trip> {
    let turn = QUEUE.lock().await;
    let stack = servers().await?;
    let push = PushService::start(&stack).await?;
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let (mut ana, _) = Phone::with_media("ana", data.path().join("a"), ep).await;
    let way = Way::default();
    // An account keeps the addresses it was made with.
    let mut over = ep.clone();
    over.ws_addr = way.to(over.ws_addr).await;
    let mut ben = Phone::start("ben", data.path().join("b"), &over).await;
    let mut cara = Phone::start("cara", data.path().join("c"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    ana.register(&format!("anna{suffix}")).await;
    let b = ben.register(&format!("benn{suffix}")).await;
    let c = cara.register(&format!("cara{suffix}")).await;
    common::phone::group_contacts(&mut ana, &mut ben, &mut cara).await;
    let (b, c) = ((b, random_key()), (c, random_key()));
    for (p, token) in [(&ana, random_key()), (&ben, b.1), (&cara, c.1)] {
        p.core
            .set_apns_tokens(token.to_vec(), Some(random_key().to_vec()))
            .await
            .unwrap();
    }
    let g = ana
        .core
        .create_group("Trip".into(), vec![b.0.id, c.0.id])
        .await
        .unwrap();
    tokio::join!(joins(&mut ben, g), joins(&mut cara, g));
    // Away from the front a phone registers within ten seconds. The server doesn't know that
    // they are connected, so it wakes them all the same: that is how this knows they are in.
    for p in [&ben, &cara] {
        p.core.set_app_focused(false);
    }
    tokio::time::timeout(Duration::from_secs(60), async {
        while push.count(b.1) == 0 || push.count(c.1) == 0 {
            ana.core.send_text(g, "ready?".into(), None).await.unwrap();
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    })
    .await
    .expect("both phones leave their address");
    let (ben, cara) = (ben.close().await, cara.close().await);
    push.settles().await;
    let trip = Trip {
        stack,
        push,
        ana,
        ben,
        cara,
        b,
        c,
        g,
        way,
        _data: data,
        _turn: turn,
    };
    // What is left of getting ready is read, and not looked at below.
    trip.ben.pass(&trip.stack.endpoint).await.unwrap();
    trip.cara.pass(&trip.stack.endpoint).await.unwrap();
    trip.push.settles().await;
    Some(trip)
}

impl Trip {
    async fn post(&self, text: &str) {
        self.ana
            .core
            .send_text(self.g, text.into(), None)
            .await
            .unwrap();
    }

    /// The bodies `phone` shows for the group after a push.
    async fn shows(&self, phone: &Closed) -> Vec<String> {
        let pass = phone.pass(&self.stack.endpoint).await.unwrap();
        for n in &pass.notices {
            assert_eq!(n.notice.chat, self.g);
            assert!(n.notice.group && n.notice.title.contains("Trip"));
        }
        pass.notices.into_iter().map(|n| n.notice.body).collect()
    }

    /// Ana writes, `token`'s phone is woken, and answers what it shows.
    async fn reaches(&self, phone: &Closed, token: Token, text: &str) -> Vec<String> {
        let before = self.push.count(token);
        self.post(text).await;
        self.push.wakes(token, before, 20).await;
        self.shows(phone).await
    }

    async fn stop(self) {
        self.ana.stop().await;
    }
}

#[track_caller]
fn says(shown: &[String], text: &str) {
    assert!(matches!(shown, [one] if one.contains(text)), "{shown:?}");
}

/// The first half of the gap: a message, and only a message, wakes a closed phone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_closed_phone_is_woken_and_says_who_wrote() {
    let Some(t) = trip().await else { return };
    says(&t.reaches(&t.ben, t.b.1, "dinner at eight").await, "dinner");
    t.push.settles().await;
    let (b, c) = (t.push.count(t.b.1), t.push.count(t.c.1));
    // Cara was woken by it too and reads it now. Her receipt goes to the group and wakes nobody.
    says(&t.shows(&t.cara).await, "dinner");
    t.push.settles().await;
    assert_eq!((t.push.count(t.b.1), t.push.count(t.c.1)), (b, c));
    // A burst is one push at once and one at its end; the newest message shows.
    for n in 0..12 {
        t.post(&format!("photo {n}")).await;
    }
    t.push.wakes(t.b.1, b, 20).await;
    t.push.settles().await;
    let burst = t.push.count(t.b.1) - b;
    assert!((1..=4).contains(&burst), "{burst} pushes for one burst");
    says(&t.shows(&t.ben).await, "photo 11");
    assert_eq!(t.shows(&t.ben).await, Vec::<String>::new(), "shown once");
    t.stop().await;
}

/// A push comes once. The api failing for a moment as the phone wakes must not cost the notice.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_fails_for_a_moment_costs_no_notice() {
    let Some(mut t) = trip().await else { return };
    let before = t.push.count(t.b.1);
    t.post("dinner at eight").await;
    t.push.wakes(t.b.1, before, 20).await;
    t.stack.stop_api();
    let endpoint = t.stack.endpoint.clone();
    let (shown, ()) = tokio::join!(t.ben.pass(&endpoint), async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        t.stack.start_stopped().await;
    });
    let shown: Vec<_> = shown.unwrap().notices;
    let shown: Vec<_> = shown.into_iter().map(|n| n.notice.body).collect();
    says(&shown, "dinner");
    assert_eq!(t.shows(&t.ben).await, Vec::<String>::new(), "shown once");
    t.stop().await;
}

/// The second half: a change of members deletes every address, and a phone nobody opens is
/// still reached afterwards. The removed one is woken for the change and never again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_closed_phone_stays_reachable_after_a_change_of_members() {
    let Some(mut t) = trip().await else { return };
    let (b, c) = (t.push.count(t.b.1), t.push.count(t.c.1));
    t.ana
        .core
        .remove_members(t.g, vec![t.c.0.id])
        .await
        .unwrap();
    // The last wake of the old addresses.
    t.push.wakes(t.b.1, b, 20).await;
    t.push.wakes(t.c.1, c, 20).await;
    t.push.settles().await;
    // Without it this fails: nobody has Ben's address.
    t.ben.pass(&t.stack.endpoint).await.unwrap();
    t.cara.pass(&t.stack.endpoint).await.unwrap();
    let c = t.push.count(t.c.1);
    says(&t.reaches(&t.ben, t.b.1, "just us now").await, "just us");
    t.push.settles().await;
    assert_eq!(t.push.count(t.c.1), c, "the removed phone hears nothing");
    assert_eq!(t.shows(&t.cara).await, Vec::<String>::new());

    // The network is gone as Ben's phone is woken for the next change. The app stays closed,
    // and the next push makes good for it.
    let b = t.push.count(t.b.1);
    t.ana.core.add_members(t.g, vec![t.c.0.id]).await.unwrap();
    t.push.wakes(t.b.1, b, 20).await;
    t.push.settles().await;
    t.stack.stop_lab();
    assert!(t.ben.pass(&t.stack.endpoint).await.is_err());
    t.stack.launch_all().await;
    t.ana.core.reconnect().unwrap();
    t.ben.pass(&t.stack.endpoint).await.unwrap();
    says(&t.reaches(&t.ben, t.b.1, "and Cara").await, "and Cara");
    t.stop().await;
}

/// The app is open as the members change, so the push for it shows nothing, and it is put away
/// before it would have left its address again: iOS closes it two seconds later.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phone_put_away_right_after_a_change_is_still_reached() {
    let Some(mut t) = trip().await else { return };
    for change in 0..3_u8 {
        let ben = t.ben.open(&t.stack.endpoint).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        let b = t.push.count(t.b.1);
        let cara = vec![t.c.0.id];
        if change == 1 {
            t.ana.core.add_members(t.g, cara).await.unwrap();
        } else {
            t.ana.core.remove_members(t.g, cara).await.unwrap();
        }
        t.push.wakes(t.b.1, b, 20).await;
        ben.core.set_app_focused(false);
        tokio::time::sleep(Duration::from_secs(2)).await;
        t.ben = ben.close().await;
        t.push.settles().await;
        let text = format!("after change {change}");
        says(&t.reaches(&t.ben, t.b.1, &text).await, &text);
    }
    t.stop().await;
}

/// The keys of a change can come after the phone looked at it. Here the app runs on in the
/// background, where it doesn't look at its groups by itself, and is closed after they came.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn late_keys_of_a_change_leave_no_phone_behind() {
    let Some(mut t) = trip().await else { return };
    let ben = t.ben.open(&t.stack.endpoint).await;
    ben.core.set_app_focused(false);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let b = t.push.count(t.b.1);
    let cara = vec![t.c.0.id];
    t.ana.core.remove_members(t.g, cara).await.unwrap();
    t.push.wakes(t.b.1, b, 20).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    t.ben = ben.close().await;
    t.push.settles().await;
    says(&t.reaches(&t.ben, t.b.1, "still here").await, "still here");
    t.stop().await;
}

/// Muting is this phone's own business: the server isn't told, and can't tell. The phone is
/// woken like any other and stays quiet. A call still rings, also after a change of members.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_muted_group_shows_nothing_and_its_calls_still_ring() {
    let Some(mut t) = trip().await else { return };
    let ben = t.ben.open(&t.stack.endpoint).await;
    ben.core.set_muted_until(t.g, MUTED_ALWAYS).unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    t.ben = ben.close().await;
    let quiet = t.reaches(&t.ben, t.b.1, "are you there").await;
    assert_eq!(quiet, Vec::<String>::new());
    t.push.settles().await;
    let b = t.push.count(t.b.1);
    let cara = vec![t.c.0.id];
    t.ana.core.remove_members(t.g, cara).await.unwrap();
    t.push.wakes(t.b.1, b, 20).await;
    t.push.settles().await;
    t.ben.pass(&t.stack.endpoint).await.unwrap();
    // Without its address the phone would never hear of the call.
    assert_eq!(
        t.reaches(&t.ben, t.b.1, "hello?").await,
        Vec::<String>::new()
    );
    t.push.settles().await;
    let b = t.push.count(t.b.1);
    t.ana.core.start_group_call(t.g, false).await.unwrap();
    t.push.wakes(t.b.1, b, 20).await;
    let pass = t.ben.pass(&t.stack.endpoint).await.unwrap();
    let [ring] = pass.notices.as_slice() else {
        panic!("one notice, not {}", pass.notices.len());
    };
    assert_eq!(ring.notice.chat, t.g);
    assert_eq!(ring.notice.kind, NoticeKind::Call);
    assert_eq!(ring.notice.body, "Incoming voice call");
    assert!(!ring.notice.silent);
    t.stop().await;
}

/// The phone is woken for a change of members while the api is down. It gets the keys and can't
/// read the group, and that was the last wake-up of its old address. Nobody opens the app: the
/// phone comes back by looking at its groups when the system lets it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phone_whose_last_wake_up_was_lost_comes_back_by_itself() {
    let Some(mut t) = trip().await else { return };
    let b = t.push.count(t.b.1);
    let cara = vec![t.c.0.id];
    t.ana.core.remove_members(t.g, cara).await.unwrap();
    t.push.wakes(t.b.1, b, 20).await;
    t.push.settles().await;
    t.stack.stop_api();
    t.ben.pass(&t.stack.endpoint).await.unwrap();
    // A look that doesn't get through changes nothing, and the next one makes good for it.
    assert!(t.ben.look(&t.stack.endpoint).await.is_err());
    t.stack.start_stopped().await;
    let b = t.push.count(t.b.1);
    t.post("did you see this").await;
    t.push.settles().await;
    assert_eq!(t.push.count(t.b.1), b, "nobody has the phone's address");

    let found = t.ben.look(&t.stack.endpoint).await.unwrap().notices;
    let found: Vec<_> = found.into_iter().map(|n| n.notice.body).collect();
    says(&found, "did you see this");
    let again = t.ben.look(&t.stack.endpoint).await.unwrap().notices;
    assert_eq!(again, [], "shown once");
    says(&t.reaches(&t.ben, t.b.1, "welcome back").await, "welcome");
    t.stop().await;
}

/// The one wake-up for a change of members never came, so its keys still lie in the mailbox. The
/// phone's own look can't read on without them, and connects for them, and for nothing else.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_look_that_lacks_the_keys_of_a_change_fetches_them() {
    let Some(mut t) = trip().await else { return };
    let ep = t.stack.endpoint.clone();
    let idle = t.ben.look(&ep).await.unwrap();
    assert_eq!((idle.frames, idle.notices), (0, vec![]), "no connection");

    let b = t.push.count(t.b.1);
    let cara = vec![t.c.0.id];
    t.ana.core.remove_members(t.g, cara).await.unwrap();
    t.push.wakes(t.b.1, b, 20).await;
    t.push.settles().await;
    let b = t.push.count(t.b.1);
    t.post("did you see this").await;
    t.push.settles().await;
    assert_eq!(t.push.count(t.b.1), b, "nobody has the phone's address");

    // Delivery is down: the look finds nothing, and the next one makes good for it.
    t.stack.stop_delivery();
    assert_eq!(t.ben.look(&ep).await.unwrap().notices, []);
    t.stack.start_stopped().await;
    t.ana.core.reconnect().unwrap();

    let found = t.ben.look(&ep).await.unwrap();
    assert!(found.frames > 0, "it connected");
    let bodies: Vec<_> = found.notices.into_iter().map(|n| n.notice.body).collect();
    says(&bodies, "did you see this");

    let again = t.ben.look(&ep).await.unwrap();
    assert_eq!((again.frames, again.notices), (0, vec![]), "nothing lacks");
    says(&t.reaches(&t.ben, t.b.1, "welcome back").await, "welcome");
    t.stop().await;
}

/// The app comes to the front while its look is still connecting. The server keeps the newer
/// connection of a device and turns the older one away for good, so the look must give up its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_app_that_opens_during_its_look_keeps_its_connection() {
    let Some(mut t) = trip().await else { return };
    let cara = vec![t.c.0.id];
    t.ana.core.remove_members(t.g, cara).await.unwrap();
    *t.way.hold_next.lock().unwrap() = Duration::from_secs(3);
    let ben = t.ben.start_unconnected(&t.stack.endpoint).await;
    let (_cut, never) = tokio::sync::watch::channel(false);
    let opens = async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let held = *t.way.hold_next.lock().unwrap();
        assert_eq!(held, Duration::ZERO, "the look is connecting");
        ben.core.reconnect().unwrap();
        connected(&ben).await;
    };
    let (_, ()) = tokio::join!(ben.core.look(Duration::from_secs(20), never), opens);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(ben.core.link().get(), Link::Connected);
    t.ben = ben.close().await;
    t.push.settles().await;
    says(&t.reaches(&t.ben, t.b.1, "still here").await, "still here");
    t.stop().await;
}

async fn connected(phone: &Phone) {
    until(&mut phone.core.link().changes(), 20, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
}

/// On Android the app itself looks, and may run on for a while. What it has to say waits all the
/// same: Ana learns that her message arrived once the phone connects.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_app_that_only_looks_sends_no_receipts() {
    let Some(mut t) = trip().await else { return };
    let author = t.ana.core.account().get().unwrap().id;
    let text = "dinner at eight".to_owned();
    let sent = t.ana.core.send_text(t.g, text, None).await.unwrap();
    let mut ben = t.ben.start_unconnected(&t.stack.endpoint).await;
    let (_cut, never) = tokio::sync::watch::channel(false);
    ben.core.look(Duration::from_secs(20), never).await.unwrap();
    ben.event(5, |e| {
        matches!(e, CoreEvent::Notice(n) if n.chat == t.g && n.body.contains("dinner"))
            .then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    let receipts = t.ana.core.receipts(author, sent).await.unwrap();
    assert_eq!(receipts, [], "a look says nothing of its own");
    assert_eq!(ben.core.link().get(), Link::Off);

    ben.core.reconnect().unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        while t.ana.core.receipts(author, sent).await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("the receipt goes once the phone connects");
    t.ben = ben.close().await;
    t.stop().await;
}

/// No push wakes a computer. While its app is in the background it looks at the group by
/// itself, about once a minute, and says who wrote.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_in_the_background_says_who_wrote() {
    let _turn = QUEUE.lock().await;
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("a"), ep).await;
    let mut ben = Phone::start_computer("ben", data.path().join("b"), ep).await;
    let mut cara = Phone::start("cara", data.path().join("c"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    ana.register(&format!("anna{suffix}")).await;
    let b = ben.register(&format!("benn{suffix}")).await;
    let c = cara.register(&format!("cara{suffix}")).await;
    common::phone::group_contacts(&mut ana, &mut ben, &mut cara).await;
    let g = ana
        .core
        .create_group("Trip".into(), vec![b.id, c.id])
        .await
        .unwrap();
    tokio::join!(joins(&mut ben, g), joins(&mut cara, g));
    ben.core.set_app_focused(false);
    cara.core.set_app_focused(false);
    tokio::time::sleep(Duration::from_secs(3)).await;
    ana.core
        .send_text(g, "dinner at eight".into(), None)
        .await
        .unwrap();
    // Twice what one round takes at most.
    ben.event(185, |e| {
        matches!(e, CoreEvent::Notice(n) if n.chat == g && n.body.contains("dinner")).then_some(())
    })
    .await;
    // A phone in the same place doesn't: it waits for its push.
    while let Ok(e) = cara.events.try_recv() {
        assert!(!matches!(e, CoreEvent::Notice(n) if n.chat == g));
    }
    for p in [ana, ben, cara] {
        p.stop().await;
    }
}
