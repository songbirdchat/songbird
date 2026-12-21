//! Group membership histories. Operates only on fresh synthetic client state.
#[cfg(not(target_os = "ios"))]
pub mod access;
pub mod adds;
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub const STRATEGIES: [&str; 13] = [
    "fixed",
    "cluster",
    "spread",
    "focus",
    "relay",
    "local",
    "relay_local",
    "combined",
    "mixed",
    "mixed_combined",
    "four",
    "one_extra",
    "maintenance",
];

struct Row {
    phase: &'static str,
    members: usize,
    before: usize,
    commit: usize,
    welcome: usize,
    tree: usize,
}

impl Row {
    // One copy per other pre-commit member, including a departing client.
    // Charge each joiner a full copy of the batch Welcome and current tree.
    fn download(&self) -> usize {
        (self.before - 1) * self.commit
            + self.members.saturating_sub(self.before) * (self.welcome + self.tree)
    }
}

struct Fixture {
    live: BTreeMap<usize, (Client, MlsGroup)>,
    rows: Vec<Row>,
    offline: BTreeMap<usize, Vec<std::rc::Rc<[u8]>>>,
}

impl Fixture {
    fn new() -> Self {
        let c = Client::new(0);
        let config = MlsGroupCreateConfig::builder()
            .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
            .max_past_epochs(1)
            .ciphersuite(GROUP_CIPHERSUITE)
            .build();
        let g = MlsGroup::new(&c.provider, &c.signer, &config, c.credential.clone()).unwrap();
        Self {
            live: BTreeMap::from([(0, (c, g))]),
            rows: vec![],
            offline: BTreeMap::new(),
        }
    }

    fn advance(
        &mut self,
        phase: &'static str,
        sender: usize,
        msg: &MlsMessageOut,
        removed: Option<usize>,
        added: usize,
    ) {
        assert!(!self.offline.contains_key(&sender));
        let bytes: std::rc::Rc<[u8]> = msg.tls_serialize_detached().unwrap().into();
        let (c, g) = self.live.get_mut(&sender).unwrap();
        let before = g.members().count();
        let next = g.epoch().as_u64() + 1;
        g.merge_pending_commit(&c.provider).unwrap();
        let members = before + added - usize::from(removed.is_some());
        assert_eq!(g.members().count(), members);
        assert_eq!(g.epoch().as_u64(), next);
        for (&slot, (c, g)) in &mut self.live {
            if let Some(queue) = self.offline.get_mut(&slot) {
                assert_ne!(removed, Some(slot));
                queue.push(bytes.clone());
                continue;
            }
            if slot != sender {
                c.receive(g, &bytes, ContentType::Commit);
            }
            assert_eq!(g.is_active(), Some(slot) != removed);
        }
        if let Some(slot) = removed {
            self.live.remove(&slot).unwrap();
        }
        self.rows.push(Row {
            phase,
            members,
            before,
            commit: bytes.len(),
            welcome: 0,
            tree: 0,
        });
    }

    fn check(&self) {
        let (a, ga) = &self.live[&0];
        let count = self.rows.last().unwrap().members;
        assert!(self.live.len() >= 2);
        for (&slot, (c, g)) in &self.live {
            assert_eq!(g.ciphersuite(), GROUP_CIPHERSUITE);
            assert_eq!(g.own_leaf_index().u32() as usize, slot);
            if slot != 0 && !self.offline.contains_key(&slot) {
                agree(a, ga, c, g, count);
            }
        }
    }

    fn add(
        &mut self,
        phase: &'static str,
        sender: usize,
        slots: std::ops::Range<usize>,
        first_id: usize,
        keep: &BTreeSet<usize>,
    ) {
        self.add_with(phase, slots, first_id, keep, |_, _| sender);
    }

    fn add_with(
        &mut self,
        phase: &'static str,
        slots: std::ops::Range<usize>,
        first_id: usize,
        keep: &BTreeSet<usize>,
        pick: impl FnOnce(&Self, &[KeyPackage]) -> usize,
    ) {
        let added = slots.len();
        let with_roles = self.live[&0]
            .1
            .extensions()
            .unknown(songbird_groups::roles::ROLES_EXTENSION)
            .is_some();
        let mut joining = vec![];
        let packages: Vec<_> = slots
            .enumerate()
            .map(|(i, slot)| {
                let client = Client::new(first_id + i);
                let package = if with_roles {
                    adds::package(&client)
                } else {
                    client.package()
                };
                if keep.contains(&slot) {
                    joining.push((slot, client));
                }
                package
            })
            .collect();
        let sender = pick(self, &packages);
        let (c, g) = self.live.get_mut(&sender).unwrap();
        let (msg, w, _) = g.add_members(&c.provider, &c.signer, &packages).unwrap();
        self.advance(phase, sender, &msg, None, added);
        let tree = self.live[&sender]
            .1
            .export_ratchet_tree()
            .tls_serialize_detached()
            .unwrap();
        let row = self.rows.last_mut().unwrap();
        row.tree = tree.len();
        row.welcome = w.tls_serialize_detached().unwrap().len();
        for (slot, client) in joining {
            let group = client.join(&w, &tree);
            assert!(self.live.insert(slot, (client, group)).is_none());
        }
        self.check();
    }

    fn update(&mut self, phase: &'static str, sender: usize) {
        let (c, g) = self.live.get_mut(&sender).unwrap();
        let bundle = g
            .self_update(&c.provider, &c.signer, LeafNodeParameters::default())
            .unwrap();
        self.advance(phase, sender, bundle.commit(), None, 0);
        self.check();
    }

    fn remove(&mut self, sender: usize, slot: usize) {
        let index = self.live[&slot].1.own_leaf_index();
        let (c, g) = self.live.get_mut(&sender).unwrap();
        let (msg, _, _) = g.remove_members(&c.provider, &c.signer, &[index]).unwrap();
        self.advance("remove", sender, &msg, Some(slot), 0);
        self.check();
    }
}

fn simulate(n: usize, strategy: &str, trial: usize) -> Vec<Row> {
    assert!(matches!(n, 8 | 128 | 1024) && STRATEGIES.contains(&strategy));
    let rounds = (n / 2).min(16);
    let cycles = (n / 4).min(8);
    let relay = matches!(
        strategy,
        "relay" | "relay_local" | "combined" | "mixed_combined"
    );
    let local = matches!(
        strategy,
        "local" | "relay_local" | "combined" | "mixed_combined"
    );
    // Deterministic workload only. Key generation uses the unmodified device provider.
    let mut schedule = trial as u32;
    let senders: Vec<_> = (0..rounds)
        .map(|i| match strategy {
            "cluster" => i + 1,
            "mixed" | "mixed_combined" => {
                schedule = schedule.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (schedule >> (u32::BITS - n.ilog2())) as usize
            }
            "four" => (i % 4) * (n / 4),
            "spread" | "local" | "combined" => i * (n / rounds) + 1,
            // One representative from each sibling subtree of the creator, then repeat.
            "focus" => n >> (1 + i % n.ilog2() as usize),
            _ => 0,
        })
        .collect();
    let churn: Vec<_> = (1..=cycles).map(|i| i * (n / cycles) - 1).collect();
    let mut keep = BTreeSet::from([0, 1, n - 1]);
    keep.extend(&churn);
    keep.extend(&senders);
    if local {
        keep.extend(churn.iter().map(|slot| slot - 1));
    }
    // Keep every scheduled creator update. Count all additional commits separately.
    let extra = match strategy {
        "one_extra" => 1,
        "maintenance" => n.ilog2() - 1,
        _ => 0,
    };
    let helpers = (1..=extra).map(|depth| n >> depth);
    keep.extend(helpers.clone());
    let mut f = Fixture::new();
    let batch = 64.min(n / 2);
    for start in (0..n).step_by(batch) {
        let sender = if relay && start > 0 { start - 1 } else { 0 };
        let end = start + batch;
        let mut needed = keep.clone();
        if relay {
            needed.insert(end - 1);
        }
        f.add("setup", sender, start.max(1)..end, start.max(1), &needed);
        f.live.retain(|slot, _| needed.contains(slot));
    }
    f.update("fresh", 0);
    for sender in helpers {
        f.update("maintenance", sender);
    }
    for sender in senders {
        f.update("history", sender);
    }
    f.update("creator", 0);
    f.update("distant", n - 1);
    for (i, slot) in churn.into_iter().enumerate() {
        let sender = if local {
            slot - 1
        } else if strategy == "four" {
            (slot / (n / 4)) * (n / 4)
        } else {
            0
        };
        f.remove(sender, slot);
        f.add("replace", sender, slot..slot + 1, n + i, &keep);
    }
    f.update("after_churn", 0);
    f.rows
}

/// Report wire lengths only. Each trial starts with independent random keys.
pub fn run_trials(strategy: &str) {
    println!("strategy,trial,size,step,phase,before,members,commit,tree,welcome,download");
    for trial in 1..=3 {
        for n in [8, 128, 1024] {
            for (step, row) in simulate(n, strategy, trial).into_iter().enumerate() {
                println!(
                    "{strategy},{trial},{n},{step},{},{},{},{},{},{},{}",
                    row.phase,
                    row.before,
                    row.members,
                    row.commit,
                    row.tree,
                    row.welcome,
                    row.download()
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_history_converges_through_eviction_and_replacement() {
        for strategy in STRATEGIES {
            let rows = simulate(8, strategy, 1);
            let fresh = rows.iter().find(|r| r.phase == "fresh").unwrap();
            assert_eq!(
                fresh.commit,
                if matches!(
                    strategy,
                    "relay" | "relay_local" | "combined" | "mixed_combined"
                ) {
                    12_273
                } else {
                    13_444
                },
                "{strategy}"
            );
            assert_eq!(fresh.download(), 7 * fresh.commit);
            assert_eq!(rows.iter().filter(|r| r.phase == "history").count(), 4);
            for row in rows.iter().filter(|r| r.phase == "remove") {
                assert_eq!(row.download(), 7 * row.commit); // Includes the evictee.
                assert_eq!(row.members, 7);
            }
            for row in rows.iter().filter(|r| r.phase == "replace") {
                assert_eq!(row.download(), 6 * row.commit + row.tree + row.welcome);
                assert_eq!(row.members, 8);
            }
            assert_eq!(rows.last().unwrap().phase, "after_churn");
        }
    }

    #[test]
    fn maintenance_is_additive() {
        let baseline = simulate(8, "fixed", 1);
        for (strategy, extra) in [("one_extra", 1), ("maintenance", 2)] {
            let rows = simulate(8, strategy, 1);
            assert_eq!(rows.len(), baseline.len() + extra);
            assert!(
                rows.iter()
                    .filter(|r| r.phase != "maintenance")
                    .map(|r| r.phase)
                    .eq(baseline.iter().map(|r| r.phase))
            );
            assert!(rows.iter().find(|r| r.phase == "creator").unwrap().commit < 13_444);
        }
    }

    #[test]
    fn fixed_updates_leave_the_baseline_unchanged() {
        let rows = simulate(8, "fixed", 1);
        assert!(
            rows.iter()
                .filter(|r| matches!(r.phase, "history" | "creator"))
                .all(|r| r.commit == 13_444)
        );
    }
}
