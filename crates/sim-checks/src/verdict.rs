//! From findings and expectations to an outcome.

use songbird_sim_core::scenario::Expect;
use songbird_sim_core::{RunEnd, World};

use crate::history::{History, PROGRESS};
use crate::{Finding, Outcome, Report};

pub(crate) fn judge(world: &World, mut h: History<'_>, end: RunEnd, expect: &Expect) -> Report {
    let mut unknown = Vec::new();
    for (key, want) in expect {
        let Some(got) = measure(world, &h, key) else {
            unknown.push(key.clone());
            continue;
        };
        if got != *want {
            h.findings.push(Finding {
                invariant: format!("expect:{key}"),
                event: None,
                actor: "scenario".into(),
                item: None,
                expected: want.to_string(),
                actual: got.to_string(),
                history: Vec::new(),
            });
        }
    }
    let checks = h.tallies();
    let relevant: u64 = checks
        .iter()
        .filter(|c| c.invariant != PROGRESS)
        .map(|c| c.checked)
        .sum();
    let unfired = h.unfired();
    let (outcome, because) = if !unknown.is_empty() {
        (
            Outcome::Unsupported,
            format!("this checker can't measure {}", unknown.join(", ")),
        )
    } else if let Some(f) = first(&h.findings) {
        let hook = if unfired > 0 {
            format!("; {}", unmet(&h))
        } else {
            String::new()
        };
        (
            Outcome::Failed,
            format!(
                "{}: expected {}, got {}{hook}",
                f.invariant, f.expected, f.actual
            ),
        )
    } else if unfired > 0 {
        (Outcome::Inconclusive, unmet(&h))
    } else if relevant == 0 {
        (
            Outcome::Inconclusive,
            "nothing happened that any check is about".into(),
        )
    } else if end == RunEnd::OutOfEvents {
        (
            Outcome::Inconclusive,
            "the event budget ran out before the run settled".into(),
        )
    } else if end == RunEnd::Finished {
        (
            Outcome::Passed,
            "every check held; recovery was not tested".into(),
        )
    } else {
        (Outcome::Passed, "every check held".into())
    };
    Report {
        outcome,
        because,
        checks,
        counts: h.counts,
        findings: h.findings,
    }
}

/// The finding that happened first; the ones about the end come last.
fn first(findings: &[Finding]) -> Option<&Finding> {
    findings
        .iter()
        .min_by_key(|f| (f.event.is_none(), f.invariant == PROGRESS, f.event))
}

fn unmet(h: &History<'_>) -> String {
    let names: Vec<String> = h.armed.iter().filter_map(|(_, n)| n.clone()).collect();
    format!(
        "{} of {} armed faults fired ({}); one that never fired was never reached: check that its device was connected and its message was on the way",
        h.armed.len().saturating_sub(h.unfired()),
        h.armed.len(),
        names.join(", ")
    )
}

fn measure(world: &World, h: &History<'_>, key: &str) -> Option<u64> {
    let c = &h.counts;
    Some(match key {
        "hook_hits" => c.hook_hits,
        "accepted_logical_sends" => c.accepted,
        "eligible_pending_after_drain" => c.outstanding,
        "waiting_for_absent" => c.waiting_for_absent,
        "saved_not_deleted" => c.saved_not_deleted,
        "offers" => c.offers,
        "gaps" => c.gaps,
        "notices_repeated" => c.notices_repeated,
        "requests" => c.requests,
        "log_entries" => c.entries,
        "rings" => c.rings,
        "files_opened" => c.files_opened,
        "files_refused" => c.files_refused,
        "lists_refused" => c.lists_refused,
        "wake_ups" => c.wake_ups,
        "answered_calls" => c.calls_answered,
        "slots_lost" => c.slots_lost,
        "held_messages" => c.held,
        "waiting_for_admin" => c.waiting_for_admin,
        "gaps_told" => c.gaps_told,
        "repeats_dropped" => c.repeats_dropped,
        "failed_sends" => h.with_status("failed"),
        "read_messages" => h.with_status("read"),
        "delivered_messages" => h.with_status("delivered"),
        "sent_messages" => h.with_status("sent"),
        _ => {
            if let Some(d) = key.strip_prefix("visible_copies_on_") {
                h.copies_on(&device(world, d)?)
            } else {
                let d = key.strip_prefix("messages_on_")?;
                h.messages_on(&device(world, d)?)
            }
        }
    })
}

/// `lia` (a person with one device) or `mara_laptop`.
fn device(world: &World, name: &str) -> Option<String> {
    if let Some(p) = world.people.iter().find(|p| p.alias == name) {
        let [only] = p.devices.as_slice() else {
            return None;
        };
        return world.devices.get(*only).map(|d| d.alias.clone());
    }
    let alias = name.replacen('_', ".", 1);
    world.device(&alias).map(|_| alias)
}

/// The only fields a service's view may hold (`THREAT_MODEL` §1: device ID, `seq`, store time,
/// session cursors, a group's ID, its epoch and its entries' numbers and times, a stored file's
/// length and time, a call's room and how many are in it).
const SERVICE_FIELDS: &[&str] = &[
    "mailboxes",
    "sessions",
    "logs",
    "objects",
    "object",
    "bytes",
    "due",
    "rooms",
    "room",
    "participants",
    "entries",
    "device",
    "envelopes",
    "seq",
    "stored_at",
    "sent",
    "acked",
    "group",
    "epoch",
];

/// Checks a service view's JSON: only listed fields, and only numbers in them, so no name, word
/// or alias can be there.
///
/// # Errors
/// The path of the first field or value that shouldn't be there.
pub fn check_service_view(v: &serde_json::Value) -> Result<(), String> {
    fn walk(v: &serde_json::Value, at: &str) -> Result<(), String> {
        match v {
            serde_json::Value::Object(o) => o.iter().try_for_each(|(k, v)| {
                let at = format!("{at}/{k}");
                if SERVICE_FIELDS.contains(&k.as_str()) {
                    walk(v, &at)
                } else {
                    Err(at)
                }
            }),
            serde_json::Value::Array(a) => a
                .iter()
                .enumerate()
                .try_for_each(|(i, v)| walk(v, &format!("{at}/{i}"))),
            serde_json::Value::Number(_) => Ok(()),
            _ => Err(at.to_owned()),
        }
    }
    walk(v, "")
}
