//! Register APNs, PushKit, FCM and Web Push credentials through `PUT /v1/push`.
//! A wake-up prompts the device to fetch and decrypt pending messages locally.

use serde_json::json;

use crate::answers::{call, ok_json};
use crate::core::{Core, CoreError};
use crate::wire;

/// All providers share one server row per device. Keep writes in arrival order
/// within this session, including deletes. Never cache tokens or hold the actor.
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
        self.write_push("DELETE", None).await
    }

    async fn put_push(&self, body: serde_json::Value) -> Result<(), CoreError> {
        self.write_push("PUT", Some(body.to_string().into_bytes()))
            .await
    }

    async fn write_push(&self, method: &str, body: Option<Vec<u8>>) -> Result<(), CoreError> {
        let session = self.session()?;
        session
            .push_writes
            .run(async {
                // A queued request must not outlive the session that submitted it.
                if !std::sync::Arc::ptr_eq(&session, &self.session()?) {
                    return Err(CoreError::NoAccount);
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
