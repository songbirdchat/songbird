//! Register APNs, PushKit, FCM and Web Push credentials through `PUT /v1/push`.
//! A wake-up prompts the device to fetch and decrypt pending messages locally.
//!
//! The same address is kept in the store, for private groups: the server doesn't know who is in
//! one, so this device leaves its sealed address with each (`group_wakes.rs`). A notification
//! pass has to do that too, and the platform gives an extension no token of its own.

use serde_json::json;
use songbird_keys::push_token::Registration;

use crate::answers::{call, ok_json};
use crate::core::{Core, CoreError};
use crate::wire;

/// All providers share one server row per device. Keep writes in arrival order
/// within this session, including deletes, and never hold the actor meanwhile.
#[derive(Default)]
pub(crate) struct PushWrites(tokio::sync::Mutex<()>);

impl PushWrites {
    async fn run<T>(&self, request: impl Future<Output = T>) -> T {
        let _turn = self.0.lock().await;
        request.await
    }
}

impl Core {
    /// Registers this device's `APNs` tokens: the alert token, and the `VoIP` token for calls.
    /// The app calls it whenever the platform gives a token and whenever an account appears.
    ///
    /// # Errors
    /// [`CoreError::NoAccount`]-like errors without a session; the server's refusal.
    pub async fn set_apns_tokens(
        &self,
        alert: Vec<u8>,
        voip: Option<Vec<u8>>,
    ) -> Result<(), CoreError> {
        if alert.is_empty() {
            return Err(CoreError::Invalid("an empty push token"));
        }
        let apns = match voip.filter(|v| !v.is_empty()) {
            Some(v) => json!({ "token": wire::hex(&alert), "voip": wire::hex(&v) }),
            None => json!({ "token": wire::hex(&alert) }),
        };
        let address = Registration::Apns {
            token: alert,
            voip: None,
        };
        self.put_push(json!({ "apns": apns }), address).await
    }

    /// Registers this device's FCM token (Android).
    ///
    /// # Errors
    /// As [`Self::set_apns_tokens`].
    pub async fn set_fcm_token(&self, token: String) -> Result<(), CoreError> {
        if token.trim().is_empty() {
            return Err(CoreError::Invalid("an empty push token"));
        }
        let token = token.trim().to_owned();
        self.put_push(
            json!({ "fcm": { "token": token } }),
            Registration::Fcm { token },
        )
        .await
    }

    /// Registers this device's Web Push subscription (Android with UnifiedPush): the
    /// distributor's endpoint, and the subscription's P-256 public key (65 bytes, uncompressed)
    /// and auth secret (16 bytes), which the push service encrypts each wake-up to (RFC 8291).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for an empty endpoint or keys of the wrong length; as
    /// [`Self::set_apns_tokens`] otherwise.
    pub async fn set_web_push(
        &self,
        endpoint: String,
        p256dh: Vec<u8>,
        auth: Vec<u8>,
    ) -> Result<(), CoreError> {
        let endpoint = endpoint.trim();
        if endpoint.is_empty() || !endpoint.starts_with("https://") {
            return Err(CoreError::Invalid(
                "a push endpoint that isn't an https address",
            ));
        }
        let p256dh = <[u8; 65]>::try_from(p256dh)
            .ok()
            .filter(|k| k.first() == Some(&4))
            .ok_or(CoreError::Invalid(
                "a push key that isn't an uncompressed P-256 point",
            ))?;
        let auth = <[u8; 16]>::try_from(auth)
            .map_err(|_| CoreError::Invalid("a push auth secret that isn't 16 bytes"))?;
        let body = json!({ "webpush": {
            "endpoint": endpoint,
            "p256dh": wire::hex(&p256dh),
            "auth": wire::hex(&auth),
        } });
        let address = Registration::WebPush {
            endpoint: endpoint.to_owned(),
            p256dh,
            auth,
        };
        self.put_push(body, address).await
    }

    /// Stops pushes to this device.
    ///
    /// # Errors
    /// As [`Self::set_apns_tokens`].
    pub async fn clear_push(&self) -> Result<(), CoreError> {
        self.write_push("DELETE", None, None).await
    }

    async fn put_push(
        &self,
        body: serde_json::Value,
        address: Registration,
    ) -> Result<(), CoreError> {
        self.write_push("PUT", Some(body.to_string().into_bytes()), Some(address))
            .await
    }

    async fn write_push(
        &self,
        method: &str,
        body: Option<Vec<u8>>,
        address: Option<Registration>,
    ) -> Result<(), CoreError> {
        let session = self.session()?;
        session
            .push_writes
            .run(async {
                // A queued request must not outlive the session that submitted it.
                if !std::sync::Arc::ptr_eq(&session, &self.session()?) {
                    return Err(CoreError::NoAccount);
                }
                // Kept first: private groups don't depend on the request below.
                let kept = session
                    .actor
                    .with(move |m| m.set_push_address(address.as_ref()))
                    .await?;
                match kept {
                    Ok(true) => self.shared().views.wakes.changed(),
                    Ok(false) => {}
                    Err(e) => log::warn!("the push address wasn't kept: {e}"),
                }
                ok_json(&call(&session.net, method, "/v1/push", body).await?).map(|_| ())
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::PushWrites;
    use std::cell::Cell;

    #[tokio::test]
    async fn a_delayed_registration_cannot_undo_a_replacement_or_clear() {
        for latest in [Some("alert and call"), Some("rotated"), None] {
            let writes = PushWrites::default();
            let row = Cell::new(None);
            let first = writes.run(async {
                tokio::task::yield_now().await;
                row.set(Some("alert only"));
            });
            let last = writes.run(async { row.set(latest) });
            tokio::join!(biased; first, last);
            assert_eq!(row.get(), latest);
        }
    }

    #[tokio::test]
    async fn a_failed_write_releases_its_session_and_does_not_block_another() {
        let one = PushWrites::default();
        let other = PushWrites::default();
        let (failed, next) = tokio::join!(
            biased;
            one.run(async {
                other.run(async {}).await;
                tokio::task::yield_now().await;
                Err::<(), _>("offline")
            }),
            one.run(async { 2 })
        );
        assert_eq!(failed, Err("offline"));
        assert_eq!(next, 2);
    }
}
