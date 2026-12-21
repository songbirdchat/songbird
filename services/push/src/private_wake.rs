//! Isolated private-group wake adapter. Only the push process opens handles.
//! The provider sees only an ordinary alert target. No group or device ID.

use super::{PrivateKey, Provider, Registration, Sent, Target, push_token};

/// Send the constant wake through the corresponding provider. Only an internal
/// dispatch of current handles may call this, never a registration request.
pub async fn dispatch(
    key: &PrivateKey,
    context: &[u8; 32],
    sealed: &[u8],
    apns: &impl Provider,
    fcm: &impl Provider,
    web: &impl Provider,
) -> Sent {
    let Ok(reg) = push_token::open(key, context, sealed) else {
        return Sent::Failed;
    };
    match reg {
        Registration::Apns { token, .. } => apns.send(&Target::Apns { token, voip: false }).await,
        Registration::Fcm { token } => fcm.send(&Target::Fcm { token }).await,
        Registration::WebPush {
            endpoint,
            p256dh,
            auth,
        } => {
            web.send(&Target::WebPush {
                endpoint,
                p256dh,
                auth,
            })
            .await
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "synthetic registrations only")]
    use super::*;
    use songbird_accounts::private_log::wake;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Sink(AtomicUsize);
    impl Provider for Sink {
        fn send(&self, t: &Target) -> impl Future<Output = Sent> + Send {
            assert_eq!(
                t,
                &Target::Apns {
                    token: vec![7; 32],
                    voip: false
                }
            );
            self.0.fetch_add(1, Ordering::Relaxed);
            std::future::ready(Sent::Delivered)
        }
    }
    #[tokio::test]
    async fn private_wake_is_for_one_scope_and_never_rings() {
        let (key, public) = push_token::key_pair(&[1; 32]).unwrap();
        let ctx = wake::context(&[2; 16], 4);
        let token = Registration::Apns {
            token: vec![7; 32],
            voip: Some(vec![8; 32]),
        };
        let mut sealed = push_token::seal(&public, &ctx, &token).unwrap();
        let sink = Sink(AtomicUsize::new(0));
        assert_eq!(
            dispatch(&key, &ctx, &sealed, &sink, &sink, &sink).await,
            Sent::Delivered
        );
        let wrong = wake::context(&[2; 16], 5);
        assert_eq!(
            dispatch(&key, &wrong, &sealed, &sink, &sink, &sink).await,
            Sent::Failed
        );
        sealed.pop();
        assert_eq!(
            dispatch(&key, &ctx, &sealed, &sink, &sink, &sink).await,
            Sent::Failed
        );
        assert_eq!(sink.0.load(Ordering::Relaxed), 1);
    }
}
