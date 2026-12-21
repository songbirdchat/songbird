//! Matched add-only trials shared between the Mac and development iPhone.
#[cfg(any(test, target_os = "ios"))]
pub mod live;
use super::*;
use songbird_app_core::mls::{Policy, Roles, opportunistic};
use songbird_types::{AccountId, DeviceId};

fn fixture(policy: Policy) -> Fixture {
    let c = Client::new(0);
    let roles = Roles::new(AccountId::from_bytes([0; 16]), policy);
    let ds = DeviceSigner::generate().unwrap();
    let config = opportunistic::config(&roles, ds.public().try_into().unwrap()).unwrap();
    let g = MlsGroup::new(&c.provider, &c.signer, &config, c.credential.clone()).unwrap();
    Fixture {
        live: BTreeMap::from([(0, (c, g))]),
        rows: vec![],
        offline: BTreeMap::new(),
    }
}

pub(super) fn package(c: &Client) -> KeyPackage {
    KeyPackage::builder()
        .leaf_node_capabilities(opportunistic::capabilities())
        .build(
            GROUP_CIPHERSUITE,
            &c.provider,
            &c.signer,
            c.credential.clone(),
        )
        .unwrap()
        .key_package()
        .clone()
}

// This fixture assigns one synthetic account per synthetic device.
fn account(device: DeviceId) -> Option<AccountId> {
    Some(AccountId::from_bytes(*device.as_bytes()))
}

fn select(f: &Fixture, packages: &[KeyPackage], available: bool) -> Option<usize> {
    let owner = &f.live[&0].1;
    let selected = opportunistic::select(owner, packages, account, |candidate| {
        let index = candidate.u32() as usize;
        available
            && !f.offline.contains_key(&index)
            && f.live.get(&index).is_some_and(|(_, g)| {
                g.group_id() == owner.group_id()
                    && g.epoch() == owner.epoch()
                    && g.epoch_authenticator().as_slice() == owner.epoch_authenticator().as_slice()
                    && g.own_leaf_index() == candidate
                    && opportunistic::select(g, packages, account, |_| false) == Some(candidate)
            })
    })?;
    Some(selected.u32() as usize)
}

#[derive(Clone, Copy)]
enum Mode {
    Owner,
    Half,
    Ready,
}

#[derive(Default)]
struct Stats {
    helped: usize,
    attempts: usize,
    select_us: u128,
    steps: usize,
    fresh: usize,
    last: usize,
    add_bytes: usize,
    total: usize,
}

impl Stats {
    fn pick(&mut self, f: &Fixture, packages: &[KeyPackage], mode: Mode) -> usize {
        let available = match mode {
            Mode::Owner => false,
            Mode::Half => self.attempts % 2 == 1,
            Mode::Ready => true,
        };
        let start = Instant::now();
        let chosen = select(f, packages, available).unwrap();
        self.select_us += start.elapsed().as_micros();
        self.attempts += 1;
        self.helped += usize::from(chosen != 0);
        chosen
    }
}

fn trial(n: usize, waves: bool, mode: Mode) -> Stats {
    let mut f = fixture(Policy::GROUP);
    let mut s = Stats::default();
    let batch = if waves { 64.min(n / 2) } else { n };
    let cycles = 4.min(n / 4);
    let targets: Vec<_> = (1..=cycles).map(|i| i * n / cycles - 1).collect();
    let mut keep = BTreeSet::from([0, 1]);
    for &slot in &targets {
        keep.extend([slot - 1, slot]);
    }
    for start in (0..n).step_by(batch) {
        let end = start + batch;
        let mut needed = keep.clone();
        needed.insert(end - 1);
        f.add_with("setup", start.max(1)..end, start.max(1), &needed, |g, p| {
            s.pick(g, p, mode)
        });
        f.live.retain(|i, _| needed.contains(i));
    }
    f.update("fresh", 0);
    s.fresh = f.rows.last().unwrap().commit;
    for (i, &target) in targets.iter().enumerate() {
        // Removals stay with the owner in every mode and happen before any selection.
        f.remove(0, target);
        f.add_with("replace", target..target + 1, n + i, &keep, |g, p| {
            s.pick(g, p, mode)
        });
    }
    f.update("final", 0);
    s.last = f.rows.last().unwrap().commit;
    s.steps = f.rows.len();
    assert_eq!(s.steps, n / batch + 2 * cycles + 2);
    for row in f.rows {
        if row.welcome != 0 {
            s.add_bytes += row.commit;
        }
        s.total += row.commit + row.tree + row.welcome + row.download();
    }
    s
}

pub const HEADER: &str = "size,setup,mode,steps,adds,helped,select_us,fresh_bytes,final_bytes,add_commit_bytes,modeled_bytes";
pub fn run(code: u32) -> Option<String> {
    let n = match code / 10 {
        0 => 8,
        1 => 128,
        2 => 1024,
        _ => return None,
    };
    let (waves, mode, label) = match code % 10 {
        0 => (false, Mode::Owner, "owner"),
        1 => (false, Mode::Half, "half"),
        2 => (false, Mode::Ready, "ready"),
        3 => (true, Mode::Owner, "owner"),
        4 => (true, Mode::Half, "half"),
        5 => (true, Mode::Ready, "ready"),
        _ => return None,
    };
    let setup = if waves { "waves" } else { "bulk" };
    let s = trial(n, waves, mode);
    Some(format!(
        "{n},{setup},{label},{},{},{},{},{},{},{},{}",
        s.steps, s.attempts, s.helped, s.select_us, s.fresh, s.last, s.add_bytes, s.total
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use songbird_app_core::mls::Role;

    #[test]
    fn only_a_current_authorized_member_can_accept_an_add() {
        let mut f = fixture(Policy::GROUP);
        let all = BTreeSet::from([0, 1, 2, 3]);
        f.add("setup", 0, 1..4, 1, &all);
        let packages = [package(&Client::new(4))];
        assert_eq!(select(&f, &packages, true), Some(3));
        assert_eq!(select(&f, &packages, false), Some(0));
        f.offline.insert(3, vec![]);
        f.update("history", 0);
        f.offline.clear(); // Simulate a connected device still behind by one epoch.
        assert_eq!(select(&f, &packages, true), Some(0));
        assert!(select(&f, &[], true).is_none());
        assert!(select(&f, &[package(&Client::new(2))], true).is_none());
        assert!(opportunistic::select(&f.live[&0].1, &packages, |_| None, |_| true).is_none());
    }

    #[test]
    fn no_privilege_lending_or_pending_work() {
        let mut f = fixture(Policy {
            add: Role::Admin,
            ..Policy::GROUP
        });
        f.add("setup", 0, 1..4, 1, &BTreeSet::from([0, 1, 2, 3]));
        let packages = [package(&Client::new(4))];
        assert_eq!(select(&f, &packages, true), Some(0));
        assert!(opportunistic::select(&f.live[&1].1, &packages, account, |_| true).is_none());
        let (c, g) = f.live.get_mut(&0).unwrap();
        g.self_update(&c.provider, &c.signer, LeafNodeParameters::default())
            .unwrap();
        assert!(select(&f, &packages, true).is_none());
    }

    #[test]
    fn add_only_comparison_keeps_membership_and_refresh_counts_equal() {
        for waves in [false, true] {
            let baseline = trial(8, waves, Mode::Owner);
            let optimized = trial(8, waves, Mode::Ready);
            assert_eq!(baseline.steps, optimized.steps);
            assert_eq!(baseline.helped, 0);
            assert!(optimized.helped > 0);
            assert!(optimized.last <= baseline.last);
        }
    }
}
