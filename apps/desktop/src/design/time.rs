//! Times as the app writes them (NSH's `store/mod.rs`): the clock, the chat list's "when",
//! a day separator, and how long ago. In the computer's own time zone.

use chrono::{DateTime, Datelike as _, Local, TimeZone as _};

/// Now, in milliseconds since 1970.
#[must_use]
pub fn now_ms() -> u64 {
    u64::try_from(Local::now().timestamp_millis()).unwrap_or(0)
}

fn local(ms: u64) -> DateTime<Local> {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| Local.timestamp_millis_opt(ms).single())
        .unwrap_or_else(Local::now)
}

/// The clock at `ms`: "18:02".
#[must_use]
pub fn clock(ms: u64) -> String {
    local(ms).format("%H:%M").to_string()
}

/// The day `ms` falls on, relative to today (0; yesterday is -1).
#[must_use]
pub fn day_of(ms: u64) -> i64 {
    (local(ms).date_naive() - Local::now().date_naive()).num_days()
}

/// The chat list's time: today's clock, "Yesterday", a weekday within the week, then the day
/// and month ("7 Nov"), with the year when it isn't this one.
#[must_use]
pub fn when_label(ms: u64) -> String {
    let at = local(ms);
    match day_of(ms) {
        0 => clock(ms),
        -1 => "Yesterday".to_owned(),
        d if d > -7 && d < 0 => at.format("%A").to_string(),
        _ if at.year() == Local::now().year() => at.format("%-d %b").to_string(),
        _ => at.format("%-d %b %Y").to_string(),
    }
}

/// A day separator's label: "Today", "Yesterday", then as [`when_label`].
#[must_use]
pub fn day_label(ms: u64) -> String {
    match day_of(ms) {
        0 => "Today".to_owned(),
        _ => when_label(ms),
    }
}

/// A time label in a conversation: the clock, with the day where a new day starts
/// ("Today 09:24", "Yesterday 18:02", "7 Nov 09:24").
#[must_use]
pub fn time_label(ms: u64, day_break: bool) -> String {
    if day_break {
        format!("{} {}", day_label(ms), clock(ms))
    } else {
        clock(ms)
    }
}

/// A full date and time, for details pages: "7 Nov 2026, 18:02".
#[must_use]
pub fn full(ms: u64) -> String {
    local(ms).format("%-d %b %Y, %H:%M").to_string()
}

/// A length of time as a call or a voice message shows it: "0:07", "12:40", "1:02:03".
#[must_use]
pub fn length(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_is_a_clock_and_yesterday_a_word() {
        let now = now_ms();
        assert_eq!(when_label(now).len(), 5);
        assert_eq!(day_label(now), "Today");
        assert_eq!(day_of(now - 24 * 3_600_000), -1);
        assert_eq!(when_label(now - 24 * 3_600_000), "Yesterday");
        assert!(time_label(now, true).starts_with("Today "));
    }

    #[test]
    fn lengths_read_as_clocks() {
        assert_eq!(length(7), "0:07");
        assert_eq!(length(760), "12:40");
        assert_eq!(length(3723), "1:02:03");
    }
}
