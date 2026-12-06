//! The settings service (SET-1..SET-20): every setting in one [`Settings`], kept where it
//! belongs. Synced ones are records `s/<name>` that follow the account to its devices; the
//! device's own stay in the store; the four only the server can enforce (being found by
//! username, who may add the account to groups, message requests, the inactivity period) are
//! written to the server first and kept here as a copy to show offline (PROTOCOL §10.3; the
//! NSH app's `backend/account.rs`). A change to what the profile holds uploads it again, and
//! narrowing a field to Nobody rotates the profile key first.

use std::collections::HashMap;

use serde_json::json;

use crate::answers::{self, explain};
use crate::core::{Core, CoreError};
use crate::kv;
use crate::net::CoreNet;
use crate::observable::Observable;
use crate::profile;
use crate::records::Records;
use crate::settings::{Audience, Settings};

/// Reads the settings: the defaults, the synced records, then this device's own.
pub(crate) fn load(records: &Records, device: &HashMap<String, String>) -> Settings {
    let mut s = Settings::default();
    let synced = records.under("s/");
    s.apply(synced.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    s.apply(device.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    s
}

/// Applies records another device changed to `view`.
pub(crate) fn reload(
    records: &Records,
    device: &HashMap<String, String>,
    view: &Observable<Settings>,
) {
    let now = load(records, device);
    view.update(|v| {
        if *v == now {
            return false;
        }
        *v = now;
        true
    });
}

/// A server-enforced setting's write; a parent's rules may keep it as it is.
pub(crate) async fn put(
    net: &CoreNet,
    path: &str,
    body: serde_json::Value,
) -> Result<(), CoreError> {
    let r = answers::call(net, "PUT", path, Some(body.to_string().into_bytes())).await?;
    if (200..300).contains(&r.status) {
        Ok(())
    } else if r.status == 403 && r.body.windows(10).any(|w| w == b"supervised") {
        Err(CoreError::Refused(
            "A parent's rules keep this setting as it is.".into(),
        ))
    } else {
        Err(explain(r.status, &r.body))
    }
}

/// What the server holds for the account's server-enforced settings.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags a screen shows"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerSettings {
    /// Found by username.
    pub discoverable: bool,
    /// Group adds need to come from contacts.
    pub groups_contacts: bool,
    /// Anyone may send a message request.
    pub requests_everyone: bool,
    /// Months unused before the account is deleted.
    pub inactivity_months: u8,
    /// A parent's rules apply (D-0166).
    pub supervised: bool,
}

impl Core {
    /// Every setting, now and from now on.
    #[must_use]
    pub fn settings(&self) -> &Observable<Settings> {
        &self.shared().views.settings
    }

    /// The last sync problem, in words (`None` once a sync passes).
    #[must_use]
    pub fn sync_problem(&self) -> &Observable<Option<String>> {
        &self.shared().views.sync_problem
    }

    /// Changes the settings to `next`: checked, then the server's first (a refusal changes
    /// nothing), then the records and this device's, then the profile when what it holds
    /// changed.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for settings the screens refuse; the server's refusal.
    pub async fn set_settings(&self, next: Settings) -> Result<(), CoreError> {
        next.validate().map_err(CoreError::Invalid)?;
        let s = self.session()?;
        let views = std::sync::Arc::clone(&self.shared().views);
        let before = views.settings.get();
        if next == before {
            return Ok(());
        }
        // The server's own, first.
        if next.discoverable != before.discoverable {
            put(
                &s.net,
                "/v1/account/discoverable",
                json!({ "on": next.discoverable }),
            )
            .await?;
        }
        if next.groups_add != before.groups_add {
            let from = if next.groups_add == Audience::Everyone {
                "everyone"
            } else {
                "contacts"
            };
            put(&s.net, "/v1/account/groups", json!({ "from": from })).await?;
        }
        if next.message_requests != before.message_requests {
            let from = if next.message_requests {
                "everyone"
            } else {
                "nobody"
            };
            put(&s.net, "/v1/account/requests", json!({ "from": from })).await?;
        }
        if next.inactivity_months != before.inactivity_months {
            put(
                &s.net,
                "/v1/account/inactivity",
                json!({ "months": next.inactivity_months }),
            )
            .await?;
        }
        // The synced records.
        let old: HashMap<&str, String> = before.synced().into_iter().collect();
        let edits: Vec<(String, Option<String>)> = next
            .synced()
            .into_iter()
            .filter(|(k, v)| old.get(k) != Some(v))
            .map(|(k, v)| (k.to_owned(), Some(v)))
            .collect();
        if !edits.is_empty() {
            s.records.put_many(edits);
        }
        // This device's.
        let device: HashMap<String, String> = next
            .device()
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        s.actor
            .with(move |m| kv::put(&m.store, kv::key::DEVICE_SETTINGS, &device))
            .await??;
        let republish = next.about != before.about
            || next.status != before.status
            || next.photo != before.photo
            || next.links != before.links;
        let rotate = profile::narrowed(&before, &next);
        views.settings.set(next);
        views.touch();
        if republish {
            self.republish_profile(rotate).await?;
        }
        Ok(())
    }

    /// Reads the server-enforced settings (`GET /v1/account/settings`) and keeps the copy.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn server_settings(&self) -> Result<ServerSettings, CoreError> {
        let s = self.session()?;
        let v = answers::json(&s.net, "GET", "/v1/account/settings", None).await?;
        let got = ServerSettings {
            discoverable: v
                .get("discoverable")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
            groups_contacts: v.get("groups").and_then(serde_json::Value::as_str)
                == Some("contacts"),
            requests_everyone: v.get("requests").and_then(serde_json::Value::as_str)
                != Some("nobody"),
            inactivity_months: v
                .get("inactivity_months")
                .and_then(serde_json::Value::as_u64)
                .and_then(|m| u8::try_from(m).ok())
                .unwrap_or(12),
            supervised: v
                .get("supervised")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        };
        let views = &self.shared().views;
        let mut copy = views.settings.get();
        copy.discoverable = got.discoverable;
        copy.groups_add = if got.groups_contacts {
            Audience::Contacts
        } else {
            Audience::Everyone
        };
        copy.message_requests = got.requests_everyone;
        copy.inactivity_months = got.inactivity_months;
        let device: HashMap<String, String> = copy
            .device()
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        views.settings.set(copy);
        s.actor
            .with(move |m| kv::put(&m.store, kv::key::DEVICE_SETTINGS, &device))
            .await??;
        Ok(got)
    }

    /// Syncs the records now (the screens' pull to refresh), rather than at the next tick.
    pub fn sync_now(&self) {
        if let Ok(s) = self.session() {
            s.records.schedule();
        }
    }
}
