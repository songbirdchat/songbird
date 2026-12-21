//! Public API listener. Registration throttles by the accepted socket's IP range.

use songbird_service::http::{self, Limits};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::watch};
use tokio_rustls::TlsAcceptor;

use crate::{App, registration::Peer};

/// Serve until shutdown, allowing active requests to drain.
pub async fn serve(
    listener: TcpListener,
    tls: Option<TlsAcceptor>,
    app: Arc<App>,
    max_connections: usize,
    stop: watch::Receiver<bool>,
) {
    http::serve(
        listener,
        tls,
        crate::router(app.clone()),
        Limits {
            connections: max_connections,
            buffer_bytes: 64 * 1024,
            headers: 64,
            timeout: Duration::from_secs(10),
        },
        move |extensions, ip| {
            extensions.insert(Peer(ip));
            app.metrics.requests.inc();
        },
        stop,
    )
    .await;
}
