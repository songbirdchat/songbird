//! Private group Welcome delivery, call tickets and log expiry.
use aws_lc_rs::hmac;

mod common;
pub use common::AddProofs;
#[cfg(feature = "private-groups")]
use common::sha256;
#[cfg(feature = "private-groups")]
pub mod private_calls;
#[cfg(feature = "private-groups")]
pub mod private_welcome;

pub struct Groups {
    key: hmac::Key,
    #[cfg(feature = "private-groups")]
    waker: Option<crate::group_wake::GroupWaker>,
}
impl std::fmt::Debug for Groups {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Groups(..)")
    }
}
impl Groups {
    #[must_use]
    pub fn new(secret: &[u8; 32]) -> Option<Self> {
        let k = common::derive(secret, b"group-fanout")?;
        Some(Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, k.as_ref()),
            #[cfg(feature = "private-groups")]
            waker: None,
        })
    }

    /// Tells `waker` of new entries worth a notice.
    #[cfg(feature = "private-groups")]
    #[must_use]
    pub fn waking(mut self, waker: crate::group_wake::GroupWaker) -> Self {
        self.waker = Some(waker);
        self
    }

    #[cfg(feature = "private-groups")]
    pub(crate) fn new_entry(&self, group: [u8; 16]) {
        if let Some(waker) = &self.waker {
            waker.entry(group);
        }
    }
}

#[cfg(feature = "private-groups")]
pub async fn expire_entries(
    registry: std::sync::Arc<songbird_accounts::Registry>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
    loop {
        tokio::select! {
            _ = tick.tick() => {},
            _ = stop.changed() => return,
        }
        if registry.purge_private_groups().await.is_err() {
            tracing::warn!("expired private group entries could not be purged yet");
        }
    }
}
