//! A run with a script that a visitor can interrupt.

use std::collections::{BTreeMap, VecDeque};

use songbird_sim_checks::{Report, check};
use songbird_sim_core::engine::Refusal;
use songbird_sim_core::scenario::{Action, Expect, Finish, SCHEMA};
use songbird_sim_core::{Command, Engine, Run, RunEnd, Scenario, ScenarioError, World};

/// The most events one run may hold in a page: past it, the world only answers questions.
pub(crate) const MAX_EVENTS: usize = 200_000;
/// Steps looked through for one more event.
const LOOK: u64 = 20_000;

/// See the module.
#[derive(Debug, Clone)]
pub struct Player {
    run: Run,
    script: VecDeque<Action>,
    preset: String,
    id: String,
    /// The scenario heals the world once its faults have happened: this long after, so that
    /// what they did can be seen first.
    heals: bool,
}

const HEALS_AFTER_MS: u64 = 3_000;

impl Player {
    /// An open world.
    #[must_use]
    pub fn new(world: World, seed: u64) -> Self {
        Self {
            preset: world.preset.clone(),
            run: Run::new(world, seed),
            script: VecDeque::new(),
            id: "my-run".into(),
            heals: false,
        }
    }

    /// A scenario at its start.
    ///
    /// # Errors
    /// [`ScenarioError`].
    pub fn open(s: &Scenario) -> Result<Self, ScenarioError> {
        let mut p = Self::new(s.world()?, s.seed()?);
        p.script = s.actions.iter().cloned().collect();
        p.id.clone_from(&s.id);
        p.heals = s.finish.heal_after_hook;
        p.due();
        Ok(p)
    }

    /// The engine.
    #[must_use]
    pub const fn engine(&self) -> &Engine {
        self.run.engine()
    }

    fn full(&self) -> bool {
        self.engine().events().len() >= MAX_EVENTS
    }

    /// Gives a command now.
    ///
    /// # Errors
    /// [`Refusal`].
    pub fn give(&mut self, c: &Command) -> Result<u64, Refusal> {
        if self.full() {
            return Err(Refusal(
                "this run is as long as a page can hold; reset to go on".into(),
            ));
        }
        self.run.give(c)
    }

    /// How many commands wait for their times.
    #[must_use]
    pub fn scripted(&self) -> usize {
        self.script.len()
    }

    /// When nothing is on its way and the next command is still far off: the moment to go on to,
    /// a little before it.
    #[must_use]
    pub fn lull(&self) -> Option<u64> {
        const LONG: u64 = 2_500;
        const BEFORE: u64 = 900;
        let at = self.script.front()?.at_ms;
        (self.engine().uneventful() && at > self.engine().now() + LONG).then(|| at - BEFORE)
    }

    /// Drops the script.
    pub fn take_over(&mut self) {
        self.heals = false;
        self.script.clear();
    }

    /// Gives the script's commands that are due now. One the world refuses is skipped: the
    /// visitor may have made it meaningless.
    fn due(&mut self) {
        while let Some(a) = self.script.front() {
            if a.at_ms > self.engine().now() {
                return;
            }
            if let Some(a) = self.script.pop_front() {
                let _ = self.run.give(&a.command);
            }
        }
    }

    /// Plans the healing once every fault of the script has happened.
    fn plan_healing(&mut self) {
        let hit = |e: &&songbird_sim_core::Event| e.kind == songbird_sim_core::Kind::HookHit;
        if self.heals
            && self.script.is_empty()
            && !self.engine().hooks_waiting()
            && let Some(last) = self.engine().events().iter().rev().find(hit)
        {
            let at_ms = last.t + HEALS_AFTER_MS;
            self.heals = false;
            self.script.push_back(Action {
                at_ms,
                command: Command::Heal {},
            });
        }
    }

    /// Runs to `t`, giving scripted commands on the way.
    pub fn advance(&mut self, t: u64, budget: u64) -> bool {
        let mut left = budget;
        while !self.full() {
            // The fault that is waited for is noticed when it happens, however far this goes.
            while self.heals && self.script.is_empty() && left > 0 {
                let before = self.engine().steps();
                let more = self.run.next_event(left, t).is_some();
                left = left.saturating_sub(self.engine().steps() - before);
                self.plan_healing();
                if !more {
                    break;
                }
            }
            let stop = self.script.front().map_or(t, |a| a.at_ms.min(t));
            let before = self.engine().steps();
            if !self.run.advance_until(stop, left) {
                return false;
            }
            left = left.saturating_sub(self.engine().steps() - before);
            self.due();
            if stop >= t {
                return true;
            }
        }
        true
    }

    /// Runs to the next observation.
    pub fn next_event(&mut self) -> Option<u64> {
        if self.full() {
            return None;
        }
        let before = u64::try_from(self.engine().events().len()).unwrap_or(0);
        while let Some(at) = self.script.front().map(|a| a.at_ms) {
            if let Some(e) = self.run.next_event(LOOK, at) {
                return Some(e);
            }
            if !self.advance(at, LOOK) {
                return None;
            }
            if u64::try_from(self.engine().events().len()).unwrap_or(0) > before {
                return Some(before + 1);
            }
        }
        self.run.next_event(LOOK, u64::MAX)
    }

    /// Goes back to just after an event. The commands given since then wait for their times
    /// again: played on, the run is the same one. [`Player::take_over`] makes it another.
    pub fn back_to(&mut self, event: u64) {
        let run = self.run.at_event(event);
        self.rewind(run);
    }

    /// Goes back to a time, likewise.
    pub fn back_to_time(&mut self, t: u64) {
        if t < self.engine().now() {
            let run = self.run.at_time(t);
            self.rewind(run);
        }
    }

    fn rewind(&mut self, run: Run) {
        let kept = run.inputs().len();
        let later: Vec<Action> = self
            .run
            .inputs()
            .iter()
            .skip(kept)
            .map(|i| Action {
                at_ms: i.at_ms,
                command: i.command.clone(),
            })
            .collect();
        self.run = run;
        for a in later.into_iter().rev() {
            self.script.push_front(a);
        }
    }

    /// Whether nothing is on its way and nothing is scripted.
    #[must_use]
    pub fn quiet(&self) -> bool {
        self.script.is_empty() && self.engine().quiet()
    }

    /// The checks, now. A run still moving is judged on what must always hold, not on what
    /// recovery owes.
    #[must_use]
    pub fn judge(&self) -> Report {
        let end = if self.quiet() {
            RunEnd::Settled
        } else {
            RunEnd::Finished
        };
        check(
            self.engine().world(),
            self.engine().events(),
            end,
            &Expect::new(),
        )
    }

    /// The trace's digest.
    #[must_use]
    pub fn digest(&self) -> String {
        self.run.digest()
    }

    /// The run as a scenario.
    #[must_use]
    pub fn replay(&self) -> Scenario {
        let mut actions: Vec<Action> = self
            .run
            .inputs()
            .iter()
            .map(|i| Action {
                at_ms: i.at_ms,
                command: i.command.clone(),
            })
            .collect();
        actions.extend(self.script.iter().cloned());
        Scenario {
            schema: SCHEMA,
            id: self.id.clone(),
            seed: self.run.seed().to_string(),
            world: self.preset.clone(),
            actions,
            finish: Finish {
                heal_after_hook: self.heals,
                drain_budget_ms: 0,
                max_events: 200_000,
            },
            expect: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    const STORY: &str = include_str!("../../../tests/simulation/scenarios/platform-change.json");

    #[test]
    fn a_visitor_can_take_over_and_share_what_they_did() {
        let mut p = Player::open(&Scenario::parse(STORY).unwrap()).unwrap();
        assert!(p.advance(5_000, 1_000_000));
        p.take_over();
        p.give(&Command::Disconnect {
            device: "lia.phone".into(),
        })
        .unwrap();
        assert!(p.advance(30_000, 1_000_000));
        let shared = serde_json::to_string(&p.replay()).unwrap();
        let mut again = Player::open(&Scenario::parse(&shared).unwrap()).unwrap();
        again.advance(30_000, 1_000_000);
        assert_eq!(again.digest(), p.digest());
        assert_eq!(p.replay().actions.len(), 3);
    }

    #[test]
    fn going_back_and_on_again_is_the_same_run_until_someone_takes_over() {
        let mut p = Player::open(&Scenario::parse(STORY).unwrap()).unwrap();
        p.advance(60_000, 1_000_000);
        let (whole, events) = (p.digest(), p.engine().events().len());
        for t in [45_000, 11_000, 0] {
            p.back_to_time(t);
            assert!(p.engine().now() <= t && p.engine().events().len() < events);
            p.advance(60_000, 1_000_000);
            assert_eq!(p.digest(), whole, "from {t}");
        }
        p.back_to(100);
        assert_eq!(p.engine().events().len(), 100);
        p.take_over();
        p.advance(60_000, 1_000_000);
        assert_ne!(p.digest(), whole);
    }

    #[test]
    fn a_scenario_that_heals_the_world_does_so_where_it_can_be_seen() {
        let s = include_str!("../../../tests/simulation/scenarios/lost-ack-one-copy.json");
        let mut p = Player::open(&Scenario::parse(s).unwrap()).unwrap();
        p.advance(60_000, 1_000_000);
        assert!(p.quiet());
        let lia = &p.engine().snapshot().devices[1];
        assert!(lia.connected && lia.messages.len() == 1 && lia.waiting_total == 0);
        let last = p.replay().actions.last().unwrap().command.clone();
        assert_eq!(last, Command::Heal {});
    }

    /// A month in which nothing happens is passed over, not played.
    #[test]
    fn a_month_away_is_passed_over() {
        for s in [
            include_str!("../../../tests/simulation/scenarios/left-too-long.json"),
            include_str!("../../../tests/simulation/scenarios/a-month-away.json"),
            include_str!("../../../tests/simulation/scenarios/back-after-a-month.json"),
        ] {
            let mut p = Player::open(&Scenario::parse(s).unwrap()).unwrap();
            let mut played = 0;
            while p.scripted() > 0 {
                let now = p.engine().now();
                let to = p.lull().unwrap_or(now + 100);
                p.advance(to, 1_000_000);
                played += 1;
                assert!(played < 1_200, "two minutes, and still at {now} ms");
            }
        }
    }

    #[test]
    fn stepping_and_running_give_the_same_story() {
        let s = Scenario::parse(STORY).unwrap();
        let mut a = Player::open(&s).unwrap();
        a.advance(50_000, 1_000_000);
        let mut b = Player::open(&s).unwrap();
        while b.engine().now() < 50_000 {
            if b.next_event().is_none() {
                b.advance(b.engine().now() + 1_000, 1_000_000);
            }
        }
        let n = a.engine().events().len().min(b.engine().events().len());
        for (x, y) in a.engine().events()[..n].iter().zip(b.engine().events()) {
            assert_eq!(x, y);
        }
        assert!(n > 100);
    }
}
