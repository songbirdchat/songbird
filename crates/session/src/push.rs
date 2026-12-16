//! Push registration (NT-2, carried over from the NSH app's `backend/push.rs`): the tokens the
//! platform gives — `APNs`'s alert token and `PushKit`'s `VoIP` token on Apple, FCM's on Android — are
//! registered with Songbird's server (`PUT /v1/push`), which wakes the device with an empty
//! push when a message waits. The server never learns more than the token: pushes carry no
//! content (the notification extension fetches and opens the message itself).

use serde_json::json;

use crate::answers::{call, ok_json};
use crate::core::{Core, CoreError};
use crate::wire;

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
        self.put_push(json!({ "apns": apns })).await
    }

    /// Registers this device's FCM token (Android).
    ///
    /// # Errors
    /// As [`Self::set_apns_tokens`].
    pub async fn set_fcm_token(&self, token: String) -> Result<(), CoreError> {
        if token.trim().is_empty() {
            return Err(CoreError::Invalid("an empty push token"));
        }
        self.put_push(json!({ "fcm": { "token": token.trim() } }))
            .await
    }

    /// Registers this device's Web Push subscription (Android with UnifiedPush, D-0176): the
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
        if p256dh.len() != 65 || p256dh.first() != Some(&4) {
            return Err(CoreError::Invalid(
                "a push key that isn't an uncompressed P-256 point",
            ));
        }
        if auth.len() != 16 {
            return Err(CoreError::Invalid("a push auth secret that isn't 16 bytes"));
        }
        self.put_push(json!({ "webpush": {
            "endpoint": endpoint,
            "p256dh": wire::hex(&p256dh),
            "auth": wire::hex(&auth),
        } }))
        .await
    }

    /// Stops pushes to this device.
    ///
    /// # Errors
    /// As [`Self::set_apns_tokens`].
    pub async fn clear_push(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        ok_json(&call(&s.net, "DELETE", "/v1/push", None).await?).map(|_| ())
    }

    async fn put_push(&self, body: serde_json::Value) -> Result<(), CoreError> {
        let s = self.session()?;
        let body = body.to_string().into_bytes();
        ok_json(&call(&s.net, "PUT", "/v1/push", Some(body)).await?).map(|_| ())
    }
}
