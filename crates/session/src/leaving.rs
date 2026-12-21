//! Account administration, two-step verification, export, deletion and device logout.

use serde_json::Value;

use crate::answers::{self, explain};
use crate::core::{Core, CoreError};

/// What a new passkey must be made with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyRegistration {
    /// The relying party ID (the server's domain).
    pub rp_id: String,
    /// The server's challenge.
    pub challenge: Vec<u8>,
    /// The passkey's user handle: the account (16 bytes).
    pub user_id: Vec<u8>,
    /// The name the system shows for it.
    pub user_name: String,
}

/// The account's second factors (`GET /v1/account/factors`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Factors {
    /// A two-step PIN is set.
    pub pin: bool,
    /// Seconds until a PIN locked by wrong tries may be tried again (0: not locked).
    pub pin_locked_secs: u64,
    /// Too many wrong tries: the PIN can't be used until it is set again.
    pub pin_unusable: bool,
    /// Passkeys registered.
    pub passkeys: u32,
}

impl Core {
    /// Sets the account's two-step PIN (6 to 12 digits; the server keeps only a salted Argon2id
    /// verifier under its pepper). A new device then needs it to be linked.
    ///
    /// # Errors
    /// The PIN's form; not the main phone; the server's or the network's.
    pub async fn set_pin(&self, pin: String) -> Result<(), CoreError> {
        if !(6..=12).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err(CoreError::Invalid("the PIN is 6 to 12 digits"));
        }
        self.main_phone_only()?;
        let s = self.session()?;
        crate::prefs::put(&s.net, "/v1/account/pin", serde_json::json!({ "pin": pin })).await
    }

    /// Turns the two-step PIN off.
    ///
    /// # Errors
    /// Not the main phone; the server's or the network's.
    pub async fn clear_pin(&self) -> Result<(), CoreError> {
        self.main_phone_only()?;
        let s = self.session()?;
        let r = answers::call(&s.net, "DELETE", "/v1/account/pin", None).await?;
        if (200..300).contains(&r.status) {
            Ok(())
        } else {
            Err(explain(r.status, &r.body))
        }
    }

    /// The account's second factors as the server keeps them: whether a two-step PIN is set
    /// (and whether too many wrong tries locked it), and how many passkeys.
    ///
    /// # Errors
    /// The server's or the network's.
    pub async fn factors(&self) -> Result<Factors, CoreError> {
        let s = self.session()?;
        let v: Value = answers::json(&s.net, "GET", "/v1/account/factors", None).await?;
        Ok(Factors {
            pin: v.get("pin").and_then(Value::as_bool).unwrap_or(false),
            pin_locked_secs: v
                .get("pin_locked_secs")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            pin_unusable: v
                .get("pin_unusable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            passkeys: v
                .get("passkeys")
                .and_then(Value::as_array)
                .map_or(0, |a| u32::try_from(a.len()).unwrap_or(u32::MAX)),
        })
    }

    /// The account's passkeys as the server lists them: their credential IDs, hex.
    ///
    /// # Errors
    /// The server's or the network's.
    pub async fn passkeys(&self) -> Result<Vec<String>, CoreError> {
        let s = self.session()?;
        let v: Value = answers::json(&s.net, "GET", "/v1/account/factors", None).await?;
        Ok(v.get("passkeys")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// What a new passkey for this account must be made with (the main phone only):
    /// the server's challenge, its relying party, and the account as the passkey's user.
    ///
    /// # Errors
    /// Not the main phone; a server that takes no passkeys; the server's or the network's.
    pub async fn passkey_registration(&self) -> Result<PasskeyRegistration, CoreError> {
        self.main_phone_only()?;
        let account = self
            .account()
            .get()
            .ok_or(CoreError::Invalid("no account yet"))?
            .id;
        let s = self.session()?;
        let v: Value =
            answers::json(&s.net, "POST", "/v1/account/passkeys/challenge", None).await?;
        let challenge = v
            .get("challenge")
            .and_then(Value::as_str)
            .and_then(crate::wire::unhex)
            .ok_or_else(answers::incomplete)?;
        let rp_id = v
            .get("rp_id")
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::Refused("This server doesn't take passkeys.".into()))?
            .to_owned();
        let me: crate::profile::MyProfile = s
            .actor
            .with(|m| crate::kv::get_or_default(&m.store, crate::kv::key::PROFILE))
            .await?;
        let user_name = me
            .username
            .filter(|u| !u.is_empty())
            .map_or_else(|| "Songbird account".to_owned(), |u| format!("@{u}"));
        Ok(PasskeyRegistration {
            rp_id,
            challenge,
            user_id: account.to_vec(),
            user_name,
        })
    }

    /// Registers a passkey the system just made over [`Core::passkey_registration`]'s
    /// challenge (the main phone only).
    ///
    /// # Errors
    /// Not the main phone; [`CoreError::Refused`] when the account has the most it can or has
    /// it already; the server's or the network's.
    pub async fn add_passkey(
        &self,
        client_data_json: Vec<u8>,
        attestation_object: Vec<u8>,
    ) -> Result<(), CoreError> {
        self.main_phone_only()?;
        let s = self.session()?;
        let body = serde_json::json!({
            "client_data_json": crate::wire::hex(&client_data_json),
            "attestation_object": crate::wire::hex(&attestation_object),
        });
        let r = answers::call(
            &s.net,
            "PUT",
            "/v1/account/passkeys",
            Some(body.to_string().into_bytes()),
        )
        .await?;
        if r.status == 409 {
            return Err(CoreError::Refused(
                "That passkey can't be added: the account has the most it can, or has it already."
                    .into(),
            ));
        }
        answers::ok_json(&r).map(|_| ())
    }

    /// Removes passkey `id` (hex, as [`Core::passkeys`] lists it) from the account (the main
    /// phone only).
    ///
    /// # Errors
    /// Not the main phone; the server's or the network's.
    pub async fn remove_passkey(&self, id: String) -> Result<(), CoreError> {
        self.main_phone_only()?;
        let s = self.session()?;
        let body = serde_json::json!({ "id": id });
        answers::json(&s.net, "DELETE", "/v1/account/passkeys", Some(body))
            .await
            .map(|_| ())
    }

    /// What the server holds about the account, as it answers it (pretty JSON, none of it
    /// message content), for the user to keep.
    ///
    /// # Errors
    /// Not the main phone; the server's or the network's.
    pub async fn account_report(&self) -> Result<String, CoreError> {
        self.main_phone_only()?;
        let s = self.session()?;
        let v: Value = answers::json(&s.net, "GET", "/v1/account/export", None).await?;
        serde_json::to_string_pretty(&v).map_err(|_| answers::incomplete())
    }

    /// Deletes the account on the server (the main phone only), then erases it from this
    /// device. Its linked devices find they are logged out at their next connection.
    ///
    /// # Errors
    /// Not the main phone; the server's or the network's (nothing is erased then).
    pub async fn delete_account(&self) -> Result<(), CoreError> {
        self.main_phone_only()?;
        let s = self.session()?;
        let net = s.net.clone();
        let r = s.actor.run(move |m|Box::pin(async move {
            if !m.private_exit_complete().await? {
                return Err(CoreError::Refused("Leave shared groups first. Transfer ownership if needed, then wait for group changes to finish.".into()));
            }
            answers::call(&net, "DELETE", "/v1/account", None).await
        })).await??;
        if !(200..300).contains(&r.status) {
            return Err(explain(r.status, &r.body));
        }
        drop(s);
        self.erase_here()
    }

    /// On a linked device: logs this device out and erases the account from it. The main
    /// phone's list still names it until the phone removes it (only the phone signs the list).
    ///
    /// # Errors
    /// On the main phone (it deletes the account instead); the vault's.
    pub fn forget_this_device(&self) -> Result<(), CoreError> {
        if self.is_main_device() {
            return Err(CoreError::Invalid(
                "the main phone can't log itself out: delete the account instead",
            ));
        }
        self.erase_here()
    }

    fn main_phone_only(&self) -> Result<(), CoreError> {
        if self.is_main_device() {
            Ok(())
        } else {
            Err(CoreError::Refused(
                "Only your main phone can change this.".into(),
            ))
        }
    }
}
