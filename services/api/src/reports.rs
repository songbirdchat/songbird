//! Reporting (`docs/PROTOCOL.md` §5.14).
//!
//! `POST /v1/reports`, from a listed device, carries the franking stamp of one message the device
//! received and the sender it decrypted, and the message itself only if the person chose to show
//! it ([`songbird_proto::report`]). The server:
//!
//! 1. spends the reporter's budget (keyed, in `valkey-hot`), before anything else, so reports
//!    cannot be used to probe stamps;
//! 2. checks its own stamp ([`verify`]): a franking key it holds, a time inside the report window,
//!    and a MAC binding the time to the sender and to the reporter's account. So only a recipient
//!    can report a message, and only against the account the server saw send it. A contact's sealed
//!    send and a group's message name nobody: they prove nothing and are refused;
//! 3. counts the report ([`crate::abuse::on_report`]). Without a message that is all: nothing is
//!    queued, and the server never saw a word of it.
//!
//! With a message, before counting, the server also:
//!
//! 4. checks that the commitment opens to the content under the franking key (constant time):
//!    the sender cannot have stamped other words than these;
//! 5. seals a **minimal report** to the moderation key, which the servers never hold: the reason,
//!    the sender, the stamp's time, the content. Nothing names the reporter, and nothing else
//!    about the conversation is sent;
//! 6. queues it under a keyed hash of the stamp's tag (one per message), kept for the retention
//!    period.
//!
//! The content is never decoded here (the server does not link `songbird-content`); moderators
//! decode it with `songbird-admin reports open`, which holds the moderation key.

use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::hmac;
use songbird_accounts::{DeviceRow, Registry, RegistryError};
use songbird_keys::provisioning::Domain;
use songbird_proto::report::{Report, Shown};
use songbird_send::{Frankers, GateKeys};
use songbird_service::telemetry::sharded::ShardedCounter as Counter;
use songbird_types::AccountId;
use songbird_valkey::ValkeyConn;

use crate::abuse::AbuseLimits;
use crate::config::ReportSettings;
use crate::devices::Outcome;

/// The HMAC context of franking commitments (`songbird_content::FRANKING_CONTEXT`; the server
/// does not link that crate, and `tests/e2e` checks the two agree).
pub const FRANKING_CONTEXT: &[u8] = b"songbird.v1/franking\0";
/// The domain reports are sealed under (`songbird_keys::provisioning::seal_with`).
pub const SEAL_DOMAIN: Domain = Domain::Report;
/// How far ahead of the server's clock a stamp may be (clock steps between nodes).
pub const MAX_AHEAD_MS: u64 = 5 * 60 * 1000;

/// Counters (aggregate only).
#[derive(Debug, Clone, Default)]
pub struct ReportMetrics {
    /// Reports verified that showed no message.
    pub proved: Counter,
    /// Reports verified and queued for a moderator, with their message.
    pub queued: Counter,
    /// Reports refused (stamp, commitment, window, malformed).
    pub refused: Counter,
    /// Reports of a message already reported.
    pub duplicates: Counter,
    /// Reports refused by the budget.
    pub throttled: Counter,
}

impl ReportMetrics {
    /// Registers the counters.
    ///
    /// # Errors
    /// A name is refused.
    pub fn register(
        &self,
        m: &mut songbird_service::telemetry::Metrics,
    ) -> Result<(), songbird_service::telemetry::TelemetryError> {
        for (name, help, c) in [
            (
                "api_reports_proved",
                "Reports verified that showed no message",
                &self.proved,
            ),
            (
                "api_reports_queued",
                "Reports verified and queued with their message",
                &self.queued,
            ),
            ("api_reports_refused", "Reports refused", &self.refused),
            (
                "api_reports_duplicate",
                "Reports of a message already reported",
                &self.duplicates,
            ),
            (
                "api_reports_throttled",
                "Reports refused by the budget",
                &self.throttled,
            ),
        ] {
            m.register(name, help, c.clone())?;
        }
        Ok(())
    }
}

/// Why a report was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The stamp names a franking key the server does not hold (or no longer accepts).
    Key,
    /// The stamp is older than the report window, or from the future.
    Expired,
    /// The stamp's MAC does not verify for this sender and this reporter.
    Stamp,
    /// The commitment does not open to the content under the franking key.
    Commitment,
}

impl Refused {
    const fn reason(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Expired => "expired",
            Self::Stamp => "stamp",
            Self::Commitment => "commitment",
        }
    }
}

/// `HMAC-SHA256(franking_key, FRANKING_CONTEXT || content)`.
#[must_use]
pub fn commitment(franking_key: &[u8; 32], content: &[u8]) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, franking_key);
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(FRANKING_CONTEXT);
    ctx.update(content);
    let mut out = [0u8; 32];
    out.copy_from_slice(ctx.sign().as_ref());
    out
}

/// Verifies a report for `reporter` at `now_ms` (pure; known-answer tested): the sender it names
/// sent this reporter a message then, and the message, if shown, is that one.
///
/// # Errors
/// [`Refused`]: the first check that fails, in this order: key, window, stamp, commitment.
pub fn verify(
    frankers: &Frankers,
    r: &Report,
    reporter: &[u8; 16],
    now_ms: u64,
    window_ms: u64,
) -> Result<(), Refused> {
    let f = frankers.by_id(&r.stamp.key_id).ok_or(Refused::Key)?;
    let at = r.stamp.stamped_at_ms;
    if at > now_ms.saturating_add(MAX_AHEAD_MS) || now_ms.saturating_sub(at) > window_ms {
        return Err(Refused::Expired);
    }
    // All zeros is how a stamp says "unknown": never an account to report, or to report as.
    let known = |a: &[u8; 16]| *a != [0; 16];
    if !(known(&r.sender) && known(reporter) && f.verify(&r.stamp, &r.sender, reporter)) {
        return Err(Refused::Stamp);
    }
    if let Some(Shown {
        franking_key,
        content,
        ..
    }) = &r.shown
    {
        verify_slices_are_equal(&commitment(franking_key, content), &r.stamp.commitment)
            .map_err(|_| Refused::Commitment)?;
    }
    Ok(())
}

/// The report endpoint.
#[derive(Debug)]
pub struct Reports {
    frankers: Frankers,
    keys: GateKeys,
    moderation: [u8; 32],
    settings: ReportSettings,
    limits: AbuseLimits,
    metrics: ReportMetrics,
}

impl Reports {
    /// The endpoint, with the franking keys it verifies against, the gate's keys (budgets and
    /// report IDs), the moderation public key reports are sealed to, and when reports limit an
    /// account.
    #[must_use]
    pub fn new(
        frankers: Frankers,
        keys: GateKeys,
        moderation: [u8; 32],
        settings: ReportSettings,
        limits: AbuseLimits,
        metrics: ReportMetrics,
    ) -> Self {
        Self {
            frankers,
            keys,
            moderation,
            settings,
            limits,
            metrics,
        }
    }

    async fn spend(&self, hot: &ValkeyConn, reporter: &[u8; 16]) -> Result<u64, ()> {
        let interval_us = 3_600_000_000 / u64::from(self.settings.per_hour.max(1));
        let tolerance_us = interval_us.saturating_mul(u64::from(self.settings.burst.max(1)));
        hot.query::<i64>(
            redis::cmd("EVAL")
                .arg(crate::messages::GCRA)
                .arg(1)
                .arg(self.keys.record("rp", &[reporter]))
                .arg(interval_us)
                .arg(tolerance_us),
        )
        .await
        .map(|w| u64::try_from(w).unwrap_or(0))
        .map_err(|_| ())
    }

    /// `POST /v1/reports`.
    pub async fn submit(
        &self,
        registry: &Registry,
        hot: &ValkeyConn,
        row: &DeviceRow,
        body: &[u8],
        now_ms: u64,
    ) -> Outcome {
        if row.pending {
            return Outcome::Forbidden("pending");
        }
        let reporter = *row.account.as_bytes();
        match self.spend(hot, &reporter).await {
            Ok(0) => {}
            Ok(wait) => {
                self.metrics.throttled.inc();
                return Outcome::Throttled(wait);
            }
            Err(()) => return Outcome::Unavailable,
        }
        let Ok(report) = Report::decode(body) else {
            self.metrics.refused.inc();
            return Outcome::Malformed("report");
        };
        let window_ms = u64::from(self.settings.window_days) * 86_400_000;
        if let Err(e) = verify(&self.frankers, &report, &reporter, now_ms, window_ms) {
            self.metrics.refused.inc();
            return Outcome::Forbidden(e.reason());
        }
        if let Some(shown) = &report.shown {
            if let Err(outcome) = self.queue(registry, &report, shown, now_ms).await {
                return outcome;
            }
            self.metrics.queued.inc();
        } else {
            self.metrics.proved.inc();
        }
        crate::abuse::on_report(
            registry,
            hot,
            &self.keys,
            &AccountId::from_bytes(reporter),
            &AccountId::from_bytes(report.sender),
            &self.limits,
            songbird_entitlements::today(),
        )
        .await;
        Outcome::Done
    }

    /// Seals the shown message to the moderation key and queues it.
    async fn queue(
        &self,
        registry: &Registry,
        report: &Report,
        shown: &Shown,
        now_ms: u64,
    ) -> Result<(), Outcome> {
        let minimal = serde_json::json!({
            "version": 2,
            "reason": shown.reason.name(),
            "sender": hex::encode(report.sender),
            "stamped_at_ms": report.stamp.stamped_at_ms,
            "reported_at_ms": now_ms,
            "content": hex::encode(&shown.content),
        });
        let plain = serde_json::to_vec(&minimal).map_err(|_| Outcome::Unavailable)?;
        let sealed = songbird_keys::provisioning::seal_with(SEAL_DOMAIN, &self.moderation, &plain)
            .map_err(|_| Outcome::Unavailable)?;
        let id = self.keys.tag("report", &[&report.stamp.tag]);
        match registry
            .queue_report(&id, &sealed, self.settings.retention_days)
            .await
        {
            Ok(()) => Ok(()),
            Err(RegistryError::Duplicate) => {
                self.metrics.duplicates.inc();
                Err(Outcome::Conflict("duplicate"))
            }
            Err(_) => Err(Outcome::Unavailable),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use songbird_proto::report::Reason;
    use songbird_send::Franker;

    use super::*;

    const NOW: u64 = 1_800_000_000_000;
    const DAY: u64 = 86_400_000;

    fn keys() -> (Frankers, Franker) {
        let old = Franker::from_secret(&[1; 32]).unwrap();
        let cur = Franker::from_secret(&[2; 32]).unwrap();
        (
            Frankers {
                current: cur.clone(),
                previous: vec![old],
            },
            cur,
        )
    }

    fn report(
        f: &Franker,
        sender: [u8; 16],
        stamped_sender: [u8; 16],
        recipient: [u8; 16],
    ) -> Report {
        let content = b"the reported words".to_vec();
        let fk = [7; 32];
        Report {
            stamp: f.stamp(
                &commitment(&fk, &content),
                NOW - DAY,
                &stamped_sender,
                &recipient,
            ),
            sender,
            shown: Some(Shown {
                reason: Reason::Harassment,
                franking_key: fk,
                content,
            }),
        }
    }

    fn proof(r: &Report) -> Report {
        Report {
            shown: None,
            ..r.clone()
        }
    }

    #[test]
    fn commitment_known_answer() {
        // The same value as songbird_content's known answer (Python's hmac).
        assert_eq!(
            hex::encode(commitment(&[0x42; 32], b"hello")),
            "13997e62c03ebcbe38fec3dc88e8b002d8f90378f5e174db2563cbef853680f5"
        );
    }

    #[test]
    fn only_its_recipient_reports_a_message_and_only_against_its_sender() {
        let (fs, f) = keys();
        let r = report(&f, [0xA; 16], [0xA; 16], [0xB; 16]);
        let mut other = r.clone();
        other.sender = [0xD; 16];
        // The same with the message shown or not.
        for (r, other) in [(r.clone(), other.clone()), (proof(&r), proof(&other))] {
            assert_eq!(verify(&fs, &r, &[0xB; 16], NOW, 30 * DAY), Ok(()));
            // Anyone else reporting it (a forwarded opening) is refused, and naming another sender.
            let stranger = verify(&fs, &r, &[0xC; 16], NOW, 30 * DAY);
            assert_eq!(stranger, Err(Refused::Stamp));
            let blamed = verify(&fs, &other, &[0xB; 16], NOW, 30 * DAY);
            assert_eq!(blamed, Err(Refused::Stamp));
        }
    }

    #[test]
    fn a_message_whose_sender_the_server_never_knew_proves_nothing() {
        let (fs, f) = keys();
        // A contact's sealed send, a group's message, a group's message with its sender.
        for (from, to) in [
            ([0; 16], [0xB; 16]),
            ([0; 16], [0; 16]),
            ([0xA; 16], [0; 16]),
        ] {
            for sender in [[0xA; 16], [0; 16]] {
                let r = report(&f, sender, from, to);
                for reporter in [[0xB; 16], [0; 16]] {
                    for r in [r.clone(), proof(&r)] {
                        let got = verify(&fs, &r, &reporter, NOW, 30 * DAY);
                        assert_eq!(got, Err(Refused::Stamp));
                    }
                }
            }
        }
    }

    #[test]
    fn tampering_keys_and_windows_are_refused() {
        let (fs, f) = keys();
        let good = report(&f, [0xA; 16], [0xA; 16], [0xB; 16]);
        let check = |r: &Report, now| verify(&fs, r, &[0xB; 16], now, 30 * DAY);
        let mut r = good.clone();
        r.shown.as_mut().unwrap().content[0] ^= 1;
        assert_eq!(check(&r, NOW), Err(Refused::Commitment), "other words");
        let mut r = good.clone();
        r.shown.as_mut().unwrap().franking_key[0] ^= 1;
        assert_eq!(check(&r, NOW), Err(Refused::Commitment), "another key");
        let mut r = good.clone();
        r.stamp.commitment[0] ^= 1;
        assert_eq!(check(&r, NOW), Err(Refused::Stamp), "another commitment");
        assert_eq!(check(&proof(&r), NOW), Err(Refused::Stamp), "unshown too");
        let mut r = good.clone();
        r.stamp.stamped_at_ms += 1;
        assert_eq!(check(&r, NOW), Err(Refused::Stamp), "another time");
        let mut r = good.clone();
        r.stamp.tag[0] ^= 1;
        assert_eq!(check(&r, NOW), Err(Refused::Stamp), "a forged tag");
        let mut r = good.clone();
        r.stamp.key_id = [9; 8];
        assert_eq!(check(&r, NOW), Err(Refused::Key), "an unknown key");
        assert_eq!(
            check(&good, NOW + 30 * DAY),
            Err(Refused::Expired),
            "too old"
        );
        assert_eq!(
            check(&good, NOW - DAY - MAX_AHEAD_MS - 1),
            Err(Refused::Expired),
            "future"
        );
        // A previous key still verifies (rotation).
        let old = Franker::from_secret(&[1; 32]).unwrap();
        let r = report(&old, [0xA; 16], [0xA; 16], [0xB; 16]);
        assert!(verify(&fs, &r, &[0xB; 16], NOW, 30 * DAY).is_ok());
    }
}
