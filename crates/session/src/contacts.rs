//! Synced contacts, blocking, safety numbers and verification (PROTOCOL §10.2).
//! Each `k/<16-byte id, hex>` record holds `{name, username, notes, groups}`.

use serde_json::{Value, json};

use crate::core::{Core, CoreError};
use crate::observable::Observable;
use crate::records::Records;
use crate::wire;

/// The buddy-list groups every account starts with.
pub const DEFAULT_GROUPS: [&str; 3] = ["Friends", "Family", "Work"];

/// The longest saved name.
pub const MAX_NAME_CHARS: usize = 60;
/// The longest notes.
pub const MAX_NOTES_CHARS: usize = 500;

/// A contact the user saved.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SavedContact {
    /// 16 random bytes, hex: the record's key, never shown.
    pub id: String,
    /// The name the user gave them.
    pub name: String,
    /// Their username, without the `@`; may be empty.
    pub username: String,
    /// The user's notes.
    pub notes: String,
    /// Buddy-list groups ("Friends", "Work"), in the user's order.
    pub groups: Vec<String>,
}

impl SavedContact {
    /// The record's key.
    #[must_use]
    pub fn key(&self) -> String {
        format!("k/{}", self.id)
    }

    /// The record's value.
    #[must_use]
    pub fn encode(&self) -> String {
        json!({
            "name": self.name,
            "username": self.username,
            "notes": self.notes,
            "groups": self.groups,
        })
        .to_string()
    }

    /// A record back into a contact; `None` for one that isn't (a newer app's, or damaged).
    #[must_use]
    pub fn decode(key: &str, value: &str) -> Option<Self> {
        let id = key.strip_prefix("k/")?;
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v: Value = serde_json::from_str(value).ok()?;
        let name = v.get("name").and_then(Value::as_str)?.trim().to_owned();
        if name.is_empty() {
            return None;
        }
        Some(Self {
            id: id.to_ascii_lowercase(),
            name,
            username: v
                .get("username")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            notes: v
                .get("notes")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            groups: v
                .get("groups")
                .and_then(Value::as_array)
                .map(|g| {
                    g.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

/// Saved contacts A–Z (case ignored), the order the Contacts screen shows.
#[must_use]
pub(crate) fn sorted_az(mut list: Vec<SavedContact>) -> Vec<SavedContact> {
    list.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    list
}

/// The address book as the records hold it, A–Z.
pub(crate) fn book(records: &Records) -> Vec<SavedContact> {
    sorted_az(
        records
            .under("k/")
            .into_iter()
            .filter_map(|(k, v)| SavedContact::decode(&k, &v))
            .collect(),
    )
}

/// Reads the address book into `view`.
pub(crate) fn reload(records: &Records, view: &Observable<Vec<SavedContact>>) {
    let now = book(records);
    let saved: std::collections::HashMap<String, String> = now
        .iter()
        .filter(|c| !c.username.is_empty())
        .map(|c| (c.username.to_lowercase(), c.name.clone()))
        .collect();
    // Queued before the views are told to rebuild, so they read these.
    records.actor().post(move |m| {
        if crate::kv::get_or_default::<std::collections::HashMap<_, _>>(
            &m.store,
            crate::kv::key::SAVED_NAMES,
        ) != saved
            && let Err(e) = crate::kv::put(&m.store, crate::kv::key::SAVED_NAMES, &saved)
        {
            log::warn!("the saved names weren't kept: {e}");
        }
    });
    records.actor().publish(view, |v| {
        if *v == now {
            return false;
        }
        *v = now;
        true
    });
}

/// Checks a contact the screens are about to save.
fn check(c: &SavedContact) -> Result<(), CoreError> {
    if c.name.trim().is_empty() {
        return Err(CoreError::Invalid("a contact needs a name"));
    }
    if c.name.trim().chars().count() > MAX_NAME_CHARS {
        return Err(CoreError::Invalid("a name is at most 60 characters"));
    }
    if c.notes.chars().count() > MAX_NOTES_CHARS {
        return Err(CoreError::Invalid("notes are at most 500 characters"));
    }
    if !c.username.is_empty() && crate::onboarding::check_username(&c.username).is_err() {
        return Err(CoreError::Invalid("that isn't a username"));
    }
    Ok(())
}

/// A safety number and whether it was verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Safety {
    /// The 60 digits both sides compare.
    pub digits: String,
    /// What the QR code carries.
    pub qr: Vec<u8>,
    /// Whether this account marked them verified.
    pub verified: bool,
}

impl Core {
    /// The saved contacts, A–Z, now and from now on.
    #[must_use]
    pub fn contacts(&self) -> &Observable<Vec<SavedContact>> {
        &self.shared().views.contacts
    }

    /// Saves `contact` (a new one when its id is empty); the answer is its id.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a contact the screens refuse.
    pub fn save_contact(&self, mut contact: SavedContact) -> Result<String, CoreError> {
        let s = self.session()?;
        contact.name = contact.name.trim().to_owned();
        contact.username = contact
            .username
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
        check(&contact)?;
        if contact.id.is_empty() {
            contact.id = wire::hex(&wire::random::<16>());
        } else if SavedContact::decode(&contact.key(), &contact.encode()).is_none() {
            return Err(CoreError::Invalid("that contact's id isn't one"));
        }
        let mut seen = std::collections::HashSet::new();
        contact
            .groups
            .retain(|g| !g.trim().is_empty() && seen.insert(g.trim().to_lowercase()));
        let encoded = contact.encode();
        if encoded.len() > songbird_sync::record::MAX_VALUE {
            return Err(CoreError::Invalid("that contact is too large to sync"));
        }
        s.records.put(&contact.key(), Some(encoded));
        reload(&s.records, &self.shared().views.contacts);
        self.shared().views.touch();
        Ok(contact.id)
    }

    /// Deletes a saved contact (their chat stays).
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn delete_contact(&self, id: &str) -> Result<(), CoreError> {
        let s = self.session()?;
        s.records
            .put(&format!("k/{}", id.to_ascii_lowercase()), None);
        reload(&s.records, &self.shared().views.contacts);
        self.shared().views.touch();
        Ok(())
    }

    /// The saved contact with `username`, if any.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn saved_by_username(&self, username: &str) -> Result<Option<SavedContact>, CoreError> {
        let s = self.session()?;
        let u = username.trim().trim_start_matches('@').to_lowercase();
        Ok(book(&s.records)
            .into_iter()
            .find(|c| !u.is_empty() && c.username.eq_ignore_ascii_case(&u)))
    }

    /// The buddy-list groups in use: the defaults, then every other one a contact is in.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn buddy_groups(&self) -> Result<Vec<String>, CoreError> {
        let s = self.session()?;
        let mut out: Vec<String> = DEFAULT_GROUPS.iter().map(|g| (*g).to_owned()).collect();
        for c in book(&s.records) {
            for g in c.groups {
                if !out.iter().any(|o| o.eq_ignore_ascii_case(&g)) {
                    out.push(g);
                }
            }
        }
        Ok(out)
    }

    /// Blocks `account`: they can't write or call, and this account's profile key rotates so
    /// they can't read what comes next.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn block(&self, account: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    let key = wire::random::<32>();
                    m.block(&account, &key).await
                })
            })
            .await??;
        self.shared().views.touch();
        crate::profile::share_key(&s.actor, &s.records).await;
        self.republish_profile(false).await
    }

    /// Unblocks `account`.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn unblock(&self, account: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.unblock(&account).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Whether `account` is blocked.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn is_blocked(&self, account: [u8; 16]) -> Result<bool, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| m.store.is_blocked(&account))
            .await??)
    }

    /// The accounts this account blocked.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn blocked(&self) -> Result<Vec<[u8; 16]>, CoreError> {
        let s = self.session()?;
        Ok(s.actor.with(|m| m.store.blocked_accounts()).await??)
    }

    /// Reports `account`'s last `messages` messages (franked) for `reason` (app-core's codes);
    /// the answer is how many went.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn report(
        &self,
        account: [u8; 16],
        reason: u8,
        messages: u32,
    ) -> Result<u32, CoreError> {
        let s = self.session()?;
        let n = s
            .actor
            .run(move |m| Box::pin(async move { m.report(&account, reason, messages).await }))
            .await??;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// The safety number with `account`.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn safety(&self, account: [u8; 16]) -> Result<Safety, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| {
                Box::pin(async move {
                    let (n, verified) = m.safety(&account).await?;
                    Ok::<_, songbird_app_core::Error>(Safety {
                        digits: n.digits,
                        qr: n.scannable,
                        verified,
                    })
                })
            })
            .await??)
    }

    /// Marks `account` verified (or not).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn set_verified(&self, account: [u8; 16], verified: bool) -> Result<(), CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| m.set_verified(&account, verified))
            .await??)
    }

    /// Accepts `account`'s new identity key (they reinstalled): the chat goes on, unverified.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn accept_identity_change(&self, account: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| Box::pin(async move { m.accept_identity_change(&account).await }))
            .await??)
    }

    /// Whether `account`'s safety key on the server differs from the one this device pinned
    /// ('s "safety number changed" banner): they reinstalled, or someone sits in between.
    /// `false` for an account this device never pinned.
    ///
    /// # Errors
    /// The key lookup's.
    pub async fn identity_changed(&self, account: [u8; 16]) -> Result<bool, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| Box::pin(async move { m.identity_changed(&account).await }))
            .await??)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_contact_round_trips_and_bad_records_are_skipped() {
        let c = SavedContact {
            id: "0123456789abcdef0123456789abcdef".into(),
            name: "Ana".into(),
            username: "ana.p".into(),
            notes: "met at the office".into(),
            groups: vec!["Work".into()],
        };
        assert_eq!(SavedContact::decode(&c.key(), &c.encode()), Some(c.clone()));
        assert_eq!(SavedContact::decode("k/xyz", &c.encode()), None);
        assert_eq!(SavedContact::decode(&c.key(), r#"{"name":"  "}"#), None);
        assert_eq!(SavedContact::decode(&c.key(), "not json"), None);
    }

    #[test]
    fn contacts_sort_a_to_z_ignoring_case() {
        let c = |id: &str, name: &str| SavedContact {
            id: id.into(),
            name: name.into(),
            ..SavedContact::default()
        };
        let sorted = sorted_az(vec![c("2", "bob"), c("1", "Ana"), c("3", "Cy")]);
        let names: Vec<_> = sorted.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Ana", "bob", "Cy"]);
    }
}
