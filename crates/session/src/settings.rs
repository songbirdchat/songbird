//! Every setting (PROTOCOL §10).
//!
//! - **Synced** settings are records `s/<name>` in the account's record store
//!   ([`crate::records`]), last writer wins on a hybrid logical clock, so they follow the user to
//!   every device. All clients use the same record names and encodings.
//! - **Device-only** settings (app lock, screenshots, Enter sends, the proxy, crash reports…)
//!   stay on this device, as WhatsApp and Signal keep them.
//! - The server-enforced ones (discoverable, groups, requests, inactivity) are the server's; a
//!   copy is kept here to show while offline (`Core::server_settings`).

use serde::{Deserialize, Serialize};

/// Who may see something about this account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Audience {
    /// Everyone.
    Everyone,
    /// The account's contacts.
    Contacts,
    /// Nobody.
    Nobody,
}

/// The app's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeChoice {
    /// Follow the device.
    #[default]
    System,
    /// Light.
    Light,
    /// Dark.
    Dark,
    /// High contrast.
    HighContrast,
}

/// How long messages last before they disappear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Disappear {
    /// 24 hours.
    Day,
    /// 7 days.
    Week,
    /// 4 weeks (the protocol's limit).
    FourWeeks,
}

impl Disappear {
    /// The timer in seconds.
    #[must_use]
    pub fn secs(self) -> u32 {
        match self {
            Self::Day => 86_400,
            Self::Week => 604_800,
            Self::FourWeeks => 2_419_200,
        }
    }

    /// The choice a timer of `secs` is (0: off). Timers set elsewhere snap to the nearest.
    #[must_use]
    pub fn of_secs(secs: u32) -> Option<Self> {
        match secs {
            0 => None,
            1..=86_400 => Some(Self::Day),
            86_401..=604_800 => Some(Self::Week),
            _ => Some(Self::FourWeeks),
        }
    }
}

/// When the app locks again after leaving it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LockAfter {
    /// At once.
    #[default]
    Immediately,
    /// After a minute.
    Minute,
    /// After an hour.
    Hour,
}

/// A broadcast list: its members are named by the account-derived ids the NSH app
/// uses (`ui_id`), the same on every device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Broadcast {
    /// The list.
    pub id: u64,
    /// Its name.
    pub name: String,
    /// Its members.
    pub members: Vec<u64>,
}

/// The ringtones.
pub const RINGTONES: [&str; 6] = [
    "Songbird",
    "Dawn chorus",
    "Robin",
    "Wren",
    "Skylark",
    "Nightingale",
];
/// The message tones.
pub const MESSAGE_TONES: [&str; 5] = ["Chirp", "Tweet", "Flutter", "Pip", "None"];

/// Every setting the person can change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "settings are switches; each is its own row"
)]
pub struct Settings {
    // Privacy
    /// Last seen's audience.
    pub last_seen: Audience,
    /// Online's audience.
    pub online: Audience,
    /// Online follows last seen.
    pub online_same_as_last_seen: bool,
    /// The profile photo's audience.
    pub photo: Audience,
    /// About's audience.
    pub about: Audience,
    /// The status's audience.
    pub status: Audience,
    /// Who may add this account to groups (server-enforced).
    pub groups_add: Audience,
    /// Read receipts, sent and shown.
    pub read_receipts: bool,
    /// "Only send sealed": nothing goes to another account in a way that names this
    /// one to the server; what can't go sealed fails, saying why.
    pub sealed_only: bool,
    /// Typing indicators, sent and shown.
    pub typing_indicators: bool,
    /// The timer new chats start with.
    pub default_timer: Option<Disappear>,
    /// Link previews.
    pub link_previews: bool,
    /// Security notices (new devices, a changed safety number) shown.
    pub security_notifications: bool,
    // Server-enforced (a copy to show; the server is the truth)
    /// Found by username lookups.
    pub discoverable: bool,
    /// Message requests from everyone (else nobody).
    pub message_requests: bool,
    /// Months unused before the account is deleted: 6, 12 or 24.
    pub inactivity_months: u8,
    // Notifications
    /// Direct messages notify.
    pub notify_messages: bool,
    /// Group messages notify.
    pub notify_groups: bool,
    /// Calls ring.
    pub notify_calls: bool,
    /// Reactions in direct chats notify.
    pub reactions_messages: bool,
    /// Reactions in groups notify.
    pub reactions_groups: bool,
    /// Notifications make a sound.
    pub notify_sound: bool,
    /// Notifications say "New message" only.
    pub hide_notification_content: bool,
    /// Bundled ringtone or local call sound handle.
    pub ringtone: String,
    /// Bundled message tone or local alert handle.
    pub message_tone: String,
    /// Group and announcement default. Empty inherits the message tone.
    pub group_tone: String,
    // Chats and appearance
    /// The theme.
    pub theme: ThemeChoice,
    /// The app icon (0 is the main one).
    pub app_icon: u8,
    /// Accent swatch. Zero follows the platform palette.
    pub app_tint: u8,
    /// The chat wallpaper (0: default; 1–8 the avatar hues).
    pub chat_wallpaper: u8,
    /// Animations.
    pub animations: bool,
    /// The six quick reactions.
    pub default_reactions: Vec<String>,
    /// Archived chats stay archived when a message arrives.
    pub keep_archived: bool,
    /// Nudges allowed.
    pub nudges: bool,
    /// Sound stickers play by themselves.
    pub sound_stickers_autoplay: bool,
    /// The person's chat lists, in their order.
    pub lists: Vec<String>,
    /// The profile's links.
    pub links: Vec<String>,
    /// Broadcast lists.
    pub broadcasts: Vec<Broadcast>,
    // Storage and data: (Wi-Fi, mobile or metered)
    /// Photos download by themselves.
    pub auto_photos: (bool, bool),
    /// Voice notes and audio download by themselves.
    pub auto_audio: (bool, bool),
    /// Videos download by themselves.
    pub auto_video: (bool, bool),
    /// Documents download by themselves.
    pub auto_docs: (bool, bool),
    /// Photos are sent at full size.
    pub hd_uploads: bool,
    // This device only
    /// The app passcode is on.
    pub app_lock: bool,
    /// When the app locks again.
    pub app_lock_after: LockAfter,
    /// The app lock opens with a biometric too.
    pub app_lock_biometrics: bool,
    /// Screenshots are blocked.
    pub block_screenshots: bool,
    /// The app switcher shows a blank card.
    pub hide_in_switcher: bool,
    /// Enter sends.
    pub enter_sends: bool,
    /// Received media is saved to the photo library.
    pub save_to_photos: bool,
    /// Calls use less data.
    pub low_data_calls: bool,
    /// The proxy link, if one is used.
    pub proxy: Option<String>,
    /// Crash reports are sent (off by default).
    pub crash_reports: bool,
    /// The app opens at login (desktop).
    pub launch_at_login: bool,
}

impl Default for Settings {
    /// A new account's settings: the NSH app's defaults.
    fn default() -> Self {
        Self {
            last_seen: Audience::Contacts,
            online: Audience::Contacts,
            online_same_as_last_seen: false,
            photo: Audience::Contacts,
            about: Audience::Contacts,
            status: Audience::Contacts,
            groups_add: Audience::Contacts,
            read_receipts: true,
            sealed_only: false,
            typing_indicators: true,
            default_timer: None,
            link_previews: true,
            security_notifications: true,
            discoverable: true,
            message_requests: true,
            inactivity_months: 12,
            notify_messages: true,
            notify_groups: true,
            notify_calls: true,
            reactions_messages: true,
            reactions_groups: false,
            notify_sound: true,
            hide_notification_content: false,
            ringtone: RINGTONES[0].to_owned(),
            message_tone: MESSAGE_TONES[0].to_owned(),
            group_tone: String::new(),
            theme: ThemeChoice::System,
            app_icon: 0,
            app_tint: 0,
            chat_wallpaper: 0,
            animations: true,
            default_reactions: ["👍", "❤️", "😂", "😮", "😢", "🙏"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            keep_archived: true,
            nudges: true,
            sound_stickers_autoplay: false,
            lists: vec!["Family".into(), "Work".into(), "Friends".into()],
            links: Vec::new(),
            broadcasts: Vec::new(),
            auto_photos: (true, true),
            auto_audio: (true, true),
            auto_video: (true, false),
            auto_docs: (true, false),
            hd_uploads: false,
            app_lock: false,
            app_lock_after: LockAfter::Immediately,
            app_lock_biometrics: false,
            block_screenshots: false,
            hide_in_switcher: true,
            enter_sends: true,
            save_to_photos: false,
            low_data_calls: false,
            proxy: None,
            crash_reports: false,
            launch_at_login: false,
        }
    }
}

// ---------------------------------------------------------------------- the codec

fn b(v: bool) -> String {
    if v { "1" } else { "0" }.into()
}

fn pb(v: &str) -> Option<bool> {
    match v {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

fn audience(a: Audience) -> String {
    match a {
        Audience::Everyone => "everyone",
        Audience::Contacts => "contacts",
        Audience::Nobody => "nobody",
    }
    .into()
}

fn p_audience(v: &str) -> Option<Audience> {
    match v {
        "everyone" => Some(Audience::Everyone),
        "contacts" => Some(Audience::Contacts),
        "nobody" => Some(Audience::Nobody),
        _ => None,
    }
}

fn theme(t: ThemeChoice) -> String {
    match t {
        ThemeChoice::System => "system",
        ThemeChoice::Light => "light",
        ThemeChoice::Dark => "dark",
        ThemeChoice::HighContrast => "contrast",
    }
    .into()
}

fn p_theme(v: &str) -> Option<ThemeChoice> {
    match v {
        "system" => Some(ThemeChoice::System),
        "light" => Some(ThemeChoice::Light),
        "dark" => Some(ThemeChoice::Dark),
        "contrast" => Some(ThemeChoice::HighContrast),
        _ => None,
    }
}

fn timer(t: Option<Disappear>) -> String {
    match t {
        None => "off",
        Some(Disappear::Day) => "day",
        Some(Disappear::Week) => "week",
        Some(Disappear::FourWeeks) => "four_weeks",
    }
    .into()
}

#[allow(
    clippy::option_option,
    reason = "unknown (None) versus off (Some(None))"
)]
fn p_timer(v: &str) -> Option<Option<Disappear>> {
    match v {
        "off" => Some(None),
        "day" => Some(Some(Disappear::Day)),
        "week" => Some(Some(Disappear::Week)),
        // "quarter" (90 days) was offered before the protocol's 4-week limit was honoured.
        "four_weeks" | "quarter" => Some(Some(Disappear::FourWeeks)),
        _ => None,
    }
}

fn pair(p: (bool, bool)) -> String {
    format!("{}{}", b(p.0), b(p.1))
}

fn p_pair(v: &str) -> Option<(bool, bool)> {
    let mut c = v.chars();
    let (x, y) = (c.next()?, c.next()?);
    c.next().is_none().then_some(())?;
    Some((pb(&x.to_string())?, pb(&y.to_string())?))
}

fn list(v: &[String]) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn p_list(v: &str) -> Option<Vec<String>> {
    serde_json::from_str(v).ok()
}

fn p_sound(all: &[&str], v: &str) -> Option<String> {
    (all.contains(&v) || crate::sounds::valid_id(v, all == RINGTONES)).then(|| v.to_owned())
}

fn lock(l: LockAfter) -> String {
    match l {
        LockAfter::Immediately => "now",
        LockAfter::Minute => "minute",
        LockAfter::Hour => "hour",
    }
    .into()
}

fn p_lock(v: &str) -> Option<LockAfter> {
    match v {
        "now" => Some(LockAfter::Immediately),
        "minute" => Some(LockAfter::Minute),
        "hour" => Some(LockAfter::Hour),
        _ => None,
    }
}

fn broadcasts(v: &[Broadcast]) -> String {
    serde_json::Value::Array(
        v.iter()
            .map(|b| serde_json::json!({ "id": b.id, "name": b.name, "members": b.members }))
            .collect(),
    )
    .to_string()
}

fn p_broadcasts(v: &str) -> Option<Vec<Broadcast>> {
    let all: Vec<serde_json::Value> = serde_json::from_str(v).ok()?;
    all.into_iter()
        .map(|b| {
            Some(Broadcast {
                id: b.get("id").and_then(serde_json::Value::as_u64)?,
                name: b
                    .get("name")
                    .and_then(serde_json::Value::as_str)?
                    .to_owned(),
                members: b
                    .get("members")
                    .and_then(serde_json::Value::as_array)?
                    .iter()
                    .map(serde_json::Value::as_u64)
                    .collect::<Option<Vec<_>>>()?,
            })
        })
        .collect()
}

type Get = fn(&Settings) -> String;
type Set = fn(&mut Settings, &str) -> Option<()>;

macro_rules! flag {
    ($key:literal, $f:ident) => {
        (
            $key,
            |s: &Settings| b(s.$f),
            |s: &mut Settings, v: &str| {
                s.$f = pb(v)?;
                Some(())
            },
        )
    };
}

macro_rules! field {
    ($key:literal, $f:ident, $enc:expr, $dec:expr) => {
        (
            $key,
            |s: &Settings| $enc(s.$f.clone()),
            |s: &mut Settings, v: &str| {
                s.$f = $dec(v)?;
                Some(())
            },
        )
    };
}

/// Every synced setting: its record key (PROTOCOL §10.2) and its codec. The NSH app's table.
pub(crate) const SYNCED: &[(&str, Get, Set)] = &[
    field!("s/last_seen", last_seen, audience, p_audience),
    field!("s/online", online, audience, p_audience),
    flag!("s/online_same", online_same_as_last_seen),
    field!("s/photo", photo, audience, p_audience),
    field!("s/about", about, audience, p_audience),
    field!("s/status", status, audience, p_audience),
    field!("s/groups_add", groups_add, audience, p_audience),
    flag!("s/read_receipts", read_receipts),
    flag!("s/sealed_only", sealed_only),
    flag!("s/typing", typing_indicators),
    field!("s/default_timer", default_timer, timer, p_timer),
    flag!("s/link_previews", link_previews),
    flag!("s/security_notices", security_notifications),
    flag!("s/notify_messages", notify_messages),
    flag!("s/notify_groups", notify_groups),
    flag!("s/notify_calls", notify_calls),
    flag!("s/reactions_messages", reactions_messages),
    flag!("s/reactions_groups", reactions_groups),
    flag!("s/notify_sound", notify_sound),
    flag!("s/hide_content", hide_notification_content),
    field!("s/ringtone", ringtone, |v: String| v, |v| p_sound(
        &RINGTONES, v
    )),
    field!("s/message_tone", message_tone, |v: String| v, |v| p_sound(
        &MESSAGE_TONES,
        v
    )),
    field!(
        "s/group_tone",
        group_tone,
        |v: String| v,
        |v: &str| if v.is_empty() {
            Some(String::new())
        } else {
            p_sound(&MESSAGE_TONES, v)
        }
    ),
    field!("s/theme", theme, theme, p_theme),
    field!("s/app_tint", app_tint, |v: u8| v.to_string(), |v: &str| v
        .parse::<u8>()
        .ok()
        .filter(|n| *n <= 20)),
    field!("s/app_icon", app_icon, |v: u8| v.to_string(), |v: &str| v
        .parse()
        .ok()),
    field!(
        "s/wallpaper",
        chat_wallpaper,
        |v: u8| v.to_string(),
        |v: &str| v.parse().ok()
    ),
    flag!("s/animations", animations),
    field!(
        "s/default_reactions",
        default_reactions,
        |v: Vec<String>| list(&v),
        p_list
    ),
    flag!("s/keep_archived", keep_archived),
    flag!("s/nudges", nudges),
    flag!("s/sound_stickers", sound_stickers_autoplay),
    field!("s/auto_photos", auto_photos, pair, p_pair),
    field!("s/auto_audio", auto_audio, pair, p_pair),
    field!("s/auto_video", auto_video, pair, p_pair),
    field!("s/auto_docs", auto_docs, pair, p_pair),
    flag!("s/hd_uploads", hd_uploads),
    field!("s/lists", lists, |v: Vec<String>| list(&v), p_list),
    field!("s/links", links, |v: Vec<String>| list(&v), p_list),
    field!(
        "s/broadcasts",
        broadcasts,
        |v: Vec<Broadcast>| broadcasts(&v),
        p_broadcasts
    ),
];

/// Every device-only setting: kept in this device's store, never a record.
pub(crate) const DEVICE: &[(&str, Get, Set)] = &[
    flag!("app_lock", app_lock),
    field!("app_lock_after", app_lock_after, lock, p_lock),
    flag!("app_lock_biometrics", app_lock_biometrics),
    flag!("block_screenshots", block_screenshots),
    flag!("hide_in_switcher", hide_in_switcher),
    flag!("enter_sends", enter_sends),
    flag!("save_to_photos", save_to_photos),
    flag!("low_data_calls", low_data_calls),
    field!(
        "proxy",
        proxy,
        |v: Option<String>| v.unwrap_or_default(),
        |v: &str| Some((!v.is_empty()).then(|| v.to_owned()))
    ),
    flag!("crash_reports", crash_reports),
    flag!("launch_at_login", launch_at_login),
    // The server's settings, kept to show while offline.
    flag!("discoverable", discoverable),
    flag!("message_requests", message_requests),
    field!(
        "inactivity",
        inactivity_months,
        |v: u8| v.to_string(),
        |v: &str| v.parse().ok()
    ),
];

impl Settings {
    /// The synced settings as records.
    #[must_use]
    pub(crate) fn synced(&self) -> Vec<(&'static str, String)> {
        SYNCED.iter().map(|(k, get, _)| (*k, get(self))).collect()
    }

    /// The device-only settings as `(name, value)`.
    #[must_use]
    pub(crate) fn device(&self) -> Vec<(&'static str, String)> {
        DEVICE.iter().map(|(k, get, _)| (*k, get(self))).collect()
    }

    /// Applies records or device values; unknown keys and bad values are left alone (a newer
    /// app's settings, or a damaged record).
    pub(crate) fn apply<'a>(&mut self, entries: impl IntoIterator<Item = (&'a str, &'a str)>) {
        for (k, v) in entries {
            if let Some((_, _, set)) = SYNCED.iter().chain(DEVICE).find(|(key, _, _)| *key == k) {
                let _ = set(self, v);
            }
        }
    }

    /// Checks what the person set.
    ///
    /// # Errors
    /// What isn't allowed, in words.
    pub fn validate(&self) -> Result<(), &'static str> {
        if p_sound(&RINGTONES, &self.ringtone).is_none() {
            return Err("that ringtone isn't one of Songbird's");
        }
        if !self.group_tone.is_empty() && p_sound(&MESSAGE_TONES, &self.group_tone).is_none() {
            return Err("unknown group tone");
        }
        if p_sound(&MESSAGE_TONES, &self.message_tone).is_none() {
            return Err("that message tone isn't one of Songbird's");
        }
        if self.default_reactions.len() != 6
            || self
                .default_reactions
                .iter()
                .any(|r| r.is_empty() || r.len() > 32)
        {
            return Err("there are six quick reactions");
        }
        if self.chat_wallpaper > 8 {
            return Err("there are nine wallpapers");
        }
        if self.app_tint > 20 || self.app_icon >= 15 {
            return Err("unknown app colour or icon");
        }
        if !matches!(self.inactivity_months, 6 | 12 | 24) {
            return Err("the account is deleted after 6, 12 or 24 months away");
        }
        let mut seen = std::collections::HashSet::new();
        for l in &self.lists {
            let name = l.trim();
            if name.is_empty() || name.chars().count() > crate::chats::MAX_LIST_CHARS {
                return Err("a list's name is 1 to 24 characters");
            }
            if !seen.insert(name.to_lowercase()) {
                return Err("two lists can't have the same name");
            }
        }
        for link in &self.links {
            if !valid_link(link) {
                return Err("a link needs a dot, no spaces and more than 3 characters");
            }
        }
        for b in &self.broadcasts {
            if b.name.trim().is_empty() || b.members.len() < 2 {
                return Err("a broadcast list has a name and at least 2 people");
            }
        }
        Ok(())
    }
}

/// A profile link as accepts it: a dot, no spaces, more than 3 characters.
#[must_use]
pub fn valid_link(link: &str) -> bool {
    let l = link.trim();
    l.chars().count() > 3 && l.contains('.') && !l.contains(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_synced_and_device_setting_round_trips() {
        let mut s = Settings {
            theme: ThemeChoice::HighContrast,
            last_seen: Audience::Nobody,
            default_timer: Some(Disappear::Week),
            auto_video: (false, true),
            default_reactions: vec!["🔥".into(); 6],
            typing_indicators: false,
            proxy: Some("songbird://proxy#p.example".into()),
            app_lock: true,
            ringtone: RINGTONES[2].into(),
            group_tone: "Pip".into(),
            lists: vec!["Close friends".into()],
            app_lock_after: LockAfter::Hour,
            app_icon: 14,
            app_tint: 20,
            ..Settings::default()
        };
        s.broadcasts = vec![Broadcast {
            id: 7,
            name: "News".into(),
            members: vec![1 << 63, 3],
        }];
        let records: Vec<(String, String)> = s
            .synced()
            .into_iter()
            .chain(s.device())
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        let mut back = Settings::default();
        back.apply(records.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        assert_eq!(back, s);
    }

    #[test]
    fn bad_values_and_unknown_keys_change_nothing() {
        let mut s = Settings::default();
        s.apply([
            ("s/theme", "purple"),
            ("s/auto_photos", "1"),
            ("s/future", "x"),
            ("s/ringtone", "Kazoo"),
        ]);
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn the_nsh_apps_encodings_are_kept() {
        let s = Settings::default();
        let synced: std::collections::HashMap<_, _> = s.synced().into_iter().collect();
        assert_eq!(synced["s/theme"], "system");
        assert_eq!(synced["s/auto_video"], "10");
        assert_eq!(synced["s/default_timer"], "off");
        assert_eq!(synced["s/lists"], r#"["Family","Work","Friends"]"#);
        for (k, _, _) in DEVICE {
            assert!(!k.starts_with("s/"), "{k}");
        }
    }

    #[test]
    fn what_the_screens_refuse_is_refused() {
        assert_eq!(Settings::default().validate(), Ok(()));
        let dup = Settings {
            lists: vec!["Work".into(), "work".into()],
            ..Settings::default()
        };
        assert!(dup.validate().is_err());
        let link = Settings {
            links: vec!["a b.c".into()],
            ..Settings::default()
        };
        assert!(link.validate().is_err());
        assert!(valid_link("songbird.chat"));
        assert!(!valid_link("a.b"));
    }

    #[test]
    fn timers_snap_to_a_choice() {
        assert_eq!(Disappear::of_secs(0), None);
        assert_eq!(Disappear::of_secs(3_600), Some(Disappear::Day));
        assert_eq!(Disappear::of_secs(604_800), Some(Disappear::Week));
        assert_eq!(Disappear::of_secs(7_776_000), Some(Disappear::FourWeeks));
        assert_eq!(Disappear::Week.secs(), 604_800);
    }
}
