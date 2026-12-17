//! The Plus testing floor (D-0346): while the server lifts every account to Plus until a day,
//! nothing offers to sell it. Subscription says so in one quiet line, and from a week before
//! the day a notice over Chats says when it ends, once (until it is dismissed). When the
//! server clears the floor, everything is as it was, by itself.

use std::cell::Cell;
use std::path::PathBuf;

use gpui_kit::{AnyElement, App, div, prelude::*};

use super::catalog::{date_of_day, today};
use crate::core::model::model;
use crate::design::{Icon, Look, Tone, banner, button};

/// How many days before the floor ends the notice shows.
const NOTICE_DAYS: u32 = 7;
/// The file that remembers which end day's notice was dismissed (a day number; nothing else).
const NOTICE_FILE: &str = "plus-testing-notice";

/// The floor's last day, while it holds.
pub fn until(cx: &App) -> Option<u32> {
    model(cx)
        .read(cx)
        .plan
        .testing_until
        .filter(|day| *day >= today())
}

/// The one quiet line Subscription shows in place of buying.
pub fn line(day: u32) -> String {
    format!(
        "Plus is free while Songbird is in testing, until {}.",
        local_date(day)
    )
}

/// How the date reads where this computer is: month first in the US, year first where
/// dates are written so, day first elsewhere.
pub fn local_date(day: u32) -> String {
    date_for(day, &sys_locale::get_locale().unwrap_or_default())
}

/// The order a locale writes dates in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    MonthDayYear,
    YearMonthDay,
    DayMonthYear,
}

fn order_of(locale: &str) -> Order {
    let locale = locale.replace('_', "-");
    let mut parts = locale.split('-');
    let language = parts.next().unwrap_or_default().to_ascii_lowercase();
    let region = parts
        .find(|p| p.len() == 2)
        .unwrap_or_default()
        .to_ascii_uppercase();
    if matches!(region.as_str(), "US" | "PH" | "FM" | "MH" | "PW") {
        Order::MonthDayYear
    } else if matches!(language.as_str(), "zh" | "ja" | "ko" | "hu" | "lt" | "mn") {
        Order::YearMonthDay
    } else {
        Order::DayMonthYear
    }
}

fn date_for(day: u32, locale: &str) -> String {
    // `date_of_day` reads "12 March 2027".
    let written = date_of_day(day);
    let mut parts = written.splitn(3, ' ');
    let (Some(d), Some(month), Some(year)) = (parts.next(), parts.next(), parts.next()) else {
        return written;
    };
    match order_of(locale) {
        Order::MonthDayYear => format!("{month} {d}, {year}"),
        Order::YearMonthDay => format!("{year} {month} {d}"),
        Order::DayMonthYear => written,
    }
}

thread_local! {
    /// The end day whose notice was dismissed, read from its file once.
    static DISMISSED: Cell<Option<Option<u32>>> = const { Cell::new(None) };
}

fn notice_path() -> PathBuf {
    crate::core::config::data_dir().join(NOTICE_FILE)
}

fn dismissed() -> Option<u32> {
    DISMISSED.with(|d| {
        if let Some(day) = d.get() {
            return day;
        }
        let day = std::fs::read_to_string(notice_path())
            .ok()
            .and_then(|s| s.trim().parse().ok());
        d.set(Some(day));
        day
    })
}

fn dismiss(day: u32, cx: &mut App) {
    DISMISSED.with(|d| d.set(Some(Some(day))));
    if let Err(e) = std::fs::write(notice_path(), day.to_string()) {
        log::warn!("Couldn't keep the testing notice dismissed: {e}");
    }
    cx.refresh_windows();
}

/// The notice over Chats in the floor's last week, until it is dismissed.
pub fn notice(l: Look, cx: &App) -> Option<AnyElement> {
    let day = until(cx)?;
    if today() + NOTICE_DAYS < day || dismissed() == Some(day) {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(banner(
                Tone::Info,
                Icon::Clock,
                format!("Free Plus for testers ends on {}.", local_date(day)),
                l,
            ))
            .child(
                button("testing-notice-ok", "OK")
                    .ghost()
                    .small()
                    .on_click(move |_, _, cx| dismiss(day, cx)),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_read_in_the_locales_order() {
        // 20_830 is 13 January 2027.
        let day = 20_831;
        let written = date_of_day(day);
        assert_eq!(date_for(day, "en-GB"), written);
        assert_eq!(date_for(day, "ro_RO"), written);
        assert!(date_for(day, "en-US").ends_with(", 2027"));
        assert!(date_for(day, "ja-JP").starts_with("2027 "));
        assert_eq!(order_of("en"), Order::DayMonthYear);
    }

    #[test]
    fn the_line_names_the_day() {
        assert!(line(20_831).starts_with("Plus is free while Songbird is in testing, until "));
    }
}
