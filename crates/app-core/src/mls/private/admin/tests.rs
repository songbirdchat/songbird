//! A phone dies in the middle of changing a group's members. The others must not notice.
use super::super::world::{G, Phone, World, run};
use songbird_proto::private_group::{ASK_RECORD, Class, VERSION, rpc};

use crate::{Error, Result, messenger::Net as _, mls::Role};
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicU32, Ordering},
};

#[derive(Clone, Copy, Debug)]
enum Kind {
    Remove,
    Add,
    Promote,
    Moderate,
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
        Kind::Moderate => run(m.set_role(&G, &w.phones[2].account, Role::Moderator)),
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
    assert!(requests > 3, "there is something to interrupt: {requests}");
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

/// Nobody in the group is written to: what they need is in the change.
#[test]
fn only_the_invited_are_written_to_and_right_before_the_change() {
    for kind in [Kind::Remove, Kind::Add, Kind::Promote, Kind::Moderate] {
        let w = group();
        let place = w.server.head().1;
        w.server.packets.borrow_mut().clear();
        change(&w.phones[0], kind, &w).unwrap();
        let packets = w.server.packets.borrow();
        let told: Vec<_> = packets.iter().map(|(d, at, _)| (*d, *at)).collect();
        let eva = (w.phones[4].device, place);
        let expected = if matches!(kind, Kind::Add) {
            vec![eva]
        } else {
            Vec::new()
        };
        assert_eq!(told, expected, "{kind:?}");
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
fn messages_that_come_first_dont_stop_a_change() {
    for (kind, write, invitations) in [
        (Kind::Remove, rpc::MEMBERS, 0),
        (Kind::Promote, rpc::MEMBERS, 0),
        (Kind::Add, rpc::ADD, 6),
    ] {
        let w = group();
        interrupt(&w, write, 5);
        w.server.packets.borrow_mut().clear();
        change(&w.phones[0], kind, &w).unwrap();
        // Only an invitation names the place, and is made again for the next one.
        let sent = w.server.packets.borrow().len();
        assert_eq!(sent, invitations, "{kind:?}");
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

/// Eva hasn't accepted Ana, or her mailbox is full, when Ana adds her and Di.
#[test]
fn a_device_that_cant_take_its_invitation_holds_up_nobody() {
    for full in [false, true] {
        let w = World::group(5, 3);
        let [ana, bo, cy, di, eva] = five(&w);
        let stuck = if full {
            &w.server.full
        } else {
            &w.server.refuses
        };
        stuck.borrow_mut().insert(eva.device);
        ana.with(|m| run(m.add_members(&G, &[di.account, eva.account])))
            .unwrap();
        w.settle();
        bo.say("without Eva for now").unwrap();
        w.settle();
        assert!(ana.has_read("without Eva for now") && di.has_read("without Eva for now"));
        assert!(!eva.in_group());
        // Nor does it hold up the next change by the same phone.
        ana.with(|m| run(m.set_role(&G, &cy.account, Role::Moderator)))
            .unwrap();
        // Room again: Eva joins, and reads on from where she was added.
        stuck.borrow_mut().clear();
        ana.restart();
        ana.with(|m| {
            let all = "UPDATE pg1_late SET next=0";
            m.store.db_ref().execute(all, []).unwrap();
        });
        w.settle();
        assert!(eva.has_read("without Eva for now"));
        agree(&[ana, bo, cy, di, eva]);
        goes_on(&w, "Eva is back");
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

/// Bo changes the group before Cy has the invitation.
#[test]
fn a_change_from_before_the_invitation_came_is_followed() {
    let w = with_an_open_invitation();
    let [ana, bo, cy, di, _] = five(&w);
    ana.with(|m| run(m.set_role(&G, &bo.account, Role::Admin)))
        .unwrap();
    w.settle();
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

#[test]
fn while_the_service_takes_no_invitation_the_add_waits_and_nothing_else_does() {
    let w = group();
    let [ana, _, _, _, eva] = five(&w);
    let everyone = w.phones.iter().map(|p| p.device);
    w.server.full.borrow_mut().extend(everyone);
    let before = w.server.head();
    change(ana, Kind::Moderate, &w).unwrap();
    assert_eq!(w.server.head().0, before.0 + 1, "it is in the group's log");
    let e = change(ana, Kind::Add, &w);
    assert!(matches!(e, Err(Error::Network)));
    assert_eq!(w.server.head().0, before.0 + 1, "Eva doesn't know yet");
    w.server.full.borrow_mut().clear();
    w.settle();
    assert_eq!(w.server.head().0, before.0 + 2);
    assert!(eva.in_group());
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

/// Cy and Di haven't accepted Ana or Bo, so no server takes a packet from them. They are all in
/// the group, and follow what is changed there.
#[test]
fn a_change_by_an_admin_who_is_a_stranger_reaches_everyone() {
    for (by, kind) in [
        (1, Kind::Moderate),
        (1, Kind::Add),
        (1, Kind::Remove),
        (0, Kind::Promote),
    ] {
        let w = group();
        let [ana, bo, cy, di, eva] = five(&w);
        let strangers = [cy.device, di.device];
        w.server.refuses.borrow_mut().extend(strangers);
        change(&w.phones[by], kind, &w).unwrap();
        w.phones[by].say("after the change").unwrap();
        w.settle();
        assert!(cy.has_read("after the change"), "{kind:?}");
        agree(&[ana, bo, cy]);
        assert_eq!(eva.in_group(), matches!(kind, Kind::Add));
        assert_eq!(di.in_group(), !matches!(kind, Kind::Remove));
        if matches!(kind, Kind::Promote) {
            // Cy has the keys of an admin, and uses them.
            cy.with(|m| run(m.remove_members(&G, &[di.account])))
                .unwrap();
            w.settle();
            assert!(!di.in_group());
        }
        w.server.refuses.borrow_mut().clear();
        goes_on(&w, "after a stranger's change");
    }
}

/// Neither admin has accepted Cy, so no server takes a packet from her to them.
fn with_admins_who_are_strangers() -> World {
    let w = group();
    let admins = [w.phones[0].device, w.phones[1].device];
    w.server.refuses.borrow_mut().extend(admins);
    w
}

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

/// `time` passes (s), as far as the keys in the group go.
fn pass(w: &World, time: u64) {
    const ENTRY: usize = 32 + 8;
    let g = crate::messenger::hex(&G);
    let back = |at: &mut [u8]| {
        let then = u64::from_be_bytes((&*at).try_into().unwrap());
        at.copy_from_slice(&(then - time).to_be_bytes());
    };
    for p in w.phones.iter().filter(|p| p.in_group()) {
        p.with(|m| {
            let (ages, asked) = (format!("pg1-age-{g}"), format!("pg1-asked-{g}"));
            let mut data = m.store.secret(&ages).unwrap().unwrap().to_vec();
            back(&mut data[..8]);
            for entry in data[18..].as_chunks_mut::<ENTRY>().0 {
                back(&mut entry[32..]);
            }
            m.store.put_secret(&ages, &data).unwrap();
            if let Some(data) = m.store.secret(&asked).unwrap() {
                let mut data = data.to_vec();
                back(&mut data[..8]);
                m.store.put_secret(&asked, &data).unwrap();
            }
        });
    }
}

#[test]
fn anyone_can_leave_a_group_whose_admins_dont_know_them() {
    for who in [1, 2] {
        let w = with_admins_who_are_strangers();
        let leaver = &w.phones[who];
        leaver.with(|m| run(m.private_depart(G))).unwrap();
        w.settle();
        assert!(!leaver.in_group());
        let left: BTreeSet<u8> = (1..=4).filter(|n| usize::from(*n) != who + 1).collect();
        assert_eq!(w.phones[0].people(), left);
        assert_eq!(w.phones[3].people(), left);
    }
}

#[test]
fn whoever_uses_the_group_is_never_dropped_for_old_keys() {
    let w = with_admins_who_are_strangers();
    w.settle();
    for _ in 0..3 {
        pass(&w, 30 * DAY);
        for _ in 0..3 {
            w.settle();
            pass(&w, HOUR);
        }
    }
    let everyone = BTreeSet::from([1, 2, 3, 4]);
    for p in &w.phones[..4] {
        assert!(p.in_group());
        assert_eq!(p.people(), everyone);
    }
    goes_on(&w, "three months later");
}

#[test]
fn a_member_whose_keys_are_due_can_write_while_no_admin_is_there() {
    let w = with_admins_who_are_strangers();
    let [.., cy, di, _] = five(&w);
    w.settle();
    pass(&w, 30 * DAY);
    for _ in 0..3 {
        cy.sync();
        di.sync();
    }
    cy.say("is anyone there?").unwrap();
    di.sync();
    assert!(di.has_read("is anyone there?"));
    // The admins are back, and everyone has new keys.
    for _ in 0..3 {
        w.settle();
    }
    goes_on(&w, "the admins are back");
}

/// One change does everything that was asked while no admin was there.
#[test]
fn what_several_people_asked_for_is_one_change() {
    let w = with_admins_who_are_strangers();
    let [ana, bo, cy, di, _] = five(&w);
    cy.with(|m| run(m.private_depart(G))).unwrap();
    di.sync();
    di.with(|m| run(m.private_depart(G))).unwrap();
    let epoch = w.server.head().0;
    ana.sync();
    assert_eq!(w.server.head().0, epoch + 1);
    w.settle();
    assert!(!cy.in_group() && !di.in_group());
    assert_eq!(agree(&[ana, bo]), BTreeSet::from([1, 2]));
}

#[test]
fn of_two_owners_who_leave_at_once_one_stays() {
    let w = group();
    let [ana, bo, cy, di, _] = five(&w);
    for p in [bo, cy] {
        ana.with(|m| run(m.set_role(&G, &p.account, Role::Owner)))
            .unwrap();
    }
    w.settle();
    // Ana makes the change, and one of the others is enough of an owner after her.
    bo.with(|m| run(m.private_depart(G))).unwrap();
    cy.sync();
    cy.with(|m| run(m.private_depart(G))).unwrap();
    w.settle();
    assert!(ana.in_group() && !bo.in_group() && !cy.in_group());
    assert_eq!(agree(&[ana, di]), BTreeSet::from([1, 4]));
}

/// A phone asks for its new key, and before an admin answers, its person leaves.
#[test]
fn whoever_leaves_after_asking_for_a_new_key_is_out() {
    for start in [with_admins_who_are_strangers, where_only_admins_write] {
        for already_answering in [false, true] {
            let w = start();
            let [ana, bo, cy, di, _] = five(&w);
            w.settle();
            pass(&w, 30 * DAY);
            // The admins have new keys, and then Di asks for one too.
            for _ in 0..2 {
                ana.sync();
                bo.sync();
            }
            di.sync();
            let asked = w.server.last();
            if already_answering {
                let late = w.phones[3].clone();
                w.server.before(rpc::MEMBERS, move || {
                    late.with(|m| run(m.private_depart(G))).unwrap();
                });
            } else {
                di.with(|m| run(m.private_depart(G))).unwrap();
                assert_ne!(w.server.last(), asked);
                di.restart();
            }
            w.settle();
            w.settle();
            assert!(!di.in_group(), "already answering: {already_answering}");
            assert_eq!(agree(&[ana, bo, cy]), BTreeSet::from([1, 2, 3]));
        }
    }
}

/// The phone of whoever leaves dies after every possible request, and is started again.
#[test]
fn whoever_leaves_is_out_however_their_phone_dies() {
    leaves_however_their_phone_dies(with_admins_who_are_strangers);
}

fn leaves_however_their_phone_dies(start: fn() -> World) {
    for step in 1.. {
        for arrives in [false, true] {
            let w = start();
            let [ana, bo, cy, di, _] = five(&w);
            cy.die_after(step, arrives);
            let asked = cy.with(|m| run(m.private_depart(G)));
            let died = cy.died();
            cy.restart();
            w.settle();
            if cy.in_group() {
                assert!(asked.is_err(), "request {step}: said it was asked");
                cy.with(|m| run(m.private_depart(G))).unwrap();
                w.settle();
            }
            assert!(!cy.in_group(), "request {step}, arrives: {arrives}");
            agree(&[ana, bo, di]);
            ana.say("without Cy").unwrap();
            w.settle();
            assert!(di.has_read("without Cy"));
            if !died && arrives {
                assert!(step > 2, "there is something to interrupt");
                return;
            }
        }
    }
}

/// Only Ana and Bo may write, and neither has accepted Cy or Di.
fn where_only_admins_write() -> World {
    let w = with_admins_who_are_strangers();
    w.phones[0]
        .with(|m| run(m.set_policy(&G, |p| p.send = Role::Admin)))
        .unwrap();
    w.settle();
    w
}

/// The public key each phone's place in the group is encrypted to, as Ana has it.
fn leaf_keys(w: &World) -> Vec<Vec<u8>> {
    w.phones[0].with(|m| {
        let state = super::Checkpoint::load(G, &m.store).unwrap();
        state.group.members().map(|m| m.encryption_key).collect()
    })
}

#[test]
fn where_only_admins_write_the_others_leave_and_renew_without_knowing_an_admin() {
    let w = where_only_admins_write();
    let [ana, bo, cy, di, _] = five(&w);
    let everyone = BTreeSet::from([1, 2, 3, 4]);
    for month in 0..3 {
        let before = leaf_keys(&w);
        pass(&w, 30 * DAY);
        for _ in 0..4 {
            w.settle();
            pass(&w, HOUR);
        }
        let now = leaf_keys(&w);
        assert!(
            before.iter().all(|k| !now.contains(k)),
            "month {month}: someone has old keys"
        );
        assert_eq!(agree(&[ana, bo, cy, di]), everyone);
    }
    cy.with(|m| run(m.private_depart(G))).unwrap();
    w.settle();
    assert!(!cy.in_group());
    assert_eq!(agree(&[ana, bo, di]), BTreeSet::from([1, 2, 4]));
    // Everyone writes again, and nobody is dropped for having only read.
    ana.with(|m| run(m.set_policy(&G, |p| p.send = Role::Member)))
        .unwrap();
    w.settle();
    di.say("me too").unwrap();
    w.settle();
    assert!(bo.has_read("me too"));
    assert_eq!(agree(&[ana, bo, di]), BTreeSet::from([1, 2, 4]));
}

/// The phone of a reader who leaves dies after every possible request, and is started again.
#[test]
fn a_reader_who_leaves_is_out_however_their_phone_dies() {
    leaves_however_their_phone_dies(where_only_admins_write);
}

/// The last entry of the group's log, which is a request by someone who may only read.
fn last_request(w: &World) -> usize {
    let entry = w.server.last();
    assert!(entry.starts_with(ASK_RECORD));
    entry.len()
}

#[test]
fn a_readers_requests_look_alike_on_the_server() {
    let w = where_only_admins_write();
    let [_, _, cy, di, _] = five(&w);
    let places = w.server.packets.borrow().len();
    pass(&w, 30 * DAY);
    cy.sync();
    let renewal = last_request(&w);
    di.sync();
    di.with(|m| run(m.private_depart(G))).unwrap();
    assert_eq!(last_request(&w), renewal);
    assert_eq!(
        w.server.packets.borrow().len(),
        places,
        "nobody is written to"
    );
    w.settle();
    assert!(cy.in_group() && !di.in_group());
}

/// Writes what `make` gives at the next place, signed by `p` with the key for requests.
fn forge(
    p: &Phone,
    make: impl FnOnce(&mut super::Advance, &super::super::DeviceSigner) -> Vec<u8>,
) {
    p.with(|m| {
        let mut state = super::Checkpoint::load(G, &m.store).unwrap();
        let body = make(&mut state, &m.mls_signer);
        let cp = &state.checkpoint;
        let input = super::statement(&G, cp.epoch, cp.rev, cp.seq + 1, Class::Ask, &body);
        let sig = {
            let dir = m.private_directory(G).unwrap();
            let view = super::Roster::verify(&state.group, |d, k| dir.resolve(d, k)).unwrap();
            let keys = view.load_grant(&m.local, cp.public, &m.store).unwrap();
            assert!(keys.sign(Class::Members, &input).is_err());
            keys.sign(Class::Ask, &input).unwrap()
        };
        let slot = rpc::Slot {
            epoch: cp.epoch,
            rev: cp.rev,
            seq: cp.seq,
            notify: false,
        };
        // The phone's own sending keys have moved on.
        cp.save(&state.provider, &m.store).unwrap();
        let wire = rpc::ask(G, slot, &sig, &body);
        assert_eq!(run(m.net().private_log(wire)).unwrap().0, 200);
        // It isn't in its outbox, and OpenMLS can't read what it wrote: go past it here too.
        let mut state = super::Checkpoint::load(G, &m.store).unwrap();
        state.checkpoint.seq += 1;
        state.checkpoint.save(&state.provider, &m.store).unwrap();
    });
}

/// Everyone has the key for requests. What someone does with it must not stop the others.
#[test]
fn nobody_can_hold_up_a_group_with_the_key_for_requests() {
    use openmls::prelude::tls_codec::Serialize as _;
    let message = |plain: &'static [u8]| {
        move |state: &mut super::Advance, signer: &super::super::DeviceSigner| {
            state.group.set_aad(vec![VERSION, Class::Ask.code()]);
            let sealed = state
                .group
                .create_message(&state.provider, signer, plain)
                .unwrap();
            sealed.tls_serialize_detached().unwrap()
        }
    };
    let post = b"PG1D\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01\x01hello";
    for start in [group, where_only_admins_write] {
        let w = start();
        let [ana, bo, cy, di, _] = five(&w);
        let before = agree(&[ana, bo, cy, di]);
        // Noise, a message, an empty request and a request for nobody.
        forge(cy, |state, signer| {
            let mut wire = message(b"noise")(state, signer);
            let end = wire.len() - 1;
            wire[end] ^= 1;
            wire
        });
        w.settle();
        for plain in [&post[..], b"PG1Q", b"PG1Q\0\0"] {
            forge(cy, message(plain));
            w.settle();
        }
        let place = w.server.head().1;
        for p in [ana, bo, di] {
            let at = p.with(|m| super::Checkpoint::load(G, &m.store).unwrap().checkpoint.seq);
            assert_eq!(at, place, "someone reads no further");
            assert!(!p.has_read("hello"));
        }
        ana.say("still fine").unwrap();
        w.settle();
        for p in [bo, cy, di] {
            assert!(p.has_read("still fine"));
        }
        assert_eq!(agree(&[ana, bo, cy, di]), before);
        di.with(|m| run(m.private_depart(G))).unwrap();
        w.settle();
        assert!(!di.in_group(), "requests still work");
    }
}
