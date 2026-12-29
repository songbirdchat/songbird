//! The scenario language, version 1: a world, a seed, commands at virtual times, and what must
//! be true at the end. One parser for the website, the command line and shared links.

use serde::{Deserialize, Serialize};

use crate::world::World;

/// This language's version.
pub const SCHEMA: u32 = 1;
/// The engine's version: a change that alters any trace bumps it.
pub const ENGINE: u32 = 1;
/// Largest scenario document.
pub const MAX_BYTES: usize = 64 * 1024;
/// Most commands in a scenario.
pub const MAX_ACTIONS: usize = 512;
/// Latest time a command may name (40 virtual days: past the 30-day retention).
pub const MAX_AT_MS: u64 = 40 * 24 * 3_600 * 1_000;
/// Largest event budget.
pub const MAX_EVENTS: u64 = 2_000_000;
/// Largest file.
const MAX_FILE: u64 = 200 * 1_000 * 1_000;
/// Longest name or alias.
const MAX_NAME: usize = 64;

/// What a fault does at its hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// The message at the hook is lost.
    Drop,
    /// It is lost and the device's connection with it.
    DropAndDisconnect,
    /// The device's app is killed there.
    Crash,
    /// It arrives twice.
    Duplicate,
    /// It arrives `delay_ms` later.
    Delay,
    /// The store refuses the write.
    Refuse,
}

/// A named boundary a one-shot fault can be installed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hook {
    /// An `Ack` reached the server and has not been applied to the mailbox.
    BeforeMailboxAckApply,
    /// The store is about to commit a send.
    BeforeStoreCommit,
    /// The send is stored; its `SendResult` has not left.
    BeforeSendReply,
    /// The router is about to tell a session about a stored envelope.
    BeforeRouterNotice,
    /// The app received an envelope and has not saved it.
    BeforeLocalSave,
    /// The app saved it and has not confirmed it to its client.
    AfterLocalSave,
}

impl Hook {
    /// The effects that mean something at this boundary.
    #[must_use]
    pub const fn allows(self, e: Effect) -> bool {
        match self {
            Self::BeforeMailboxAckApply | Self::BeforeSendReply => {
                matches!(e, Effect::Drop | Effect::DropAndDisconnect)
            }
            Self::BeforeStoreCommit => matches!(e, Effect::Refuse),
            Self::BeforeRouterNotice => {
                matches!(e, Effect::Drop | Effect::Duplicate | Effect::Delay)
            }
            // A save can also be slow: the app is busy, and everything behind it waits.
            Self::BeforeLocalSave => matches!(e, Effect::Crash | Effect::Delay),
            Self::AfterLocalSave => matches!(e, Effect::Crash),
        }
    }
}

/// A simulated service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    /// The delivery process: connections and sessions, no durable state.
    Delivery,
    /// The mailbox store, durable.
    Store,
    /// The object store: photos and files.
    Objects,
    /// Wake-ups for apps that are put away.
    Push,
    /// The media relay calls go through.
    Media,
}

/// One thing someone does to the world. The website's controls, scenario files and the workload
/// generator all issue these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// The device loses every route.
    Disconnect {
        /// Device alias.
        device: String,
    },
    /// The route is back; the app reconnects as its platform does.
    Reconnect {
        /// Device alias.
        device: String,
    },
    /// The app is put away: it closes its connection cleanly.
    Suspend {
        /// Device alias.
        device: String,
    },
    /// A computer's app isn't in front any more. It stays connected.
    Background {
        /// Device alias.
        device: String,
    },
    /// The phone lets the app that is put away run for a moment, by itself: it looks at its groups.
    Look {
        /// Device alias.
        device: String,
    },
    /// The app is back in front.
    Resume {
        /// Device alias.
        device: String,
    },
    /// The app is killed: what it had not saved is gone.
    Crash {
        /// Device alias.
        device: String,
    },
    /// The app starts again.
    Start {
        /// Device alias.
        device: String,
    },
    /// The app stops reading its connection (`on`), or reads again.
    Stall {
        /// Device alias.
        device: String,
        /// Stop reading.
        on: bool,
    },
    /// Send a fixture message to a person or a group.
    Send {
        /// Device alias.
        from: String,
        /// Person or group alias.
        to: String,
        /// Which prepared text. The engine never holds the words.
        fixture: String,
        /// The message's alias in this run.
        id: String,
    },
    /// Send a photo or video: the file goes up first, then the message.
    SendFile {
        /// Device alias.
        from: String,
        /// Person or group alias.
        to: String,
        /// Which prepared picture.
        fixture: String,
        /// The message's alias in this run.
        id: String,
        /// Its size.
        bytes: u64,
    },
    /// Alter a file in the object store, as someone with access to it could.
    AlterFile {
        /// The message's alias.
        id: String,
    },
    /// React to a message, or take the reaction back.
    React {
        /// Device alias.
        device: String,
        /// The message's alias.
        id: String,
        /// Which reaction, by name. Empty: none.
        reaction: String,
    },
    /// Change the words of one's own message.
    Edit {
        /// Device alias.
        device: String,
        /// The message's alias.
        id: String,
        /// The new prepared text.
        fixture: String,
    },
    /// Play a voice note.
    Play {
        /// Device alias.
        device: String,
        /// The message's alias.
        id: String,
    },
    /// Link a new device: the person's main device signs a list with it.
    LinkDevice {
        /// The person's main device.
        by: String,
        /// The device still in its box.
        device: String,
    },
    /// Remove a device from its account.
    Revoke {
        /// The person's main device.
        by: String,
        /// The device to remove.
        device: String,
    },
    /// Let one of the group's devices bring a newly linked device of its person into it.
    Invite {
        /// The inviting device.
        by: String,
        /// Group alias.
        group: String,
        /// The person's new device.
        device: String,
    },
    /// How far behind the signed lists the sending service is.
    Directory {
        /// The delay.
        lag_ms: u32,
    },
    /// Call a person or a group.
    Call {
        /// Device alias.
        from: String,
        /// Person or group alias.
        to: String,
        /// With pictures.
        video: bool,
        /// The call's alias in this run.
        id: String,
    },
    /// Answer what rings.
    Answer {
        /// Device alias.
        device: String,
    },
    /// Turn it down, or leave the call.
    HangUp {
        /// Device alias.
        device: String,
    },
    /// Mute, or unmute.
    Mute {
        /// Device alias.
        device: String,
        /// Muted.
        on: bool,
    },
    /// Turn the camera off, or on.
    Camera {
        /// Device alias.
        device: String,
        /// Sending pictures.
        on: bool,
    },
    /// Carry on, on this device, the call another of the person's devices is in.
    SwitchHere {
        /// Device alias.
        device: String,
    },
    /// Open a chat (which reads it).
    Open {
        /// Device alias.
        device: String,
        /// Person or group alias.
        chat: String,
    },
    /// Leave the open chat.
    Close {
        /// Device alias.
        device: String,
    },
    /// Turn a person's read receipts on or off.
    ReadReceipts {
        /// Person alias.
        person: String,
        /// On.
        on: bool,
    },
    /// Remove a member.
    Remove {
        /// The admin's device.
        by: String,
        /// Group alias.
        group: String,
        /// Person alias.
        person: String,
    },
    /// Add a member.
    Add {
        /// The admin's device.
        by: String,
        /// Group alias.
        group: String,
        /// Person alias.
        person: String,
    },
    /// Decide about a message that waits because someone joined since it was written.
    Review {
        /// The author's device.
        device: String,
        /// The message's alias.
        id: String,
        /// Send it to everyone in the group now, or not at all.
        send: bool,
    },
    /// Shape a device's link. On a reliable connection loss shows up as delay, then a reset.
    Link {
        /// Device alias.
        device: String,
        /// One-way latency.
        latency_ms: u32,
        /// Added at random, up to this.
        jitter_ms: u32,
        /// Chance that a packet is lost.
        loss_percent: u8,
        /// How much it carries. Files take their time by it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kbps: Option<u32>,
    },
    /// Install a one-shot fault.
    Arm {
        /// Where.
        hook: Hook,
        /// Only for this device (the recipient's, or the sender's at `before_send_reply`).
        device: String,
        /// Only when it concerns this message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        covers: Option<String>,
        /// How many times.
        times: u32,
        /// What happens.
        effect: Effect,
        /// For [`Effect::Delay`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_ms: Option<u32>,
    },
    /// Stop a service (`up: false`) or start it.
    Service {
        /// Which.
        service: Service,
        /// Running.
        up: bool,
    },
    /// Clear every fault, bring every route, app and service back, and let recovery run. Queues
    /// stay as they are.
    Heal {},
}

/// A command at a virtual time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    /// Virtual milliseconds from the start.
    pub at_ms: u64,
    /// What.
    #[serde(flatten)]
    pub command: Command,
}

/// How a run ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finish {
    /// Once every armed hook has fired and every command has run, heal.
    #[serde(default)]
    pub heal_after_hook: bool,
    /// Devices that stay faulty through the recovery phase: others must still make progress.
    #[serde(default)]
    pub drain_budget_ms: u64,
    /// Events the whole run may take.
    pub max_events: u64,
}

/// What must hold at the end. `visible_copies_on_<device>` and
/// `offers_to_<device>` name a device with `_` for `.`, or a person with one device.
pub type Expect = std::collections::BTreeMap<String, u64>;

/// A scenario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// [`SCHEMA`].
    pub schema: u32,
    /// Its name.
    pub id: String,
    /// The seed, in decimal.
    pub seed: String,
    /// The world's preset.
    pub world: String,
    /// Commands, in time order.
    pub actions: Vec<Action>,
    /// How it ends.
    pub finish: Finish,
    /// What must hold.
    #[serde(default)]
    pub expect: Expect,
}

/// Why a scenario was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScenarioError {
    /// Larger than [`MAX_BYTES`].
    #[error("the scenario is larger than {MAX_BYTES} bytes")]
    TooLarge,
    /// Not this language.
    #[error("the scenario can't be read: {0}")]
    Malformed(String),
    /// Another version.
    #[error("this scenario uses version {0} of the language; this build reads version {SCHEMA}")]
    Version(u32),
    /// A bound or a name.
    #[error("{0}")]
    Invalid(String),
}

fn bad(what: impl Into<String>) -> ScenarioError {
    ScenarioError::Invalid(what.into())
}

impl Scenario {
    /// Reads and checks a scenario. The size is checked before anything is parsed.
    ///
    /// # Errors
    /// [`ScenarioError`].
    pub fn parse(json: &str) -> Result<Self, ScenarioError> {
        #[derive(Deserialize)]
        struct Version {
            schema: u32,
        }
        if json.len() > MAX_BYTES {
            return Err(ScenarioError::TooLarge);
        }
        let malformed = |e: serde_json::Error| ScenarioError::Malformed(e.to_string());
        let v: Version = serde_json::from_str(json).map_err(malformed)?;
        if v.schema != SCHEMA {
            return Err(ScenarioError::Version(v.schema));
        }
        let s: Self = serde_json::from_str(json).map_err(malformed)?;
        s.check()?;
        Ok(s)
    }

    /// The seed.
    ///
    /// # Errors
    /// [`ScenarioError::Invalid`] when it isn't a 64-bit number.
    pub fn seed(&self) -> Result<u64, ScenarioError> {
        self.seed
            .parse()
            .map_err(|_| bad("the seed must be a whole number below 2^64"))
    }

    /// Its world.
    ///
    /// # Errors
    /// [`ScenarioError::Invalid`] for an unknown preset.
    pub fn world(&self) -> Result<World, ScenarioError> {
        World::preset(&self.world).ok_or_else(|| bad(format!("no world `{}`", self.world)))
    }

    fn check(&self) -> Result<(), ScenarioError> {
        self.seed()?;
        let world = self.world()?;
        if self.id.is_empty() || self.id.len() > MAX_NAME {
            return Err(bad("the id must be 1 to 64 characters"));
        }
        if self.actions.len() > MAX_ACTIONS {
            return Err(bad(format!("at most {MAX_ACTIONS} actions")));
        }
        if self.finish.max_events == 0 || self.finish.max_events > MAX_EVENTS {
            return Err(bad(format!("max_events must be 1 to {MAX_EVENTS}")));
        }
        if self.finish.drain_budget_ms > MAX_AT_MS || self.expect.len() > 64 {
            return Err(bad("the finish or expect block is out of bounds"));
        }
        let mut last = 0;
        for a in &self.actions {
            if a.at_ms < last || a.at_ms > MAX_AT_MS {
                return Err(bad(format!(
                    "at_ms {} is out of order or too late",
                    a.at_ms
                )));
            }
            last = a.at_ms;
            a.command.check(&world)?;
        }
        Ok(())
    }
}

impl Command {
    /// Checks its names and bounds against a world.
    ///
    /// # Errors
    /// [`ScenarioError::Invalid`] saying what is wrong.
    pub fn check(&self, w: &World) -> Result<(), ScenarioError> {
        let device = |d: &str| {
            w.device(d)
                .map(|_| ())
                .ok_or_else(|| bad(format!("no device `{d}`")))
        };
        let person = |p: &str| {
            w.who(p)
                .map(|_| ())
                .ok_or_else(|| bad(format!("no person `{p}`")))
        };
        let group = |g: &str| {
            w.group(g)
                .map(|_| ())
                .ok_or_else(|| bad(format!("no group `{g}`")))
        };
        let name = |n: &str| {
            let ok = (1..=MAX_NAME).contains(&n.len())
                && n.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            ok.then_some(())
                .ok_or_else(|| bad("names use lower-case letters, digits and dashes"))
        };
        match self {
            Self::Disconnect { device: d }
            | Self::Reconnect { device: d }
            | Self::Suspend { device: d }
            | Self::Resume { device: d }
            | Self::Background { device: d }
            | Self::Look { device: d }
            | Self::Crash { device: d }
            | Self::Start { device: d }
            | Self::Stall { device: d, .. }
            | Self::Close { device: d }
            | Self::Answer { device: d }
            | Self::HangUp { device: d }
            | Self::Mute { device: d, .. }
            | Self::Camera { device: d, .. }
            | Self::SwitchHere { device: d } => device(d),
            Self::Send {
                from,
                to,
                fixture,
                id,
            } => {
                device(from)?;
                person(to).or_else(|_| group(to))?;
                name(fixture)?;
                name(id)
            }
            Self::Open { device: d, chat } => {
                device(d)?;
                person(chat).or_else(|_| group(chat))
            }
            Self::Review { device: d, id, .. } | Self::Play { device: d, id } => {
                device(d)?;
                name(id)
            }
            Self::SendFile {
                from,
                to,
                fixture,
                id,
                bytes,
            } => {
                if !(1..=MAX_FILE).contains(bytes) {
                    return Err(bad("a file is 1 byte to 200 MB here"));
                }
                device(from)?;
                person(to).or_else(|_| group(to))?;
                name(fixture)?;
                name(id)
            }
            Self::AlterFile { id } => name(id),
            Self::React {
                device: d,
                id,
                reaction,
            } => {
                device(d)?;
                name(id)?;
                if reaction.is_empty() {
                    Ok(())
                } else {
                    name(reaction)
                }
            }
            Self::Edit {
                device: d,
                id,
                fixture,
            } => {
                device(d)?;
                name(id)?;
                name(fixture)
            }
            Self::LinkDevice { by, device: d } | Self::Revoke { by, device: d } => {
                device(by)?;
                device(d)
            }
            Self::Invite {
                by,
                group: g,
                device: d,
            } => {
                device(by)?;
                group(g)?;
                device(d)
            }
            Self::Directory { lag_ms } => (*lag_ms <= 600_000)
                .then_some(())
                .ok_or_else(|| bad("the directory is at most 10 minutes behind")),
            Self::Call { from, to, id, .. } => {
                device(from)?;
                person(to).or_else(|_| group(to))?;
                name(id)
            }
            Self::ReadReceipts { person: p, .. } => person(p),
            Self::Remove {
                by,
                group: g,
                person: p,
            }
            | Self::Add {
                by,
                group: g,
                person: p,
            } => {
                device(by)?;
                group(g)?;
                person(p)
            }
            Self::Link {
                device: d,
                latency_ms,
                jitter_ms,
                loss_percent,
                kbps,
            } => {
                if kbps.is_some_and(|k| !(16..=1_000_000).contains(&k)) {
                    return Err(bad("a link carries 16 to 1,000,000 kbit/s"));
                }
                if *latency_ms > 2_000 || *jitter_ms > 500 || *loss_percent > 100 {
                    return Err(bad(
                        "a link takes latency to 2000 ms, jitter to 500 ms and loss to 100 %",
                    ));
                }
                device(d)
            }
            Self::Arm {
                hook,
                device: d,
                times,
                effect,
                delay_ms,
                ..
            } => {
                if !(1..=64).contains(times) || delay_ms.is_some_and(|m| m > 60_000) {
                    return Err(bad("a fault fires 1 to 64 times and delays at most 60 s"));
                }
                if !hook.allows(*effect) {
                    return Err(bad("that effect means nothing at that hook"));
                }
                device(d)
            }
            Self::Service { .. } | Self::Heal {} => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(actions: &str) -> Result<Scenario, ScenarioError> {
        Scenario::parse(&format!(
            r#"{{"schema":1,"id":"t","seed":"1","world":"two-connected-phones","actions":[{actions}],"finish":{{"max_events":10}}}}"#
        ))
    }

    #[test]
    fn unknown_fields_ops_names_and_bounds_are_refused() {
        assert!(with(r#"{"at_ms":0,"op":"disconnect","device":"lia.phone"}"#).is_ok());
        for no in [
            r#"{"at_ms":0,"op":"disconnect","device":"lia.phone","url":"x"}"#,
            r#"{"at_ms":0,"op":"shell","device":"lia.phone"}"#,
            r#"{"at_ms":0,"op":"disconnect","device":"zoe.phone"}"#,
            r#"{"at_ms":99999999999,"op":"heal"}"#,
            r#"{"at_ms":5,"op":"heal"},{"at_ms":4,"op":"heal"}"#,
            r#"{"at_ms":0,"op":"link","device":"lia.phone","latency_ms":2001,"jitter_ms":0,"loss_percent":0}"#,
            r#"{"at_ms":0,"op":"arm","hook":"before_store_commit","device":"lia.phone","times":1,"effect":"duplicate"}"#,
            r#"{"at_ms":0,"op":"send","from":"mara.phone","to":"lia","fixture":"<b>","id":"m1"}"#,
        ] {
            assert!(with(no).is_err(), "{no}");
        }
    }

    #[test]
    fn size_and_version_are_checked_first() {
        assert_eq!(
            Scenario::parse(&" ".repeat(MAX_BYTES + 1)),
            Err(ScenarioError::TooLarge)
        );
        assert_eq!(
            Scenario::parse(r#"{"schema":2,"later":true}"#),
            Err(ScenarioError::Version(2))
        );
    }
}
