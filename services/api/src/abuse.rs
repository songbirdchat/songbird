//! Metadata-only risk signals and the standing they lead to (PROTOCOL §14.7).
//! Nothing here reads content.
//!
//! Two signals, counted under keyed tags (never an ID) and evaluated when they arrive, by the
//! request that knows the account then:
//!
//! - **Reports:** a verified report of a **direct** message the account sent (franking proves the
//!   reporter received it; one report per message). Group messages are reported to moderators
//!   but never move a standing on their own: a group of brigaders could otherwise do it.
//! - **Blocks after requests:** a block by someone the account sent a message request to in the
//!   last week (the gate marks the pair), weighed against how many requests it sent.
//!
//! Over a threshold ([`AbuseLimits`]) the account is **limited** for some days: a request budget
//! of a couple an hour and no new group invite links. A new signal while limited extends it;
//! quiet, it lifts by itself. Only a moderator suspends.

use serde::Deserialize;
use songbird_accounts::Registry;
use songbird_accounts::standing::Signal;
use songbird_send::GateKeys;
use songbird_types::AccountId;
use songbird_types::config::{Validate, Validator};
use songbird_valkey::ValkeyConn;

/// `[api.abuse]`: when signals limit an account by themselves, and for how long. The defaults are
/// public like the rest of this repository; a deployment sets its own in its private settings.
/// The windows are not settings: they follow how long the signals are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AbuseLimits {
    /// People whose reports of direct messages, in 30 days, limit an account.
    pub reports: u32,
    /// Blocks after requests in 7 days that may limit an account…
    pub blocks: u32,
    /// …when they are at least this share of its requests in those 7 days (percent).
    pub block_share_pct: u32,
    /// Days a limit lasts from its latest signal.
    pub limit_days: u32,
}

impl Default for AbuseLimits {
    fn default() -> Self {
        Self {
            reports: 5,
            blocks: 5,
            block_share_pct: 20,
            limit_days: 7,
        }
    }
}

impl Validate for AbuseLimits {
    fn validate(&self, v: &mut Validator) {
        // At least two: one person can never limit another.
        for (field, n) in [("reports", self.reports), ("blocks", self.blocks)] {
            v.check((2..=1_000).contains(&n), field, "must be in 2..=1000");
        }
        v.check(
            (1..=100).contains(&self.block_share_pct),
            "block_share_pct",
            "must be in 1..=100",
        );
        v.check(
            (1..=30).contains(&self.limit_days),
            "limit_days",
            "must be in 1..=30",
        );
    }
}

/// What a signal led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Under the thresholds.
    Fine,
    /// The account is now limited (until the day given).
    Limited(u32),
}

async fn limit(
    registry: &Registry,
    account: &AccountId,
    reason: &str,
    today: u32,
    days: u32,
) -> Verdict {
    let until = today.saturating_add(days);
    match registry
        .set_standing(account, "limited", Some(until), reason, "auto")
        .await
    {
        Ok(()) => Verdict::Limited(until),
        Err(e) => {
            tracing::warn!(error = %e, "standing not set");
            Verdict::Fine
        }
    }
}

/// A verified report of a direct message `sender` sent, by `reporter`. Each reporter counts
/// once per sender in the window (a keyed pair mark in `valkey-hot`): one person
/// reporting five messages is one signal, so [`AbuseLimits::reports`] counts people.
pub async fn on_report(
    registry: &Registry,
    hot: &ValkeyConn,
    keys: &GateKeys,
    reporter: &AccountId,
    sender: &AccountId,
    limits: &AbuseLimits,
    today: u32,
) -> Verdict {
    let pair = keys.tag("rpr", &[reporter.as_bytes(), sender.as_bytes()]);
    let first = hot
        .query::<Option<String>>(
            redis::cmd("SET")
                .arg(format!("ab:r:{}", hex::encode(pair)))
                .arg(1)
                .arg("NX")
                .arg("EX")
                .arg(31 * 86_400),
        )
        .await;
    match first {
        Ok(Some(_)) => {}
        Ok(None) => return Verdict::Fine,
        Err(e) => {
            tracing::warn!(error = %e, "report pair not marked");
            return Verdict::Fine;
        }
    }
    let tag = keys.tag("rsig", &[sender.as_bytes()]);
    match registry.count_signal(Signal::Report, &tag, today, 30).await {
        Ok(n) if n >= u64::from(limits.reports) => {
            limit(registry, sender, "reports", today, limits.limit_days).await
        }
        Ok(_) => Verdict::Fine,
        Err(e) => {
            tracing::warn!(error = %e, "report signal not counted");
            Verdict::Fine
        }
    }
}

/// A new block of `blocked` by `by`: counted only if `blocked` sent `by` a request in
/// the last week, and only once (the request mark is consumed: blocking, unblocking and
/// blocking again counts nothing more); limited when such blocks are many and a large
/// share of its requests.
pub async fn on_block(
    registry: &Registry,
    hot: &ValkeyConn,
    keys: &GateKeys,
    by: &AccountId,
    blocked: &AccountId,
    limits: &AbuseLimits,
    today: u32,
) -> Verdict {
    let mark = songbird_send::gate::request_mark(keys, blocked, by);
    let marked = hot
        .query::<i64>(redis::cmd("DEL").arg(&mark))
        .await
        .is_ok_and(|n| n > 0);
    if !marked {
        return Verdict::Fine;
    }
    let tag = keys.tag("bsig", &[blocked.as_bytes()]);
    let blocks = match registry.count_signal(Signal::Block, &tag, today, 7).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(error = %e, "block signal not counted");
            return Verdict::Fine;
        }
    };
    if blocks < u64::from(limits.blocks) {
        return Verdict::Fine;
    }
    let mut requests = 0u64;
    for d in today.saturating_sub(6)..=today {
        let n = hot
            .query::<Option<u64>>(
                redis::cmd("GET").arg(songbird_send::gate::request_count(keys, blocked, d)),
            )
            .await
            .ok()
            .flatten()
            .unwrap_or(0);
        requests += n;
    }
    if blocks * 100 >= requests.max(1) * u64::from(limits.block_share_pct) {
        limit(registry, blocked, "blocks", today, limits.limit_days).await
    } else {
        Verdict::Fine
    }
}
