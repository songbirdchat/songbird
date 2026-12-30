//! A run: a world, the inputs given to it, and the way back to any earlier moment.

use std::collections::VecDeque;

use serde::Serialize;

use crate::engine::{Engine, Refusal};
use crate::event::Event;
use crate::rng::Digest;
use crate::scenario::{Command, ENGINE, Scenario, ScenarioError};
use crate::world::World;

/// Checkpoints kept, oldest dropped first after the one at the start.
const CHECKPOINTS: usize = 24;
/// Steps between checkpoints.
const EVERY: u64 = 512;

/// A command as given: after how many scheduler steps, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Input {
    /// Steps done before it.
    pub step: u64,
    /// Virtual time.
    pub at_ms: u64,
    /// What.
    #[serde(flatten)]
    pub command: Command,
}

/// How a scripted run stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunEnd {
    /// Everything on its way arrived within the budget.
    Settled,
    /// The time budget passed with things still on their way.
    OutOfTime,
    /// The event budget was spent.
    OutOfEvents,
    /// Every command ran; no recovery phase was asked for.
    Finished,
}

/// A run in progress.
#[derive(Debug, Clone)]
pub struct Run {
    engine: Engine,
    start: Engine,
    marks: VecDeque<(u64, Engine)>,
    inputs: Vec<Input>,
    seed: u64,
}

impl Run {
    /// A new run.
    #[must_use]
    pub fn new(world: World, seed: u64) -> Self {
        Self::from_engine(Engine::new(world, seed), seed)
    }

    /// A run over an engine at its start.
    #[must_use]
    pub fn from_engine(engine: Engine, seed: u64) -> Self {
        Self {
            start: engine.clone(),
            engine,
            marks: VecDeque::new(),
            inputs: Vec::new(),
            seed,
        }
    }

    /// The engine now.
    #[must_use]
    pub const fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The seed.
    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// Every command accepted so far.
    #[must_use]
    pub fn inputs(&self) -> &[Input] {
        &self.inputs
    }

    /// Gives a command now.
    ///
    /// # Errors
    /// [`Refusal`]: nothing changed.
    pub fn give(&mut self, c: &Command) -> Result<u64, Refusal> {
        let id = self.engine.apply(c)?;
        self.inputs.push(Input {
            step: self.engine.steps(),
            at_ms: self.engine.now(),
            command: c.clone(),
        });
        Ok(id)
    }

    fn step(&mut self) -> Option<u64> {
        if self.engine.steps().is_multiple_of(EVERY) && self.engine.steps() > 0 {
            if self.marks.len() >= CHECKPOINTS {
                self.marks.pop_front();
            }
            if self
                .marks
                .back()
                .is_none_or(|(s, _)| *s < self.engine.steps())
            {
                self.marks
                    .push_back((self.engine.steps(), self.engine.clone()));
            }
        }
        self.engine.step()
    }

    /// Runs until `t`, or until `budget` steps are done. `true` when `t` was reached.
    pub fn advance_until(&mut self, t: u64, budget: u64) -> bool {
        for _ in 0..budget {
            if self.engine.next_due().is_none_or(|d| d > t) {
                self.engine.idle_until(t);
                return true;
            }
            self.step();
        }
        false
    }

    /// Runs until something is observed, at most `budget` steps and never past `until`. Answers
    /// the first new event.
    pub fn next_event(&mut self, budget: u64, until: u64) -> Option<u64> {
        let before = self.engine.events().len();
        for _ in 0..budget {
            if self.engine.next_due().is_none_or(|d| d > until) {
                return None;
            }
            self.step()?;
            if let Some(e) = self.engine.events().get(before) {
                return Some(e.id);
            }
        }
        None
    }

    /// Goes back (or forward) to the moment just after event `id`, replaying the same inputs.
    /// The answer is a new branch: inputs after that moment are not in it.
    #[must_use]
    pub fn at_event(&self, id: u64) -> Self {
        self.rebuild(id, u64::MAX)
    }

    /// Goes to a virtual time, replaying the same inputs.
    #[must_use]
    pub fn at_time(&self, t: u64) -> Self {
        let mut run = self.rebuild(u64::MAX, t);
        run.engine.idle_until(t);
        run
    }

    /// Plays the same inputs again until there are `events`, or until everything due by `until`
    /// is done.
    fn rebuild(&self, events: u64, until: u64) -> Self {
        let enough = |e: &Engine| u64::try_from(e.events().len()).unwrap_or(u64::MAX) >= events;
        // The latest checkpoint that isn't already past it, else the start. A checkpoint is taken
        // just before a step, so it holds every input given at its step count; the start holds
        // none.
        let mark = self
            .marks
            .iter()
            .rev()
            .find(|(_, e)| !enough(e) && e.now() <= until);
        let (from, given) = mark.map_or((&self.start, 0), |(s, e)| {
            (e, self.inputs.iter().take_while(|i| i.step <= *s).count())
        });
        let mut run = Self {
            engine: from.clone(),
            start: self.start.clone(),
            marks: self
                .marks
                .iter()
                .take_while(|(s, _)| *s <= from.steps())
                .cloned()
                .collect(),
            inputs: self.inputs.iter().take(given).cloned().collect(),
            seed: self.seed,
        };
        let mut next = given;
        let last = self.engine.steps();
        loop {
            while let Some(i) = self
                .inputs
                .get(next)
                .filter(|i| i.step == run.engine.steps())
            {
                if i.at_ms > until {
                    return run;
                }
                run.engine.idle_until(i.at_ms);
                if enough(&run.engine) {
                    return run;
                }
                let _ = run.give(&i.command);
                next += 1;
            }
            let over = run.engine.next_due().is_none_or(|d| d > until);
            if over || enough(&run.engine) || run.engine.steps() >= last {
                return run;
            }
            if run.step().is_none() {
                return run;
            }
        }
    }

    /// The trace's digest: every event, in order.
    #[must_use]
    pub fn digest(&self) -> String {
        digest(self.engine.events())
    }

    /// Plays a scenario to its end.
    ///
    /// # Errors
    /// [`ScenarioError::Invalid`] when a command is refused.
    pub fn play(s: &Scenario) -> Result<(Self, RunEnd), ScenarioError> {
        let run = Self::new(s.world()?, s.seed()?);
        run.play_on(s)
    }

    /// Plays a scenario's commands over this run.
    ///
    /// # Errors
    /// As [`Self::play`].
    pub fn play_on(mut self, s: &Scenario) -> Result<(Self, RunEnd), ScenarioError> {
        let mut left = s.finish.max_events;
        let mut spend = |run: &mut Self, t: u64| {
            let before = run.engine.steps();
            let done = run.advance_until(t, left);
            left = left.saturating_sub(run.engine.steps() - before);
            done
        };
        for a in &s.actions {
            if !spend(&mut self, a.at_ms) {
                return Ok((self, RunEnd::OutOfEvents));
            }
            self.give(&a.command)
                .map_err(|e| ScenarioError::Invalid(format!("at {} ms: {e}", a.at_ms)))?;
        }
        if s.finish.drain_budget_ms == 0 {
            return Ok((self, RunEnd::Finished));
        }
        let limit = self.engine.now().saturating_add(s.finish.drain_budget_ms);
        let mut healed = !s.finish.heal_after_hook;
        loop {
            if !healed && !self.engine.hooks_waiting() {
                let _ = self.give(&Command::Heal {});
                healed = true;
            }
            if self.engine.quiet() {
                return Ok((self, RunEnd::Settled));
            }
            let Some(due) = self.engine.next_due().filter(|d| *d <= limit) else {
                // The hook never fired: say so at the end of the budget, healed or not.
                self.engine.idle_until(limit);
                return Ok((self, RunEnd::OutOfTime));
            };
            if !spend(&mut self, due) {
                return Ok((self, RunEnd::OutOfEvents));
            }
        }
    }
}

/// A trace's digest.
#[must_use]
pub fn digest(events: &[Event]) -> String {
    let mut d = Digest::default();
    d.add(&ENGINE.to_be_bytes());
    for e in events {
        if let Ok(line) = serde_json::to_vec(e) {
            d.add(&line);
            d.add(b"\n");
        }
    }
    d.hex()
}
