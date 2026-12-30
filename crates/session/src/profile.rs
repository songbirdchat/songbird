//! Encrypted profiles and audience selection (PROTOCOL §4.8 and §10.4).
//! The client seals its profile locally and opens contacts' profiles with their shared keys.
//!
//! - What is uploaded follows the audiences: about and the status go only when their audience
//!   isn't Nobody; narrowing one to Nobody rotates the profile key, so a contact who had the old
//!   one can't read what comes next.
//! - An upload whose version another device took (409) reads the server's version and goes
//!   once more above it.
//! - Contacts are told after each upload (a silent `ProfileChanged`), so they fetch it now.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use songbird_content::profile::{self as content, ProfilePlain};

use crate::actor::Core as Messenger;
use crate::core::{Core, CoreError};
use crate::kv;
use crate::net::CoreNet;
use crate::settings::{Audience, Settings};
use crate::wire;

/// A status line ("In a meeting", until 3 pm).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StatusLine {
    /// Its text, at most 60 characters.
    pub text: String,
    /// Its emoji.
    pub emoji: String,
    /// When it clears (ms since the epoch; 0: never).
    pub expires_ms: u64,
}

impl StatusLine {
    fn validate(&self, audience: Audience, now: u64) -> Result<(), CoreError> {
        if audience == Audience::Everyone {
            return Err(CoreError::Invalid("choose contacts or nobody"));
        }
        if self.text.trim().is_empty() || self.text.chars().count() > MAX_STATUS_CHARS {
            return Err(CoreError::Invalid("enter a status up to 60 characters"));
        }
        if self.text.len() > content::MAX_STATUS || self.emoji.len() > content::MAX_EMOJI {
            return Err(CoreError::Invalid("shorten the text or emoji"));
        }
        if self.expires_ms != 0 && (self.expires_ms <= now || self.expires_ms > 253_402_300_799_999)
        {
            return Err(CoreError::Invalid("choose a future date and time"));
        }
        Ok(())
    }

    /// Whether it shows at `now_ms`.
    #[must_use]
    pub fn live_at(&self, now_ms: u64) -> bool {
        !self.text.trim().is_empty() && (self.expires_ms == 0 || self.expires_ms > now_ms)
    }
}

/// This account's profile.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MyProfile {
    /// The name shown to contacts.
    pub name: String,
    /// About.
    pub about: String,
    /// The status line, if set.
    pub status: Option<StatusLine>,
    /// The username, once claimed.
    pub username: Option<String>,
    /// The profile photo: its object and key, once uploaded.
    #[serde(default)]
    pub avatar: Option<([u8; 32], [u8; 32])>,
}

/// What this device knows about another account: their profile's name, the username typed to
/// reach them, about and status.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Known {
    /// The latest authenticated version kept. A slow fetch must not restore a cleared status.
    #[serde(default)]
    pub version: u64,
    /// Their profile's name.
    #[serde(default)]
    pub name: String,
    /// The username typed to reach them.
    #[serde(default)]
    pub username: String,
    /// Their about.
    #[serde(default)]
    pub about: String,
    /// Their status.
    #[serde(default)]
    pub status: Option<StatusLine>,
    /// Their photo's object and key.
    #[serde(default)]
    pub avatar: Option<(Vec<u8>, Vec<u8>)>,
    /// The name the user saved for them: it comes before their own.
    #[serde(skip)]
    pub saved: String,
    /// Which profile key opened the profile kept (its digest's first bytes): another key since
    /// means there is another profile to fetch.
    #[serde(default)]
    pub(crate) opened_with: Option<[u8; 8]>,
    /// The version they said they have, until it or a later one is kept.
    #[serde(default)]
    pub(crate) told: Option<u64>,
}

impl Known {
    /// The name to show for them: the one the user saved, else their profile's, else their
    /// username; `None` when this device has none of these.
    #[must_use]
    pub fn shown(&self) -> Option<&str> {
        [&self.saved, &self.name, &self.username]
            .into_iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
    }
}

/// Shown for someone with no name on this device. Never part of their account ID: it says
/// nothing to the person reading it, and a lock screen isn't the place for it.
pub const NO_NAME: &str = "Songbird user";

/// Everyone this device knows, by account (hex).
pub(crate) type Names = HashMap<String, Known>;

/// The name to show for `account` ([`Known::shown`]), else [`NO_NAME`].
#[must_use]
pub(crate) fn display_name(names: &Names, account: &[u8; 16]) -> String {
    names
        .get(&wire::hex(account))
        .and_then(Known::shown)
        .unwrap_or(NO_NAME)
        .to_owned()
}

/// The first word of a name ("Elena Rădulescu" → "Elena"); [`NO_NAME`] stays whole, or everyone
/// without a name would be "Songbird".
#[must_use]
pub fn first_word(name: &str) -> &str {
    if name == NO_NAME {
        return name;
    }
    name.split_whitespace().next().unwrap_or(name)
}

/// Everyone this device knows, with the names the user saved: what every screen and notice
/// reads names from.
pub(crate) fn people(m: &Messenger) -> Names {
    let mut names: Names = kv::get_or_default(&m.store, kv::key::NAMES);
    let saved: HashMap<String, String> = kv::get_or_default(&m.store, kv::key::SAVED_NAMES);
    if !saved.is_empty() {
        for known in names.values_mut().filter(|k| !k.username.is_empty()) {
            if let Some(name) = saved.get(&known.username.to_lowercase()) {
                known.saved.clone_from(name);
            }
        }
    }
    names
}

/// Whether this device has a name for `account`.
pub(crate) fn is_named(m: &Messenger, account: &[u8; 16]) -> bool {
    people(m)
        .get(&wire::hex(account))
        .is_some_and(|k| k.shown().is_some())
}

/// The first bytes of a profile key's digest.
fn mark(key: &[u8; 32]) -> [u8; 8] {
    let mut out = [0; 8];
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, key);
    for (to, from) in out.iter_mut().zip(digest.as_ref()) {
        *to = *from;
    }
    out
}

/// The accounts whose key this device holds and whose profile it still has to fetch: none was
/// opened, another key came since, or they said there is a newer one.
pub(crate) fn owed(m: &Messenger) -> Vec<[u8; 16]> {
    let names: Names = kv::get_or_default(&m.store, kv::key::NAMES);
    let keys = m.store.profile_keys().unwrap_or_default();
    keys.into_iter()
        .filter(|(account, key)| {
            names.get(&wire::hex(account)).is_none_or(|k| {
                k.told.is_some()
                    || match k.opened_with {
                        Some(with) => with != mark(key),
                        // A name that came with a backup or the phone's history.
                        None => k.name.trim().is_empty(),
                    }
            })
        })
        .filter(|(account, _)| !m.store.is_blocked(account).unwrap_or(true))
        .map(|(account, _)| account)
        .collect()
}

/// Remembers that `account` said their profile is at `version` (0: they didn't say which).
pub(crate) fn told(m: &Messenger, account: &[u8; 16], version: u64) {
    let mut names: Names = kv::get_or_default(&m.store, kv::key::NAMES);
    // Nothing kept yet: the lookup is owed without a note.
    let Some(entry) = names.get_mut(&wire::hex(account)) else {
        return;
    };
    if version != 0 && version <= entry.version {
        return;
    }
    entry.told = Some(entry.told.unwrap_or_default().max(version));
    if let Err(e) = kv::put(&m.store, kv::key::NAMES, &names) {
        log::warn!("a contact's profile notice wasn't kept: {e}");
    }
}

/// Remembers the username typed to reach `account`.
pub(crate) fn remember_username(m: &Messenger, account: &[u8; 16], username: &str) {
    let mut names: Names = kv::get_or_default(&m.store, kv::key::NAMES);
    let entry = names.entry(wire::hex(account)).or_default();
    if entry.username == username {
        return;
    }
    username.clone_into(&mut entry.username);
    if let Err(e) = kv::put(&m.store, kv::key::NAMES, &names) {
        log::warn!("a contact's name wasn't kept: {e}");
    }
}

/// `s` cut to at most `max` bytes, on a character boundary.
fn clip(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.get(..end).unwrap_or_default().to_owned()
}

/// What the profile blob holds for `me` under `settings`: about and the status only when their
/// audience allows, the photo when the photo's does.
#[must_use]
pub(crate) fn plain(me: &MyProfile, settings: &Settings) -> ProfilePlain {
    let status = (settings.status != Audience::Nobody)
        .then_some(me.status.as_ref())
        .flatten()
        .filter(|s| s.live_at(wire::now_ms()))
        .map(|s| content::Status {
            text: clip(s.text.trim(), content::MAX_STATUS),
            emoji: clip(&s.emoji, content::MAX_EMOJI),
            expires_ms: s.expires_ms,
        });
    ProfilePlain {
        name: clip(me.name.trim(), content::MAX_NAME),
        about: if settings.about == Audience::Nobody {
            String::new()
        } else {
            clip(me.about.trim(), content::MAX_ABOUT)
        },
        status,
        avatar: (settings.photo != Audience::Nobody)
            .then_some(me.avatar)
            .flatten()
            .map(|(id, key)| content::Avatar {
                id: id.to_vec(),
                key: key.to_vec(),
            }),
        links: settings
            .links
            .iter()
            .filter(|l| !l.is_empty() && l.len() <= content::MAX_LINK)
            .take(content::MAX_LINKS)
            .cloned()
            .collect(),
    }
}

/// Whether going from `before` to `after` narrows a field's audience to Nobody (then the
/// profile key rotates).
#[must_use]
pub(crate) fn narrowed(before: &Settings, after: &Settings) -> bool {
    let to_nobody = |b: Audience, a: Audience| b != Audience::Nobody && a == Audience::Nobody;
    to_nobody(before.about, after.about)
        || to_nobody(before.status, after.status)
        || to_nobody(before.photo, after.photo)
}

/// The profile key's store record (app-core's `Messenger::profile_key` reads it).
const PROFILE_KEY: &str = "profile_key";
/// The last uploaded version (app-core's `Messenger::publish_profile` reads it).
const PROFILE_VERSION: &str = "profile_version";

/// A new profile key: contacts get it with the next message or profile notice.
pub(crate) fn rotate_key(m: &Messenger) -> songbird_app_core::Result<()> {
    m.store.put_secret(PROFILE_KEY, &wire::random::<32>())
}

/// The synced record of the account's own profile (as [`MyProfile`]'s JSON): a linked device
/// shows the name, username and photo the phone set, and a change on either reaches the other.
/// Records are sealed under the account's storage key, which only its devices hold.
pub(crate) const RECORD_PROFILE: &str = "a/profile";
/// The synced record of the account's profile key (hex), so every device of the account seals
/// its messages with the one key contacts fetch the profile under. The NSH app had no way to
/// give a linked device this key; a desktop with a key of its own would flip what contacts
/// store, and they'd lose the profile.
pub(crate) const RECORD_PROFILE_KEY: &str = "a/profile_key";

/// Puts the account's profile in the synced records.
pub(crate) fn share(records: &crate::records::Records, p: &MyProfile) {
    if let Ok(json) = serde_json::to_string(p) {
        records.put(RECORD_PROFILE, Some(json));
    }
}

/// Puts this device's profile key in the synced records (after a rotation, or on the main
/// phone when none is recorded yet).
pub(crate) async fn share_key(actor: &crate::actor::Actor, records: &crate::records::Records) {
    let key = actor
        .with(|m| m.profile_key().ok().map(|k| wire::hex(k.as_ref())))
        .await
        .ok()
        .flatten();
    if let Some(key) = key
        && records.get(RECORD_PROFILE_KEY).as_deref() != Some(key.as_str())
    {
        records.put(RECORD_PROFILE_KEY, Some(key));
    }
}

/// Takes what a sync brought of the account's own profile and profile key.
pub(crate) async fn adopt(
    actor: &crate::actor::Actor,
    records: &crate::records::Records,
    view: &crate::observable::Observable<MyProfile>,
) {
    adopt_key(actor, records, false).await;
    adopt_profile(actor, records, view).await;
}

/// A synced record may have reached disk just before the app stopped. On
/// startup fill a missing linked-device key only. A local rotation can be
/// newer than the saved replica and must survive the restart.
pub(crate) async fn adopt_key(
    actor: &crate::actor::Actor,
    records: &crate::records::Records,
    startup: bool,
) {
    if let Some(key) = records
        .get(RECORD_PROFILE_KEY)
        .and_then(|h| wire::unhex_array::<32>(&h))
    {
        let _ = actor
            .with(move |m| {
                let current = m.store.secret(PROFILE_KEY)?;
                if (startup && (!m.linked_device || current.is_some()))
                    || current.as_ref().is_some_and(|k| k.as_slice() == key)
                {
                    return Ok(());
                }
                m.store.put_secret(PROFILE_KEY, &key)
            })
            .await;
    }
}

/// Reconciles just the profile cache, including on launch from an older store.
pub(crate) async fn adopt_profile(
    actor: &crate::actor::Actor,
    records: &crate::records::Records,
    view: &crate::observable::Observable<MyProfile>,
) {
    if let Some(p) = records
        .get(RECORD_PROFILE)
        .and_then(|j| serde_json::from_str::<MyProfile>(&j).ok())
        && p != view.get()
    {
        let kept = p.clone();
        actor.replace(view, p);
        let _ = actor
            .with(move |m| kv::put(&m.store, kv::key::PROFILE, &kept))
            .await;
    }
}

/// Seals and uploads `p`, once more above the server's version when another device took this
/// one; then tells the contacts. Runs on the actor.
pub(crate) async fn publish(m: &mut Messenger, p: &ProfilePlain) -> Result<(), CoreError> {
    match m.publish_profile(p, false).await {
        Ok(()) => {}
        Err(songbird_app_core::Error::Server(409)) => {
            let me = m.local().account;
            if let Some(v) = server_version(m.net(), &me).await {
                m.store.put_secret(PROFILE_VERSION, &v.to_be_bytes())?;
            }
            m.publish_profile(p, false).await?;
        }
        Err(e) => return Err(e.into()),
    }
    let version = m
        .store
        .secret(PROFILE_VERSION)?
        .and_then(|v| <[u8; 8]>::try_from(v.as_slice()).ok())
        .map_or(0, u64::from_be_bytes);
    if let Err(e) = m.announce_profile(version).await {
        log::info!("contacts weren't told the profile changed: {e}");
    }
    Ok(())
}

/// The version the server holds for `account`'s profile.
async fn server_version(net: &CoreNet, account: &[u8; 16]) -> Option<u64> {
    let body = serde_json::json!({ "account": wire::hex(account) })
        .to_string()
        .into_bytes();
    let r = net
        .signed("POST", "/v1/profile/fetch", Some(body))
        .await
        .ok()?;
    if r.status != 200 {
        return None;
    }
    serde_json::from_slice::<serde_json::Value>(&r.body)
        .ok()?
        .get("version")?
        .as_u64()
}

/// How a lookup went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lookup {
    /// The profile opened and is kept.
    Opened,
    /// It can't open yet: no key, one it isn't sealed under, or they have none.
    NotYet,
    /// The request failed: it may go through later.
    Failed,
}

/// Fetches `account`'s profile and opens it with the key they shared: (name, about, status,
/// photo).
async fn fetch(
    net: &CoreNet,
    account: &[u8; 16],
    key: &[u8; 32],
) -> Result<(u64, ProfilePlain), Lookup> {
    let body = serde_json::json!({ "account": wire::hex(account) })
        .to_string()
        .into_bytes();
    let r = net
        .signed("POST", "/v1/profile/fetch", Some(body))
        .await
        .map_err(|_| Lookup::Failed)?;
    if r.status == 404 {
        return Err(Lookup::NotYet);
    }
    if r.status != 200 {
        log::info!("a contact's profile wasn't fetched: {}", r.status);
        return Err(Lookup::Failed);
    }
    let answer = serde_json::from_slice::<serde_json::Value>(&r.body)
        .ok()
        .and_then(|v| {
            let version = v.get("version")?.as_u64()?;
            Some((version, wire::unhex(v.get("profile")?.as_str()?)?))
        });
    let Some((version, blob)) = answer else {
        return Err(Lookup::Failed);
    };
    content::open(key, version, &blob)
        .map(|p| (version, p))
        .map_err(|_| {
            log::info!("a contact's profile doesn't open with the key they shared");
            Lookup::NotYet
        })
}

/// Keeps what `p` says about `account`, opened with `key`.
fn keep(m: &Messenger, account: &[u8; 16], key: &[u8; 32], version: u64, p: &ProfilePlain) {
    let mut names: Names = kv::get_or_default(&m.store, kv::key::NAMES);
    let entry = names.entry(wire::hex(account)).or_default();
    if version < entry.version {
        return;
    }
    entry.version = version;
    entry.opened_with = Some(mark(key));
    entry.told = entry.told.filter(|told| *told > version);
    let name = p.name.trim();
    if !name.is_empty() {
        name.clone_into(&mut entry.name);
    }
    entry.about.clone_from(&p.about);
    entry.status = p.status.as_ref().map(|s| StatusLine {
        text: s.text.clone(),
        emoji: s.emoji.clone(),
        expires_ms: s.expires_ms,
    });
    entry.avatar = p.avatar.as_ref().map(|a| (a.id.clone(), a.key.clone()));
    if let Err(e) = kv::put(&m.store, kv::key::NAMES, &names) {
        log::warn!("a contact's profile wasn't kept: {e}");
    }
}

/// The longest name the screens take.
pub const MAX_NAME_CHARS: usize = 60;
/// The longest about.
pub const MAX_ABOUT_CHARS: usize = 139;
/// The longest status text.
pub const MAX_STATUS_CHARS: usize = 60;

impl Core {
    /// This account's profile, now and from now on.
    #[must_use]
    pub fn profile(&self) -> &crate::observable::Observable<MyProfile> {
        &self.shared().views.profile
    }

    /// Sets the name and about, saves them and uploads the profile. An empty name is refused.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a name or about the screens refuse; otherwise the upload's.
    pub async fn set_profile(&self, name: String, about: String) -> Result<(), CoreError> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(CoreError::Invalid("your name can't be empty"));
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(CoreError::Invalid("a name is at most 60 characters"));
        }
        if about.trim().chars().count() > MAX_ABOUT_CHARS {
            return Err(CoreError::Invalid("about is at most 139 characters"));
        }
        let about = about.trim().to_owned();
        self.change_profile(move |p| {
            p.name = name;
            p.about = about;
        })
        .await
    }

    /// Save a status and its audience together. Zero expiry means until cleared.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a status the screens refuse; otherwise the upload's.
    pub async fn set_status(
        &self,
        text: String,
        emoji: String,
        expires_ms: u64,
        audience: Audience,
    ) -> Result<(), CoreError> {
        let line = StatusLine {
            text: text.trim().to_owned(),
            emoji,
            expires_ms,
        };
        line.validate(audience, wire::now_ms())?;
        let session = self.session()?;
        let views = &self.shared().views;
        let mut settings = views.settings.get();
        let rotate = settings.status != Audience::Nobody && audience == Audience::Nobody;
        settings.status = audience;
        let mut profile = views.profile.get();
        profile.status = Some(line);
        // Never publish the old private text when changing the audience to contacts.
        // Sync the two values together, then upload only the resulting profile.
        let json =
            serde_json::to_string(&profile).map_err(|_| CoreError::Invalid("invalid profile"))?;
        let value = if audience == Audience::Nobody {
            "nobody"
        } else {
            "contacts"
        };
        session.records.put_many(vec![
            (RECORD_PROFILE.to_owned(), Some(json)),
            ("s/status".to_owned(), Some(value.to_owned())),
        ]);
        views.settings.update(|s| {
            let changed = s.status != audience;
            s.status = audience;
            changed
        });
        views.profile.set(profile.clone());
        let next = plain(&profile, &settings);
        let result = session
            .actor
            .run(move |m| {
                Box::pin(async move {
                    kv::put(&m.store, kv::key::PROFILE, &profile)?;
                    if rotate {
                        rotate_key(m)?;
                    }
                    publish(m, &next).await
                })
            })
            .await?;
        if rotate {
            share_key(&session.actor, &session.records).await;
        }
        result
    }

    /// Clears the status line.
    ///
    /// # Errors
    /// The upload's.
    pub async fn clear_status(&self) -> Result<(), CoreError> {
        self.change_profile(|p| p.status = None).await
    }

    /// Applies `change` to the profile, keeps it and uploads it.
    pub(crate) async fn change_profile(
        &self,
        change: impl FnOnce(&mut MyProfile) + Send + 'static,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let views = std::sync::Arc::clone(&self.shared().views);
        let mut profile = views.profile.get();
        change(&mut profile);
        let settings = views.settings.get();
        let kept = profile.clone();
        let p = plain(&profile, &settings);
        views.profile.set(profile);
        share(&s.records, &kept);
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    kv::put(&m.store, kv::key::PROFILE, &kept)?;
                    publish(m, &p).await
                })
            })
            .await?
    }

    /// Uploads the profile as it is now (after a settings change that alters what it holds),
    /// rotating the profile key first when `rotate`.
    pub(crate) async fn republish_profile(&self, rotate: bool) -> Result<(), CoreError> {
        let s = self.session()?;
        let views = &self.shared().views;
        let p = plain(&views.profile.get(), &views.settings.get());
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    if rotate {
                        rotate_key(m)?;
                    }
                    publish(m, &p).await
                })
            })
            .await??;
        if rotate {
            share_key(&s.actor, &s.records).await;
        }
        Ok(())
    }

    /// What this device knows about `account`.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn known(&self, account: [u8; 16]) -> Result<Known, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| {
                let names = people(m);
                let mut known = names.get(&wire::hex(&account)).cloned().unwrap_or_default();
                known.status = known.status.filter(|line| line.live_at(wire::now_ms()));
                known
            })
            .await?)
    }

    /// Fetches `account`'s profile again (they said it changed, or it was never fetched).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn refresh_profile(&self, account: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        refresh(&s.actor, &s.net, account).await;
        self.shared().views.touch();
        Ok(())
    }
}

/// Fetches and keeps `account`'s profile, when they shared a key.
pub(crate) async fn refresh(
    actor: &crate::actor::Actor,
    net: &CoreNet,
    account: [u8; 16],
) -> Lookup {
    let key = actor
        .with(move |m| m.store.profile_key(&account).ok().flatten())
        .await
        .ok()
        .flatten();
    let Some(key) = key else {
        return Lookup::NotYet;
    };
    let (version, p) = match fetch(net, &account, &key).await {
        Ok(found) => found,
        Err(outcome) => return outcome,
    };
    let kept = actor
        .with(move |m| {
            let current = m.store.profile_key(&account).ok().flatten();
            let same = current.is_some_and(|c| *c == *key);
            if same {
                keep(m, &account, &key, version, &p);
            }
            same
        })
        .await;
    match kept {
        Ok(true) => Lookup::Opened,
        // Another key came meanwhile, and with it another lookup.
        Ok(false) => Lookup::NotYet,
        Err(_) => Lookup::Failed,
    }
}

// ---------------------------------------------------------------------- the photo

/// The largest sealed photo the server takes.
pub(crate) const AVATAR_MAX: usize = 512 * 1024;
/// Where opened photos are kept on this device, by object id: they never change (a new photo is
/// a new object), so a kept one is never stale.
const AVATAR_DIR: &str = "avatars";

impl Core {
    /// Sets the profile photo: `image` (a JPEG the app made small, at most 640
    /// pixels a side) is sealed under a fresh key, uploaded, and named in the profile, which
    /// contacts fetch with the profile key.
    ///
    /// # Errors
    /// [`CoreError::Refused`] for a photo too large; the upload's.
    pub async fn set_avatar(&self, image: Vec<u8>) -> Result<(), CoreError> {
        use songbird_app_core::blob::{AVATAR, seal_blob};
        let s = self.session()?;
        if image.is_empty() {
            return Err(CoreError::Invalid("that photo is empty"));
        }
        // Sealing only adds to it: a photo already over the limit isn't encrypted first.
        if image.len() > AVATAR_MAX {
            return Err(CoreError::Refused(
                "That photo is too large. Pick a smaller one.".into(),
            ));
        }
        let key: [u8; 32] = wire::random();
        let blob = seal_blob(AVATAR, &key, &image)
            .map_err(|_| CoreError::Refused("The photo couldn't be encrypted.".into()))?;
        if blob.len() > AVATAR_MAX {
            return Err(CoreError::Refused(
                "That photo is too large. Pick a smaller one.".into(),
            ));
        }
        let r = crate::answers::call(&s.net, "PUT", "/v1/profile/avatar", Some(blob)).await?;
        let v = crate::answers::ok_json(&r)?;
        let id = v
            .get("avatar")
            .and_then(serde_json::Value::as_str)
            .and_then(wire::unhex_array::<32>)
            .ok_or_else(crate::answers::incomplete)?;
        self.keep_avatar(&id, &image);
        self.change_profile(move |p| p.avatar = Some((id, key)))
            .await
    }

    /// Takes the profile photo away.
    ///
    /// # Errors
    /// The upload's.
    pub async fn remove_avatar(&self) -> Result<(), CoreError> {
        self.change_profile(|p| p.avatar = None).await
    }

    /// The photo of `account` (this account's own too), opened; `None` when they have none or
    /// haven't shared it. Fetched once and kept on this device.
    ///
    /// # Errors
    /// The fetch's, or [`CoreError::Refused`] when it doesn't open.
    pub async fn avatar(&self, account: [u8; 16]) -> Result<Option<Vec<u8>>, CoreError> {
        use songbird_app_core::blob::{AVATAR, open_blob};
        let s = self.session()?;
        let mine = self.account().get().is_some_and(|a| a.id == account);
        let found: Option<(Vec<u8>, Vec<u8>)> = if mine {
            self.profile()
                .get()
                .avatar
                .map(|(id, key)| (id.to_vec(), key.to_vec()))
        } else {
            self.known(account).await?.avatar
        };
        let Some((id, key)) = found else {
            return Ok(None);
        };
        let (Ok(id), Ok(key)) = (
            <[u8; 32]>::try_from(id.as_slice()),
            <[u8; 32]>::try_from(key.as_slice()),
        ) else {
            return Ok(None);
        };
        if let Some(kept) = self.kept_avatar(&id) {
            return Ok(Some(kept));
        }
        let path = format!("/v1/profile/avatar/{}", wire::hex(&id));
        let r = crate::answers::call(&s.net, "GET", &path, None).await?;
        if r.status == 404 {
            return Ok(None);
        }
        if r.status != 200 {
            return Err(crate::answers::explain(r.status, &r.body));
        }
        let image = open_blob(AVATAR, &key, &r.body)
            .map_err(|_| CoreError::Refused("A photo couldn't be opened.".into()))?;
        self.keep_avatar(&id, &image);
        Ok(Some(image))
    }

    fn avatar_path(&self, id: &[u8; 32]) -> std::path::PathBuf {
        self.shared()
            .data_dir()
            .join(AVATAR_DIR)
            .join(wire::hex(id))
    }

    pub(crate) fn kept_avatar(&self, id: &[u8; 32]) -> Option<Vec<u8>> {
        std::fs::read(self.avatar_path(id)).ok()
    }

    pub(crate) fn keep_avatar(&self, id: &[u8; 32], image: &[u8]) {
        let path = self.avatar_path(id);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&path, image) {
            log::info!("a photo wasn't kept: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_uploaded_follows_the_audiences() {
        let me = MyProfile {
            name: "  Ana ".into(),
            about: "Architect".into(),
            status: Some(StatusLine {
                text: "In a meeting".into(),
                emoji: "📅".into(),
                expires_ms: 4_102_444_800_000,
            }),
            username: Some("ana".into()),
            avatar: Some(([1; 32], [2; 32])),
        };
        let open = plain(&me, &Settings::default());
        assert_eq!(open.name, "Ana");
        assert_eq!(open.about, "Architect");
        assert_eq!(
            open.status.as_ref().map(|s| s.expires_ms),
            Some(4_102_444_800_000)
        );
        assert!(open.avatar.is_some());
        let closed = Settings {
            about: Audience::Nobody,
            status: Audience::Nobody,
            photo: Audience::Nobody,
            ..Settings::default()
        };
        let p = plain(&me, &closed);
        assert!(p.about.is_empty() && p.status.is_none() && p.avatar.is_none());
        assert!(narrowed(&Settings::default(), &closed));
        assert!(!narrowed(&closed, &Settings::default()));
    }

    #[test]
    fn a_saved_name_comes_first_then_theirs_the_username_and_a_plain_stand_in() {
        let mut names = Names::new();
        let a = [0xab; 16];
        assert_eq!(display_name(&names, &a), NO_NAME);
        names.insert(
            wire::hex(&a),
            Known {
                username: "ana".into(),
                ..Known::default()
            },
        );
        assert_eq!(display_name(&names, &a), "ana");
        names.get_mut(&wire::hex(&a)).unwrap().name = "Ana P".into();
        assert_eq!(display_name(&names, &a), "Ana P");
        names.get_mut(&wire::hex(&a)).unwrap().saved = "Sis".into();
        assert_eq!(display_name(&names, &a), "Sis");
        assert_eq!(first_word("Elena Rădulescu"), "Elena");
        assert_eq!(first_word(NO_NAME), NO_NAME);
    }

    #[test]
    fn custom_status_rejects_stale_dates_and_never_clips_the_preview() {
        let mut line = StatusLine {
            text: "Working".into(),
            emoji: "💼".into(),
            expires_ms: 100,
        };
        assert!(line.validate(Audience::Contacts, 99).is_ok());
        assert!(line.validate(Audience::Contacts, 100).is_err());
        assert!(line.validate(Audience::Nobody, 101).is_err());
        let me = MyProfile {
            status: Some(line.clone()),
            ..Default::default()
        };
        assert!(plain(&me, &Settings::default()).status.is_none());
        line.expires_ms = 0;
        assert!(line.validate(Audience::Nobody, 100).is_ok());
        assert!(line.validate(Audience::Everyone, 100).is_err());
        line.text = "😊".repeat(36);
        assert!(line.validate(Audience::Contacts, 100).is_err());
        line.text = " ".into();
        assert!(line.validate(Audience::Contacts, 100).is_err());
    }

    #[test]
    fn a_status_lives_until_it_expires() {
        let s = StatusLine {
            text: "Off".into(),
            emoji: String::new(),
            expires_ms: 10,
        };
        assert!(s.live_at(9));
        assert!(!s.live_at(10));
        assert!(
            StatusLine {
                expires_ms: 0,
                ..s.clone()
            }
            .live_at(u64::MAX)
        );
    }
}
