//! Permission and availability experiments on the isolated membership fixture.
use super::*;
use songbird_groups::roles::{Change, Policy, Role, Roles, authorize};
use songbird_types::AccountId;

pub const CASES: [&str; 9] = [
    "owner",
    "early",
    "distributed",
    "intermittent",
    "offline",
    "open_half",
    "open",
    "members",
    "members_half",
];

fn id(i: usize) -> AccountId {
    AccountId::from_bytes((i as u128).to_be_bytes())
}

// Select a current member sharing the smallest subtree with the affected
// position. Ties favor the owner, then the earliest eligible candidate.
fn choose(
    roles: &Roles,
    change: &Change,
    online: &BTreeSet<usize>,
    target: usize,
) -> Option<usize> {
    let mut next = roles.clone();
    next.explicit.retain(|a, _| change.after.contains(a));
    online
        .iter()
        .copied()
        .filter(|&i| {
            change.after.contains(&id(i)) && authorize(&id(i), roles, &next, change).is_ok()
        })
        .min_by_key(|i| usize::BITS - (i ^ target).leading_zeros())
}

fn roster(f: &Fixture) -> BTreeSet<AccountId> {
    f.live[&0]
        .1
        .members()
        .map(|m| AccountId::from_slice(m.credential.serialized_content()).unwrap())
        .collect()
}

fn addition(f: &Fixture, added: std::ops::Range<usize>) -> Change {
    let before = roster(f);
    let gained: BTreeSet<_> = added.map(id).collect();
    let after = before.union(&gained).copied().collect();
    Change {
        before,
        after,
        gained,
        ..Default::default()
    }
}

#[derive(Default)]
struct ResultRow {
    fresh: usize,
    creator: usize,
    distant: usize,
    final_size: usize,
    other_setup: usize,
    other_adds: usize,
    other_removes: usize,
    replayed: usize,
    replay_bytes: usize,
    commits: usize,
    updates: usize,
    setup: usize,
    churn: usize,
    total: usize,
}

// A device can only be selected after processing every queued commit.
// Charge each deferred delivery once, like an online delivery.
fn resume(f: &mut Fixture, slot: usize, r: &mut ResultRow) {
    if let Some(queue) = f.offline.remove(&slot) {
        let (c, g) = f.live.get_mut(&slot).unwrap();
        for msg in queue {
            c.receive(g, &msg, ContentType::Commit);
            r.replayed += 1;
            r.replay_bytes += msg.len();
        }
        f.check();
    }
}

fn ready(case: &str, trial: usize, offset: usize, event: usize) -> bool {
    match case {
        "offline" | "owner" => false,
        // Alternating two-event online and offline windows with staggered starts.
        "intermittent" | "open_half" | "members_half" => (event + offset + trial) % 4 < 2,
        _ => true,
    }
}

fn simulate_access(n: usize, setup: &str, case: &str, trial: usize) -> ResultRow {
    assert!(
        matches!(n, 8 | 128 | 1024) && matches!(setup, "waves" | "bulk") && CASES.contains(&case)
    );
    let mut r = ResultRow::default();
    let mut f = Fixture::new();
    let mut policy = Policy::GROUP;
    if !matches!(case, "open" | "open_half" | "members" | "members_half") {
        policy.add = Role::Admin;
    }
    let mut roles = Roles::new(id(0), policy);
    let admins = match case {
        "owner" | "members" | "members_half" => vec![],
        "early" => vec![1, 2, 4],
        _ => vec![n / 4, n / 2, 3 * n / 4],
    };
    // Vary the removal locations across the three trials. Never remove a helper.
    let cycles = 8.min(n / 4);
    let segment = n / cycles;
    let targets: Vec<_> = (0..cycles)
        .map(|i| i * segment + 3 + 4 * ((trial * 7 + i * 13) % (segment / 4)))
        .collect();
    let mut helpers: BTreeSet<_> = admins.iter().copied().collect();
    if policy.add == Role::Member {
        helpers.extend(targets.iter().map(|slot| slot - 1));
    }
    let mut keep = BTreeSet::from([0, 1, n - 1, n / 2, n - 2]);
    keep.extend(&targets);
    keep.extend(&helpers);
    let batch = if setup == "bulk" { n } else { 64.min(n / 2) };
    for start in (0..n).step_by(batch) {
        let end = start + batch;
        let mut online = BTreeSet::from([0]);
        if start > 0 && ready(case, trial, 0, start / batch) {
            online.insert(start - 1);
        }
        let slots = start.max(1)..end;
        let change = addition(&f, slots.clone());
        // At a block boundary the owner and previous leaf may tie. Give
        // the prior batch's last member first refusal for this add only.
        let sender = choose(&roles, &change, &online, start.saturating_sub(1)).unwrap();
        r.other_setup += usize::from(sender != 0);
        let mut needed = keep.clone();
        needed.insert(end - 1);
        f.add("setup", sender, slots, start.max(1), &needed);
        assert_eq!(roster(&f), change.after);
        f.live.retain(|i, _| needed.contains(i));
    }

    // A pre-existing role snapshot for the churn workload. No promotions in
    // response to availability or tree position. No role changes on the wire.
    for &slot in &admins {
        roles.explicit.insert(id(slot), Role::Admin);
    }
    let mut refresh = |phase, slot| {
        let before = roster(&f);
        let change = Change {
            after: before.clone(),
            before,
            ..Default::default()
        };
        authorize(&id(slot), &roles, &roles, &change).unwrap();
        f.update(phase, slot);
        assert_eq!(roster(&f), change.after);
        r.updates += 1;
        f.rows.last().unwrap().commit
    };
    r.fresh = refresh("fresh", 0);
    for i in 0..16.min(n / 2) {
        refresh("history", [0, 1, n / 2, n - 2][i % 4]);
    }
    r.creator = refresh("creator", 0);
    r.distant = refresh("distant", n - 1);

    for (i, &target) in targets.iter().enumerate() {
        for adding in [false, true] {
            let event = 2 * i + usize::from(adding);
            let mut online = BTreeSet::from([0]);
            for &slot in &helpers {
                let offset = if admins.contains(&slot) {
                    slot / (n / 4)
                } else {
                    slot / 4
                };
                if ready(case, trial, offset, event) {
                    resume(&mut f, slot, &mut r);
                    // Other retained clients exist only for convergence checks.
                    // Never route using knowledge of later replacements.
                    if admins.contains(&slot) || slot == target - 1 {
                        online.insert(slot);
                    }
                } else {
                    f.offline.entry(slot).or_default();
                }
            }
            let change = if adding {
                addition(&f, n + i..n + i + 1)
            } else {
                let before = roster(&f);
                let mut after = before.clone();
                assert!(after.remove(&id(target)));
                Change {
                    before,
                    after,
                    lost: BTreeSet::from([id(target)]),
                    ..Default::default()
                }
            };
            let sender = choose(&roles, &change, &online, target).unwrap();
            assert!(f.live[&sender].1.epoch() == f.live[&0].1.epoch());
            if adding {
                r.other_adds += usize::from(sender != 0);
                f.add("replace", sender, target..target + 1, n + i, &keep);
            } else {
                r.other_removes += usize::from(sender != 0);
                f.remove(sender, target);
            }
            assert_eq!(roster(&f), change.after);
        }
    }
    // Final creator measurement proceeds even with helpers still offline.
    let before = roster(&f);
    let change = Change {
        after: before.clone(),
        before,
        ..Default::default()
    };
    authorize(&id(0), &roles, &roles, &change).unwrap();
    f.update("after_churn", 0);
    r.updates += 1;
    r.final_size = f.rows.last().unwrap().commit;
    for slot in helpers {
        resume(&mut f, slot, &mut r);
    }
    assert!(f.offline.is_empty());
    f.check();
    r.commits = f.rows.len();
    for row in f.rows {
        let cost = row.commit + row.welcome + row.tree + row.download();
        r.total += cost;
        match row.phase {
            "setup" => r.setup += cost,
            "remove" | "replace" => r.churn += cost,
            _ => {}
        }
    }
    r
}

pub fn run(case: &str) {
    println!(
        "case,setup,size,trial,commits,updates,other_setup,other_removes,other_adds,replayed,replay_bytes,fresh,creator,distant,final,setup_bytes,churn_bytes,total_bytes"
    );
    for trial in 1..=3 {
        for n in [8, 128, 1024] {
            for setup in ["bulk", "waves"] {
                let r = simulate_access(n, setup, case, trial);
                println!(
                    "{case},{setup},{n},{trial},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                    r.commits,
                    r.updates,
                    r.other_setup,
                    r.other_removes,
                    r.other_adds,
                    r.replayed,
                    r.replay_bytes,
                    r.fresh,
                    r.creator,
                    r.distant,
                    r.final_size,
                    r.setup,
                    r.churn,
                    r.total
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_is_mandatory_even_for_a_better_position() {
        let (mut roles, mut change) = removal();
        let everyone = BTreeSet::from([0, 1, 2, 4, 6]);
        for rank in [Role::ReadOnly, Role::Member, Role::Moderator] {
            roles.explicit.insert(id(6), rank);
            assert_eq!(choose(&roles, &change, &everyone, 7), Some(4));
        }
        roles.explicit.insert(id(7), Role::Admin);
        assert_eq!(choose(&roles, &change, &everyone, 7), Some(0));
        assert_eq!(choose(&roles, &change, &BTreeSet::from([4, 6]), 7), None);
        change.lost.clear();
        change.after = change.before.clone();
        change.gained.insert(id(9));
        change.after.insert(id(9));
        assert_eq!(choose(&roles, &change, &everyone, 7), Some(6));
        assert_eq!(choose(&roles, &change, &BTreeSet::from([9]), 9), None);
        roles.policy.add = Role::Admin;
        assert_eq!(choose(&roles, &change, &everyone, 7), Some(4));
    }

    fn removal() -> (Roles, Change) {
        let mut roles = Roles::new(id(0), Policy::GROUP);
        roles.explicit.insert(id(4), Role::Admin);
        let change = Change {
            before: (0..8).map(id).collect(),
            after: (0..7).map(id).collect(),
            lost: BTreeSet::from([id(7)]),
            ..Default::default()
        };
        (roles, change)
    }

    #[test]
    fn an_offline_admin_never_blocks_a_removal() {
        let (roles, change) = removal();
        assert_eq!(choose(&roles, &change, &BTreeSet::from([0, 6]), 7), Some(0));
        assert_eq!(choose(&roles, &change, &BTreeSet::from([6]), 7), None);
        assert_eq!(choose(&roles, &change, &BTreeSet::from([4]), 7), Some(4));
    }

    #[test]
    fn replay_delivers_each_skipped_epoch_once_before_reuse() {
        let mut f = Fixture::new();
        let mut r = ResultRow::default();
        f.add("setup", 0, 1..4, 1, &BTreeSet::from([1, 2, 3]));
        f.offline.insert(2, vec![]);
        f.update("history", 0);
        f.remove(0, 3);
        assert!(f.live[&2].1.epoch() != f.live[&0].1.epoch());
        resume(&mut f, 2, &mut r);
        resume(&mut f, 2, &mut r);
        assert_eq!(r.replayed, 2);
        assert_eq!(r.replay_bytes, f.rows[1].commit + f.rows[2].commit);
        f.update("history", 2);
        f.check();
    }

    #[test]
    fn member_adds_never_delegate_removals_to_members() {
        for case in ["members", "members_half"] {
            let r = simulate_access(8, "waves", case, 1);
            assert_eq!(r.other_removes, 0);
            assert!(r.other_adds > 0);
        }
    }

    #[test]
    fn disconnected_devices_catch_up_and_no_scheduled_refresh_is_lost() {
        for setup in ["bulk", "waves"] {
            let fixed = simulate_access(8, setup, "owner", 1);
            let offline = simulate_access(8, setup, "offline", 1);
            assert_eq!(fixed.total, offline.total);
            assert_eq!(offline.other_removes + offline.other_adds, 0);
            assert!(offline.replayed > 0);
            for case in CASES {
                let r = simulate_access(8, setup, case, 1);
                assert_eq!(r.updates, 8);
                assert_eq!(r.commits, fixed.commits);
            }
        }
    }
}
