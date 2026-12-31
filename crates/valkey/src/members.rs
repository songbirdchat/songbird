//! Who is up: a sorted set of members, each with the time its entry lapses, on Valkey's clock.

use std::time::Duration;

use redis::RedisResult;

use crate::ValkeyConn;

/// Adds or renews a member, drops lapsed ones, and lists the rest.
const BEAT: &str = "local t = redis.call('time') \
     local now = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000) \
     local added = redis.call('zadd', KEYS[1], string.format('%.0f', now + tonumber(ARGV[2])), ARGV[1]) \
     redis.call('zremrangebyscore', KEYS[1], '-inf', '(' .. string.format('%.0f', now)) \
     return {added, redis.call('zrangebyscore', KEYS[1], string.format('%.0f', now), '+inf')}";

/// Lists the members that have not lapsed.
const LIST: &str = "local t = redis.call('time') \
     local now = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000) \
     return redis.call('zrangebyscore', KEYS[1], string.format('%.0f', now), '+inf')";

/// How a beat found this member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beat {
    /// It was not in the set: its first beat, or its entry lapsed or was lost.
    Added,
    /// Its entry was renewed.
    Renewed,
}

/// Keeps `me` in the set at `key` for `ttl` more, and lists who is in it.
///
/// # Errors
/// Valkey refused or is unreachable.
pub async fn beat(
    conn: &ValkeyConn,
    key: &str,
    me: &str,
    ttl: Duration,
) -> RedisResult<(Beat, Vec<String>)> {
    let cmd = beat_command(key, me, ttl);
    let (added, members): (i64, Vec<String>) = conn.query(&cmd).await?;
    let beat = if added == 1 {
        Beat::Added
    } else {
        Beat::Renewed
    };
    Ok((beat, members))
}

/// Lists who is in the set at `key`, without joining it.
///
/// # Errors
/// Valkey refused or is unreachable.
pub async fn list(conn: &ValkeyConn, key: &str) -> RedisResult<Vec<String>> {
    conn.query(&list_command(key)).await
}

/// Takes `me` out of the set at `key` (a planned stop).
///
/// # Errors
/// Valkey refused or is unreachable; the entry lapses by itself.
pub async fn leave(conn: &ValkeyConn, key: &str, me: &str) -> RedisResult<()> {
    conn.query(redis::cmd("ZREM").arg(key).arg(me)).await
}

/// The same atomic membership update for non-Tokio connection owners.
#[must_use]
pub fn beat_command(key: &str, me: &str, ttl: Duration) -> redis::Cmd {
    let ttl = u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX);
    let mut cmd = redis::cmd("EVAL");
    cmd.arg(BEAT).arg(1).arg(key).arg(me).arg(ttl);
    cmd
}

/// Read active members without registering this sender.
#[must_use]
pub fn list_command(key: &str) -> redis::Cmd {
    let mut cmd = redis::cmd("EVAL");
    cmd.arg(LIST).arg(1).arg(key);
    cmd
}
