//! Durations the store and the clients both rely on.

use std::time::Duration;

/// Longest an undelivered envelope is kept (invariant 3).
pub const MAX_ENVELOPE_AGE: Duration = Duration::from_hours(30 * 24);

/// How long an idempotency key is remembered: the client's retry horizon. A send retried
/// later is stored again and the recipient app drops it by the message ID inside the envelope.
pub const IDEMPOTENCY_RETENTION: Duration = Duration::from_hours(6);
