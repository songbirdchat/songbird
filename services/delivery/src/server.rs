//! Listener: accept, limit, TLS, upgrade, hand over to a session; graceful drain on shutdown.
//!
//! Overload protection: a per-listener token bucket limits new
//! connections per second and a cap limits open ones. Refused connections still get a
//! WebSocket close (4101) with a retry hint, so clients back off instead of hammering.

use std::io::BufReader;
use std::sync::Arc;
use std::time::Duration;

use rustls::ServerConfig;
use rustls_pki_types::pem::PemObject as _;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use songbird_mailbox::Mailbox;
use songbird_proto::CloseCode;
use songbird_router::Router;
use std::net::TcpListener;
use tokio::sync::watch;

use crate::bucket::Bucket;
use crate::completion::{self, Socket};
use crate::config::TlsSettings;
use crate::{Shared, session};

/// TLS setup failed.
#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    /// The certificate chain could not be read or parsed.
    #[error("tls certificate chain: {0}")]
    Chain(String),
    /// The private key could not be read or parsed (no details: it is a secret).
    #[error("tls private key unreadable or invalid")]
    Key,
    /// rustls refused the configuration.
    #[error("tls configuration: {0}")]
    Config(String),
}

/// Builds the TLS acceptor: TLS 1.3 only, aws-lc-rs, session resumption by tickets and cache,
/// ALPN `http/1.1`.
///
/// # Errors
/// [`TlsError`].
pub fn tls_config(t: &TlsSettings) -> Result<Arc<ServerConfig>, TlsError> {
    let chain_file =
        std::fs::File::open(&t.cert_chain).map_err(|e| TlsError::Chain(e.to_string()))?;
    let chain: Vec<CertificateDer<'static>> =
        CertificateDer::pem_reader_iter(BufReader::new(chain_file))
            .collect::<Result<_, _>>()
            .map_err(|e| TlsError::Chain(e.to_string()))?;
    if chain.is_empty() {
        return Err(TlsError::Chain("no certificate".into()));
    }
    let secret = t.key.resolve().map_err(|_| TlsError::Key)?;
    let key =
        PrivateKeyDer::from_pem_slice(secret.expose().as_bytes()).map_err(|_| TlsError::Key)?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut cfg = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| TlsError::Config(e.to_string()))?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|e| TlsError::Config(e.to_string()))?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    cfg.session_storage = rustls::server::ServerSessionMemoryCache::new(64 * 1024);
    cfg.ticketer =
        rustls::crypto::aws_lc_rs::Ticketer::new().map_err(|e| TlsError::Config(e.to_string()))?;
    Ok(Arc::new(cfg))
}

/// Bridge the async integration harness to a dedicated Compio worker.
/// Hand off the listener before accepting any connections.
pub async fn serve<M: Mailbox, R: Router>(
    listener: TcpListener,
    tls: Option<Arc<ServerConfig>>,
    shared: Arc<Shared<M, R>>,
    shutdown: watch::Receiver<bool>,
) {
    let result =
        tokio::task::spawn_blocking(move || serve_worker(listener, tls, shared, shutdown)).await;
    if !matches!(result, Ok(Ok(()))) {
        tracing::error!("delivery worker failed");
    }
}

/// Single-core entry point for embedded servers and allocation measurements.
/// Enter the backend runtime on this thread before calling.
///
/// # Errors
/// Returns the worker startup or listener registration error.
pub fn serve_worker<M: Mailbox, R: Router>(
    listener: TcpListener,
    tls: Option<Arc<ServerConfig>>,
    shared: Arc<Shared<M, R>>,
    shutdown: watch::Receiver<bool>,
) -> std::io::Result<()> {
    let core = songbird_runtime::Core {
        index: 0,
        count: 1,
        cpu: None,
    };
    completion::serve(listener, tls, shared, shutdown, core, || {})
}

pub(crate) async fn connected<M: Mailbox, R: Router>(
    mut ws: Socket,
    shared: Arc<Shared<M, R>>,
    drain: watch::Receiver<bool>,
    refuse: Option<Duration>,
    binding: [u8; songbird_proto::auth::CHANNEL_BINDING_LEN],
) {
    if let Some(wait) = refuse {
        shared.metrics.connections_refused.inc();
        let ms = u32::try_from(wait.as_millis())
            .unwrap_or(u32::MAX)
            .max(1_000);
        let reason = songbird_proto::close::retry_reason(ms);
        let _ = compio::time::timeout(
            Duration::from_secs(2),
            ws.close(CloseCode::Overloaded.code(), &reason),
        )
        .await;
        return;
    }
    shared.metrics.connections.inc();
    shared.metrics.connections_open.inc();
    session::run(ws, Arc::clone(&shared), drain, binding).await;
    shared.metrics.connections_open.dec();
}

pub(crate) fn accept_bucket(s: &crate::config::SessionConfig, count: usize) -> Bucket {
    let cores = u32::try_from(count.max(1)).unwrap_or(u32::MAX);
    Bucket::new(
        s.accepts_per_sec.div_ceil(cores),
        s.accept_burst.div_ceil(cores),
        std::time::Instant::now(),
    )
}

pub(crate) fn admission<M: Mailbox, R: Router>(
    accepts: &mut Bucket,
    shared: &Shared<M, R>,
) -> Option<Duration> {
    let open = usize::try_from(shared.metrics.connections_open.get()).unwrap_or(0);
    match accepts.take(std::time::Instant::now()) {
        Err(wait) => Some(wait),
        Ok(()) if open >= shared.config.session.max_connections => Some(Duration::from_secs(5)),
        Ok(()) => None,
    }
}
