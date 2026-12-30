//! Directory notices: a node that changed the registry tells the others over `valkey-hot`, so
//! they look now instead of at their next poll.
//!
//! - **A notice says nothing**: its payload is empty and its channel is one for the whole
//!   cluster. What changed is read from the registry, never from Valkey, so a forged or replayed
//!   notice costs one bounded read and cannot alter a directory.
//! - **A notice is a hint**: publishing is best effort and never holds up the change. A lost one
//!   leaves the change to the poll in [`follow_registry`](crate::directory::follow_registry).

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use songbird_accounts::Registry;
use songbird_valkey::ValkeyConn;
use tokio::sync::watch;

use crate::directory::LiveDirectory;

/// The channel, one for the cluster.
pub const CHANNEL: &str = "songbird:directory";

/// Longest a publish may take before it is given up.
const PUBLISH_TIMEOUT: Duration = Duration::from_secs(2);
/// The subscription is pinged this often; one that doesn't answer in [`PING_TIMEOUT`] is replaced
/// (a half-open connection would miss notices silently).
const PING_INTERVAL: Duration = Duration::from_secs(5);
/// See [`PING_INTERVAL`].
const PING_TIMEOUT: Duration = Duration::from_secs(3);
/// First and longest wait between two attempts to subscribe.
const RETRY: (Duration, Duration) = (Duration::from_millis(50), Duration::from_secs(2));

/// Tells the other nodes about every directory change committed through `registry`, until `stop`.
/// Changes made while a notice is on its way share the next one.
pub async fn announce(registry: Arc<Registry>, conn: ValkeyConn, mut stop: watch::Receiver<bool>) {
    let mut changed = registry.directory_changed_here();
    loop {
        tokio::select! {
            // Never an error: `registry` holds the sender.
            _ = changed.changed() => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        let mut publish = redis::cmd("PUBLISH");
        publish.arg(CHANNEL).arg("");
        let sent = tokio::time::timeout(PUBLISH_TIMEOUT, conn.query::<i64>(&publish)).await;
        if !matches!(sent, Ok(Ok(_))) {
            tracing::debug!("directory notice not sent; other nodes see the change by polling");
        }
    }
}

/// Passes the other nodes' notices to `live` until `stop`, subscribing again whenever the
/// connection is lost.
pub async fn listen(
    client: redis::Client,
    live: Arc<LiveDirectory>,
    mut stop: watch::Receiver<bool>,
) {
    let mut wait = RETRY.0;
    loop {
        tokio::select! {
            subscribed = subscription(&client, &live) => {
                wait = if subscribed { RETRY.0 } else { (wait * 2).min(RETRY.1) };
            }
            _ = stop.wait_for(|s| *s) => return,
        }
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
    }
}

/// One subscription until it fails; answers whether it was ever up.
async fn subscription(client: &redis::Client, live: &LiveDirectory) -> bool {
    let Ok(pubsub) = client.get_async_pubsub().await else {
        return false;
    };
    let (mut sink, mut stream) = pubsub.split();
    if sink.subscribe(CHANNEL).await.is_err() {
        return false;
    }
    // A notice may have gone by while nothing was subscribed.
    live.notice();
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.tick().await;
    loop {
        tokio::select! {
            _ = ping.tick() => {
                let alive = tokio::time::timeout(PING_TIMEOUT, sink.ping::<redis::Value>()).await;
                if !matches!(alive, Ok(Ok(_))) {
                    return true;
                }
            }
            message = stream.next() => {
                if message.is_none() {
                    return true;
                }
                live.notice();
            }
        }
    }
}
