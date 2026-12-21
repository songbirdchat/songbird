//! Post-migration service. No legacy validator, roster fan-out or external sender.
use aws_lc_rs::hmac;
use std::sync::Arc;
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
        })
    }
}

pub async fn redrive(
    registry: Arc<songbird_accounts::Registry>,
    _app: Arc<crate::App>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    #[cfg(not(feature = "private-groups"))]
    let _ = registry;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
    loop {
        tokio::select! {
            _=tick.tick()=>{},
            _=stop.changed()=>return,
        }
        #[cfg(feature = "private-groups")]
        if registry.purge_private_groups().await.is_err() {
            tracing::warn!("expired private group entries could not be purged yet");
        }
    }
}
