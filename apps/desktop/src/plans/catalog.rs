//! The plain data of plans (NSH's `plans/catalog.rs`): what each plan adds, exactly, its
//! price with the EU payment provider, and the dates a plan is shown with. No GPUI here.

use songbird_session::{Interval, PlanChoice};

/// A plan as the screens name it. The core's level is Free or Plus; a Family is Plus for
/// the people in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    Free,
    Plus,
    Family,
}

/// What a plan is, as its card shows it.
pub struct PlanInfo {
    pub name: &'static str,
    pub tagline: &'static str,
    /// Exactly what it adds, nothing more.
    pub includes: &'static [&'static str],
    /// Its price in euro cents a month and a year (0: free).
    pub monthly_cents: u32,
    pub yearly_cents: u32,
}

const FREE: PlanInfo = PlanInfo {
    name: "Free",
    tagline: "Everything you need to talk privately",
    includes: &[
        "Unlimited messages, calls and groups",
        "Up to 5 linked devices",
        "Files up to 2 GB",
        "Every security and privacy feature",
    ],
    monthly_cents: 0,
    yearly_cents: 0,
};

const PLUS: PlanInfo = PlanInfo {
    name: "Plus",
    tagline: "A little extra, and it keeps Songbird independent",
    includes: &[
        "Up to 10 linked devices",
        "Files up to 4 GB",
        "App icons",
        "Chat themes",
        "Priority support",
    ],
    monthly_cents: 299,
    yearly_cents: 2999,
};

const FAMILY: PlanInfo = PlanInfo {
    name: "Family",
    tagline: "Plus for up to 6 people",
    includes: &[
        "Everything in Plus, for up to 6 people",
        "Each person keeps their own private account",
        "Manage who is in the family",
    ],
    monthly_cents: 499,
    yearly_cents: 4999,
};

impl Plan {
    /// The plan's card.
    #[must_use]
    pub const fn info(self) -> &'static PlanInfo {
        match self {
            Plan::Free => &FREE,
            Plan::Plus => &PLUS,
            Plan::Family => &FAMILY,
        }
    }

    /// The plan's name: "Free", "Plus" or "Family".
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.info().name
    }

    /// The plan as the core's checkout takes it; `None` for Free, which isn't bought.
    #[must_use]
    pub const fn choice(self) -> Option<PlanChoice> {
        match self {
            Plan::Free => None,
            Plan::Plus => Some(PlanChoice::Plus),
            Plan::Family => Some(PlanChoice::Family),
        }
    }

    /// The plan billing names `word` ("plus", "family").
    #[must_use]
    pub fn of_word(word: &str) -> Self {
        if word == "family" {
            Plan::Family
        } else {
            Plan::Plus
        }
    }
}

/// How often a plan is paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Billing {
    Monthly,
    Yearly,
}

impl Billing {
    /// As the core's checkout takes it.
    #[must_use]
    pub const fn interval(self) -> Interval {
        match self {
            Billing::Monthly => Interval::Month,
            Billing::Yearly => Interval::Year,
        }
    }

    /// The interval billing names `word` ("month", "year").
    #[must_use]
    pub fn of_word(word: &str) -> Self {
        if word == "year" {
            Billing::Yearly
        } else {
            Billing::Monthly
        }
    }

    /// "Monthly" or "Yearly".
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Billing::Monthly => "Monthly",
            Billing::Yearly => "Yearly",
        }
    }
}

/// "€2.99" from cents.
#[must_use]
pub fn euros(cents: u32) -> String {
    format!("€{}.{:02}", cents / 100, cents % 100)
}

/// "€2.99 a month" / "€29.99 a year" / "Free".
#[must_use]
pub fn price_label(plan: Plan, billing: Billing) -> String {
    let p = plan.info();
    match (p.monthly_cents, billing) {
        (0, _) => "Free".into(),
        (_, Billing::Monthly) => format!("{} a month", euros(p.monthly_cents)),
        (_, Billing::Yearly) => format!("{} a year", euros(p.yearly_cents)),
    }
}

/// A paid plan's price in one line: "€2.99 a month, or €29.99 a year (save 16%)". The saving
/// is the plain comparison with twelve monthly payments, never a discount made up to hurry
/// anyone.
#[must_use]
pub fn price_line(plan: Plan) -> Option<String> {
    let p = plan.info();
    (p.monthly_cents > 0).then(|| {
        let twelve = p.monthly_cents * 12;
        let save = (twelve.saturating_sub(p.yearly_cents) * 100 + twelve / 2) / twelve;
        let saving = if save > 0 {
            format!(" (save {save}%)")
        } else {
            String::new()
        };
        format!(
            "{} a month, or {} a year{saving}",
            euros(p.monthly_cents),
            euros(p.yearly_cents)
        )
    })
}

/// What never costs anything, whatever the plan.
pub const ALWAYS_FREE: &[&str] = &[
    "End\u{2011}to\u{2011}end encryption for every message and call",
    "Safety numbers and verification",
    "Disappearing messages and app lock",
    "Encrypted backups",
    "Every privacy setting",
];

/// How a subscription paid on a computer is managed.
pub const PROVIDER_MANAGE: &str =
    "Your subscription is managed by our EU payment provider. You can cancel here at any time.";

/// The paid feature a paywall names, in a sentence.
#[must_use]
pub fn paywall_title(feature: &str) -> String {
    format!("{feature} are part of Plus")
}

/// "17 December 2026" for a UTC day number (days since 1 January 1970).
#[must_use]
pub fn date_of_day(day: u32) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    // Howard Hinnant's civil_from_days.
    let z = i64::from(day) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let month = usize::try_from(m - 1)
        .ok()
        .and_then(|i| MONTHS.get(i))
        .unwrap_or(&MONTHS[0]);
    format!("{d} {month} {y}")
}

/// Today as a UTC day number.
#[must_use]
pub fn today() -> u32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    u32::try_from(secs / 86_400).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_read_plainly() {
        assert_eq!(price_label(Plan::Plus, Billing::Monthly), "€2.99 a month");
        assert_eq!(price_label(Plan::Plus, Billing::Yearly), "€29.99 a year");
        assert_eq!(price_label(Plan::Family, Billing::Monthly), "€4.99 a month");
        assert_eq!(price_label(Plan::Family, Billing::Yearly), "€49.99 a year");
        assert_eq!(price_label(Plan::Free, Billing::Yearly), "Free");
        assert_eq!(
            price_line(Plan::Plus).as_deref(),
            Some("€2.99 a month, or €29.99 a year (save 16%)")
        );
        assert!(price_line(Plan::Free).is_none());
    }

    #[test]
    fn plus_lists_exactly_what_it_adds() {
        assert_eq!(Plan::Plus.info().includes.len(), 5);
        assert!(Plan::Plus.info().includes.contains(&"Chat themes"));
        assert!(Plan::Family.info().includes[0].contains("6 people"));
        assert!(
            Plan::Free
                .info()
                .includes
                .contains(&"Up to 5 linked devices")
        );
    }

    #[test]
    fn days_become_dates() {
        assert_eq!(date_of_day(0), "1 January 1970");
        assert_eq!(date_of_day(20_774), "17 November 2026");
        assert_eq!(date_of_day(20_804), "17 December 2026");
    }

    #[test]
    fn billing_words_map_both_ways() {
        assert_eq!(Plan::of_word("family"), Plan::Family);
        assert_eq!(Plan::of_word("plus"), Plan::Plus);
        assert_eq!(Billing::of_word("year"), Billing::Yearly);
        assert_eq!(Billing::of_word("month"), Billing::Monthly);
    }
}
