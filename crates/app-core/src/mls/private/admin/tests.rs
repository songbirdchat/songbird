//! A phone dies in the middle of changing a group's members. The others must not notice.
use super::super::world::{G, Phone, World, run};
use songbird_proto::private_group::rpc;

use crate::{Error, Result, mls::Role};
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicU32, Ordering},
};

#[derive(Clone, Copy, Debug)]
enum Kind {
    Remove,
    Add,
    Promote,
}

/// Ana (owner), Bo (admin), Cy and Di are in the group. Eva isn't.
fn group() -> World {
    World::group(5, 4)
}

fn change(by: &Phone, kind: Kind, w: &World) -> Result<()> {
    let (di, eva) = (w.phones[3].account, w.phones[4].account);
    by.with(|m| match kind {
        Kind::Remove => run(m.remove_members(&G, &[di])),
        Kind::Add => run(m.add_members(&G, &[eva])),
        Kind::Promote => run(m.set_role(&G, &w.phones[2].account, Role::Admin)),
    })
}

fn agree(phones: &[&Phone]) -> BTreeSet<u8> {
    let first = phones[0].people();
    for p in phones {
        assert_eq!(p.people(), first);
    }
    first
}

/// Kills Ana's phone after every possible request of a change, before and after the request
/// reached the server, and hands the group to `then` each time.
fn at_every_step(kind: Kind, then: impl Fn(&World, &str) + Sync) {
    let requests = {
        let w = group();
        w.phones[0].die_after(u32::MAX, true);
        change(&w.phones[0], kind, &w).unwrap();
        w.phones[0].requests()
    };
    assert!(requests > 5, "there is something to interrupt");
    let next = AtomicU32::new(0);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= 2 * requests {
                        break;
                    }
                    let (step, arrives) = (n / 2 + 1, n % 2 == 1);
                    let w = group();
                    let ana = &w.phones[0];
                    ana.die_after(step, arrives);
                    let _ = change(ana, kind, &w);
                    assert!(ana.died());
                    then(&w, &format!("{kind:?}, request {step}, arrives: {arrives}"));
                }
            });
        }
    });
}

/// The others go on while Ana's phone is off, and with it when it is back.
fn goes_on(w: &World, at: &str) {
    let [ana, bo, cy, di, eva] = &w.phones[..] else {
        unreachable!()
    };
    let away = [bo, cy, di, eva];
    let settle = |phones: &[&Phone]| {
        for _ in 0..3 {
            for p in phones {
                p.sync();
            }
        }
    };
    settle(&away);
    // Bo writes, Cy reads.
    bo.say("still here").unwrap();
    settle(&away);
    assert!(cy.has_read("still here"), "{at}: Cy can't read any more");
    cy.say("me too").unwrap();
    settle(&away);
    assert!(bo.has_read("me too"), "{at}: Cy can't write any more");
    // Another admin can change the members.
    let di_in = bo.people().contains(&4);
    if di_in {
        bo.with(|m| run(m.remove_members(&G, &[di.account])))
            .unwrap();
    } else {
        bo.with(|m| run(m.add_members(&G, &[di.account]))).unwrap();
    }
    settle(&away);
    assert_eq!(
        cy.people().contains(&4),
        !di_in,
        "{at}: Bo can't change the members"
    );
    assert_eq!(di.in_group(), !di_in, "{at}");
    // Ana's phone is back.
    ana.restart();
    w.settle();
    let people = agree(&[ana, bo, cy]);
    assert_eq!(di.in_group(), people.contains(&4), "{at}");
    assert_eq!(eva.in_group(), people.contains(&5), "{at}");
    ana.say("back again").unwrap();
    w.settle();
    for p in [bo, cy] {
        assert!(p.has_read("back again"), "{at}: Ana isn't back");
    }
    assert!(ana.has_read("still here") && ana.has_read("me too"), "{at}");
    if eva.in_group() {
        assert!(eva.has_read("back again"), "{at}");
    }
}

#[test]
fn a_phone_that_dies_while_removing_someone_stops_nobody() {
    at_every_step(Kind::Remove, goes_on);
}

#[test]
fn a_phone_that_dies_while_adding_someone_stops_nobody() {
    at_every_step(Kind::Add, goes_on);
}

#[test]
fn a_phone_that_dies_while_changing_a_role_stops_nobody() {
    at_every_step(Kind::Promote, goes_on);
}

#[test]
fn a_group_on_the_test_server_works() {
    for kind in [Kind::Remove, Kind::Add, Kind::Promote] {
        let w = group();
        change(&w.phones[0], kind, &w).unwrap();
        w.settle();
        goes_on(&w, "undisturbed");
    }
}

/// The five phones of [`group`].
fn five(w: &World) -> [&Phone; 5] {
    std::array::from_fn(|i| &w.phones[i])
}

#[test]
fn everyone_has_their_keys_before_the_change_is_made() {
    for (kind, told) in [(Kind::Remove, 2), (Kind::Add, 4), (Kind::Promote, 3)] {
        let w = group();
        let place = w.server.head().1;
        w.server.packets.borrow_mut().clear();
        change(&w.phones[0], kind, &w).unwrap();
        let packets = w.server.packets.borrow();
        assert_eq!(packets.len(), told, "{kind:?}: one each");
        assert!(
            packets.iter().all(|(_, at, _)| *at == place),
            "{kind:?}: before it"
        );
        let di = w.phones[3].device;
        let told_di = packets.iter().any(|(d, ..)| *d == di);
        assert_eq!(
            told_di,
            !matches!(kind, Kind::Remove),
            "never to who is removed"
        );
        if matches!(kind, Kind::Add) {
            let last = packets.last().unwrap().0;
            assert_eq!(
                last, w.phones[4].device,
                "the invitation goes right before the change"
            );
        }
    }
}

#[test]
fn an_invited_phone_shows_no_group_before_the_change_is_made() {
    let w = group();
    let [ana, bo, _, _, eva] = five(&w);
    // Ana's phone dies when only the change itself is missing.
    let e = ana.with(|m| {
        m.net().loses(rpc::ADD);
        run(m.add_members(&G, &[eva.account]))
    });
    assert!(matches!(e, Err(Error::Network)));
    for _ in 0..3 {
        eva.sync();
        bo.sync();
    }
    assert!(!eva.in_group(), "there is an invitation, and no such group");
    let chats = eva.with(|m| m.store.chats().unwrap().len());
    assert_eq!(chats, 0);
    assert!(
        eva.with(|m| m.private_key_reviews().unwrap().is_empty()),
        "nothing to decide"
    );
    assert_eq!(bo.people().len(), 4);
    // Eva's phone keeps the invitation, and looks again.
    eva.restart();
    ana.restart();
    ana.sync();
    eva.sync();
    assert!(eva.in_group());
    w.settle();
    assert_eq!(bo.people(), eva.people());
}

#[test]
fn an_invited_phone_that_was_away_follows_what_happened_since() {
    let w = group();
    let [ana, bo, cy, di, eva] = five(&w);
    ana.with(|m| run(m.add_members(&G, &[eva.account])))
        .unwrap();
    // Others go on before Eva's phone is on: a message, and changes by someone else.
    for p in [bo, cy, di] {
        p.sync();
    }
    cy.say("welcome Eva").unwrap();
    bo.sync();
    bo.with(|m| run(m.set_role(&G, &cy.account, Role::Moderator)))
        .unwrap();
    for p in [ana, cy, di] {
        p.sync();
    }
    ana.with(|m| run(m.remove_members(&G, &[di.account])))
        .unwrap();
    w.settle();
    assert!(eva.in_group() && eva.has_read("welcome Eva"));
    assert_eq!(eva.people(), BTreeSet::from([1, 2, 3, 5]));
    eva.say("hi all").unwrap();
    w.settle();
    assert!(ana.has_read("hi all"));
}

/// Cy writes right before each of the first `times` tries to make the change.
fn interrupt(w: &World, kind: u8, times: usize) {
    for n in 0..times {
        let cy = w.phones[2].clone();
        w.server.before(kind, move || {
            cy.sync();
            cy.say(&format!("message {n}")).unwrap();
        });
    }
}

#[test]
fn messages_that_come_first_dont_stop_a_change_nor_send_everything_again() {
    for (kind, write, once, invitations) in [
        (Kind::Remove, rpc::MEMBERS, 2, 0),
        (Kind::Promote, rpc::MEMBERS, 3, 0),
        (Kind::Add, rpc::ADD, 3, 1),
    ] {
        let w = group();
        interrupt(&w, write, 5);
        w.server.packets.borrow_mut().clear();
        change(&w.phones[0], kind, &w).unwrap();
        // The members got one packet. Only an invitation names the place.
        let sent = w.server.packets.borrow().len();
        assert_eq!(sent, once + 6 * invitations, "{kind:?}");
        w.settle();
        goes_on(&w, "after five messages in between");
        assert!(w.phones[0].has_read("message 4"));
    }
}

#[test]
fn in_a_very_busy_group_the_change_goes_on_later() {
    let w = group();
    interrupt(&w, rpc::MEMBERS, 11);
    let e = change(&w.phones[0], Kind::Remove, &w);
    assert!(
        matches!(e, Err(Error::Network)),
        "not now, and not forgotten"
    );
    w.settle();
    assert_eq!(w.phones[1].people(), BTreeSet::from([1, 2, 3]));
    goes_on(&w, "after a busy hour");
}

#[test]
fn a_phone_that_comes_back_after_messages_finishes_its_change() {
    for (kind, write) in [(Kind::Remove, rpc::MEMBERS), (Kind::Add, rpc::ADD)] {
        let w = group();
        let [ana, bo, cy, ..] = five(&w);
        ana.with(|m| m.net().loses(write));
        let _ = change(ana, kind, &w);
        let before = bo.people();
        for text in ["one", "two"] {
            cy.say(text).unwrap();
            bo.sync();
            assert!(bo.has_read(text));
        }
        ana.restart();
        w.settle();
        assert_ne!(agree(&[ana, bo, cy]), before, "{kind:?}");
        goes_on(&w, "back after messages");
    }
}

#[test]
fn of_two_changes_at_once_one_is_made_and_the_other_is_dropped() {
    for kind in [Kind::Remove, Kind::Add, Kind::Promote] {
        let w = group();
        let bo = w.phones[1].clone();
        let eva = w.phones[4].account;
        let write = if matches!(kind, Kind::Add) {
            rpc::ADD
        } else {
            rpc::MEMBERS
        };
        let cy = w.phones[2].account;
        w.server.before(write, move || {
            // Bo makes Cy a moderator, or adds Eva, while Ana hands out her change.
            bo.with(|m| match kind {
                Kind::Promote => run(m.add_members(&G, &[eva])),
                _ => run(m.set_role(&G, &cy, Role::Moderator)),
            })
            .unwrap();
        });
        let e = change(&w.phones[0], kind, &w);
        assert!(matches!(e, Err(Error::Server(409))), "{kind:?}: {e:?}");
        w.settle();
        let [ana, bo, cy, di, _] = five(&w);
        agree(&[ana, bo, cy, di]);
        // Nothing of it is left in anyone's way.
        if !matches!(kind, Kind::Promote) {
            change(ana, kind, &w).unwrap();
            w.settle();
        }
        goes_on(&w, "after two changes at once");
    }
}

#[test]
fn a_device_that_cant_take_its_packet_holds_up_nobody() {
    for full in [false, true] {
        let w = group();
        let [ana, bo, cy, di, _] = five(&w);
        let stuck = if full {
            &w.server.full
        } else {
            &w.server.refuses
        };
        stuck.borrow_mut().insert(cy.device);
        ana.with(|m| run(m.remove_members(&G, &[di.account])))
            .unwrap();
        for _ in 0..3 {
            ana.sync();
            bo.sync();
            cy.sync();
        }
        bo.say("without Cy for now").unwrap();
        ana.sync();
        assert!(ana.has_read("without Cy for now"));
        assert!(!cy.has_read("without Cy for now"), "it has no keys yet");
        // Nor does it hold up the next change by the same phone.
        ana.with(|m| run(m.add_members(&G, &[di.account]))).unwrap();
        // Room again: Cy gets everything that was kept, in order.
        stuck.borrow_mut().clear();
        ana.restart();
        ana.with(|m| {
            let all = "UPDATE pg1_late SET next=0";
            m.store.db_ref().execute(all, []).unwrap();
        });
        w.settle();
        assert!(cy.has_read("without Cy for now"));
        goes_on(&w, "Cy is back");
    }
}

/// Cy hasn't accepted Ana yet, so no server takes Cy's invitation to the group she makes.
fn with_an_open_invitation() -> World {
    let w = World::of(5);
    let [ana, bo, cy, di, _] = five(&w);
    w.server.refuses.borrow_mut().insert(cy.device);
    let members = [bo.account, cy.account, di.account];
    ana.with(|m| run(m.create_group_with_id(G, "Trip", &members)))
        .unwrap();
    w.settle();
    assert!(bo.in_group() && di.in_group() && !cy.in_group());
    assert!(ana.with(|m| m.private_invitations_pending(G).unwrap()));
    w
}

/// Cy accepts Ana: her phone learns Cy's profile key, and with it may send the invitation.
fn accepts(w: &World) {
    let [ana, _, cy, ..] = five(w);
    w.server.refuses.borrow_mut().remove(&cy.device);
    ana.with(|m| m.late_due(&cy.account).unwrap());
    w.settle();
}

#[test]
fn an_open_invitation_holds_up_nobody() {
    let w = with_an_open_invitation();
    let [ana, bo, cy, di, eva] = five(&w);
    ana.with(|m| run(m.private_link(G, false, 0, 0))).unwrap();
    ana.with(|m| run(m.set_role(&G, &bo.account, Role::Admin)))
        .unwrap();
    ana.with(|m| run(m.remove_members(&G, &[di.account])))
        .unwrap();
    ana.with(|m| run(m.add_members(&G, &[eva.account])))
        .unwrap();
    w.settle();
    bo.say("while Cy thinks about it").unwrap();
    w.settle();
    assert!(ana.has_read("while Cy thinks about it"));
    assert!(eva.has_read("while Cy thinks about it"));
    assert!(ana.with(|m| m.private_invitations_pending(G).unwrap()));

    ana.restart();
    accepts(&w);
    assert!(cy.in_group());
    assert!(cy.has_read("while Cy thinks about it"));
    assert!(!ana.with(|m| m.private_invitations_pending(G).unwrap()));
    agree(&[ana, bo, cy, eva]);
    goes_on(&w, "Cy accepted");
}

/// Bo changes the group before Cy has the invitation. What Cy gets for it comes first.
#[test]
fn keys_that_come_before_the_invitation_are_kept() {
    let w = with_an_open_invitation();
    let [ana, bo, cy, di, _] = five(&w);
    ana.with(|m| run(m.set_role(&G, &bo.account, Role::Admin)))
        .unwrap();
    w.settle();
    // Cy knows Bo, and nobody else in the group.
    cy.with(|m| m.store.set_accepted(&bo.account)).unwrap();
    w.server.refuses.borrow_mut().clear();
    bo.with(|m| run(m.remove_members(&G, &[di.account])))
        .unwrap();
    cy.sync();
    assert!(!cy.in_group(), "the invitation still waits at Ana's");
    accepts(&w);
    assert!(cy.in_group());
    agree(&[ana, bo, cy]);
    goes_on(&w, "Bo changed the group first");
}

#[test]
fn whoever_is_removed_before_the_invitation_came_hears_nothing() {
    for by_bo in [false, true] {
        let w = with_an_open_invitation();
        let [ana, bo, cy, ..] = five(&w);
        if by_bo {
            ana.with(|m| run(m.set_role(&G, &bo.account, Role::Admin)))
                .unwrap();
            w.settle();
        }
        let who = if by_bo { bo } else { ana };
        who.with(|m| run(m.remove_members(&G, &[cy.account])))
            .unwrap();
        w.settle();
        assert!(!ana.with(|m| m.private_invitations_pending(G).unwrap()));
        accepts(&w);
        assert!(!cy.in_group());
        assert!(!cy.with(|m| m.is_group(&G)), "not even an empty chat");
        // Invited again, Cy joins like anyone else.
        ana.with(|m| run(m.add_members(&G, &[cy.account]))).unwrap();
        w.settle();
        assert!(cy.in_group());
        ana.say("welcome after all").unwrap();
        w.settle();
        assert!(cy.has_read("welcome after all"));
    }
}

/// The phone may die between any two requests while it makes the group, and a full mailbox
/// counts like a refusal.
#[test]
fn a_new_group_survives_a_phone_that_dies_with_an_open_invitation() {
    for full in [false, true] {
        for step in 1.. {
            let w = World::of(5);
            let [ana, bo, cy, di, _] = five(&w);
            let stuck = if full {
                &w.server.full
            } else {
                &w.server.refuses
            };
            stuck.borrow_mut().insert(cy.device);
            ana.die_after(step, step % 2 == 0);
            let members = [bo.account, cy.account, di.account];
            let made = ana.with(|m| run(m.create_group_with_id(G, "Trip", &members)));
            let died = ana.died();
            ana.restart();
            w.settle();
            if !ana.in_group() {
                assert!(made.is_err(), "step {step}: said it was made");
                continue;
            }
            assert!(bo.in_group() && di.in_group(), "step {step}");
            ana.with(|m| run(m.set_role(&G, &bo.account, Role::Admin)))
                .unwrap();
            stuck.borrow_mut().clear();
            accepts(&w);
            assert!(cy.in_group(), "step {step}");
            goes_on(&w, "Cy accepted");
            if !died {
                assert!(step > 5, "there is something to interrupt");
                break;
            }
        }
    }
}

/// A phone that looks by itself connects for the keys of a change that it can't read on without:
/// a few times, not for ever, and not for a group that may wait.
#[test]
fn missing_keys_are_fetched_a_few_times_for_each_change() {
    let w = group();
    let [ana, _, cy, di, _] = five(&w);
    let missing = |but: bool| cy.with(|m| m.private_keys_missing(|_| but).unwrap());
    let look = || cy.with(|m| run(m.look_at_private_group(G)).unwrap());
    look();
    assert!(!missing(false), "nothing changed");

    w.server.full.borrow_mut().insert(cy.device);
    ana.with(|m| run(m.remove_members(&G, &[di.account])))
        .unwrap();
    look();
    assert!(missing(false));
    assert!(!missing(true), "archived");
    for _ in 0..3 {
        cy.restart();
        look();
        assert!(missing(false));
        cy.with(|m| m.private_keys_fetched()).unwrap();
    }
    look();
    assert!(!missing(false), "they aren't there");

    // They came after all, and the next change is a new one.
    w.server.full.borrow_mut().clear();
    ana.with(|m| {
        let all = "UPDATE pg1_late SET next=0";
        m.store.db_ref().execute(all, []).unwrap();
    });
    w.settle();
    assert!(!missing(false));
    w.server.full.borrow_mut().insert(cy.device);
    ana.with(|m| run(m.add_members(&G, &[di.account]))).unwrap();
    look();
    assert!(missing(false));
}

#[test]
fn while_the_service_takes_no_packet_at_all_the_change_waits() {
    let w = group();
    let [ana, bo, cy, di, _] = five(&w);
    let all = [bo.device, cy.device, di.device];
    w.server.full.borrow_mut().extend(all);
    let before = w.server.head();
    let e = change(ana, Kind::Promote, &w);
    assert!(matches!(e, Err(Error::Network)));
    assert_eq!(
        w.server.head(),
        before,
        "nobody would have been able to follow"
    );
    w.server.full.borrow_mut().clear();
    w.settle();
    assert_eq!(w.server.head().0, before.0 + 1);
    goes_on(&w, "the service is back");
}

#[test]
fn someone_let_in_by_link_joins_however_the_admins_phone_dies() {
    let ask = |w: &World| {
        let [ana, .., eva] = five(w);
        let link = ana.with(|m| run(m.private_link(G, true, 0, 0))).unwrap();
        w.settle();
        let link = songbird_proto::group_link::GroupLink::parse(&link).unwrap();
        eva.with(|m| run(m.private_join(&link))).unwrap();
        // They know each other: only then can Ana let someone in.
        ana.with(|m| {
            run(m.devices_of(&eva.account, true)).unwrap();
            m.store.set_profile_key(&eva.account, &[5; 32]).unwrap();
        });
        let asking = ana.with(|m| run(m.private_requests(G))).unwrap();
        assert_eq!(asking.len(), 1);
    };
    let accept = |w: &World| {
        let eva = w.phones[4].account;
        w.phones[0].with(|m| run(m.answer_private(G, eva, true)))
    };
    // Someone writes in between: Eva is let in at the next place.
    let w = group();
    ask(&w);
    interrupt(&w, rpc::ADMIT, 2);
    accept(&w).unwrap();
    w.settle();
    assert!(w.phones[4].in_group());
    // Ana's phone dies before the change, and comes back after a message.
    let w = group();
    ask(&w);
    let [ana, bo, cy, _, eva] = five(&w);
    ana.with(|m| m.net().loses(rpc::ADMIT));
    assert!(accept(&w).is_err());
    eva.sync();
    assert!(!eva.in_group());
    cy.say("hello?").unwrap();
    bo.sync();
    assert!(bo.has_read("hello?"));
    ana.restart();
    w.settle();
    assert!(eva.in_group());
    goes_on(&w, "let in");
}
