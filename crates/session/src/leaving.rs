//! The account's own administration: the two-step PIN, the server's report of what it holds,
//! deleting the account, and a linked device logging itself out (the NSH app's
//! `backend/account.rs` and `delete_account`).

use serde_json::Value;

use crate::answers::{self, explain};
use crate::core::{Core, CoreError};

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
        let r = answers::call(&s.net, "DELETE", "/v1/account", None).await?;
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
