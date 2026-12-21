//! Songbird `calls` service: runs next to LiveKit on each calls host and receives its
//! webhooks on loopback, for cleanup and capacity metrics ([`songbird_calls::webhook`]). Rooms and
//! tokens are issued by `api` through the same library.
//!
//! Without `[calls]` (development) it serves `/metrics`, `/healthz` and `/readyz` and idles.
#![forbid(unsafe_code)]

use axum::{
    Router,
    extract::{FromRequest, Request, State},
    routing::post,
};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{StatusCode, header::AUTHORIZATION};
use bytes::Bytes;
use serde::Deserialize;
use songbird_calls::webhook::{Answer, MAX_BODY, WebhookMetrics, Webhooks};
use songbird_calls::{CallSettings, Calls};
use songbird_service::telemetry::Metrics;
use songbird_service::{BoxError, Ctx, HasCommon, Service};
use songbird_types::config::{CommonConfig, Validate, Validator};

// Sanitizer builds keep the system allocator: ASan and TSan see only allocations they intercept.
#[cfg(not(songbird_sanitizer))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The configuration file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct CallsConfig {
    common: CommonConfig,
    /// Absent in development: the service idles.
    #[serde(default)]
    calls: Option<CallsSettings>,
}

/// `[calls]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct CallsSettings {
    /// Where LiveKit sends webhooks: loopback on the calls host.
    webhook_listen: SocketAddr,
    /// `valkey-hot`, where the call records live.
    valkey_hot: songbird_valkey::ValkeySettings,
    /// LiveKit and the call secret, as `api`'s `[api.calls]`.
    livekit: CallSettings,
}

impl HasCommon for CallsConfig {
    fn common(&self) -> &CommonConfig {
        &self.common
    }
}

impl Validate for CallsConfig {
    fn validate(&self, v: &mut Validator) {
        v.section("common", &self.common);
        let deployed = self.common.environment.is_deployed();
        let Some(c) = &self.calls else {
            v.check(!deployed, "calls", "is required in staging and production");
            return;
        };
        v.section("calls.valkey_hot", &c.valkey_hot);
        v.section("calls.livekit", &c.livekit);
        v.check(
            c.webhook_listen.ip().is_loopback() || !deployed,
            "calls.webhook_listen",
            "must be a loopback address in staging and production",
        );
        if deployed {
            v.check(
                c.valkey_hot.tls(),
                "calls.valkey_hot.tls_ca",
                "is required in staging and production",
            );
        }
    }
}

#[derive(Debug)]
struct CallsService {
    settings: Option<CallsSettings>,
    metrics: WebhookMetrics,
}

impl Service for CallsService {
    const NAME: &'static str = "calls";
    type Config = CallsConfig;

    fn new(config: CallsConfig, metrics: &mut Metrics) -> Result<Self, BoxError> {
        let m = WebhookMetrics::default();
        m.register(metrics)?;
        Ok(Self {
            settings: config.calls,
            metrics: m,
        })
    }

    async fn run(self, mut ctx: Ctx) -> Result<(), BoxError> {
        let Some(s) = self.settings else {
            tracing::debug!("no [calls]; idling");
            return songbird_service::idle_until_shutdown(ctx).await;
        };
        let calls = Arc::new(Calls::from_settings(&s.livekit)?);
        let hot = songbird_valkey::ValkeyConn::connect(s.valkey_hot.client()?).await?;
        let hooks = Arc::new(Webhooks::new(calls, hot, self.metrics));
        let listener = tokio::net::TcpListener::bind(s.webhook_listen).await?;
        ctx.health.set_ready(true);
        let (stop_tx, stop) = tokio::sync::watch::channel(false);
        let server = tokio::spawn(serve(listener, hooks, stop));
        ctx.shutdown().await;
        ctx.health.set_ready(false);
        let _ = stop_tx.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(5), server).await;
        Ok(())
    }
}

// Reject unauthenticated traffic before reading a body. LiveKit verifies
// a digest of the original bytes, so never reserialize the JSON here.
struct Webhook {
    auth: String,
    body: Bytes,
}

impl FromRequest<Arc<Webhooks>> for Webhook {
    type Rejection = StatusCode;

    async fn from_request(req: Request, hooks: &Arc<Webhooks>) -> Result<Self, StatusCode> {
        let refuse = |code| {
            hooks.metrics.refused.inc();
            code
        };
        let (parts, body) = req.into_parts();
        let value = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| refuse(StatusCode::UNAUTHORIZED))?;
        let auth = value.strip_prefix("Bearer ").unwrap_or(value).to_owned();
        let body = axum::body::to_bytes(body, MAX_BODY)
            .await
            .map_err(|_| refuse(StatusCode::PAYLOAD_TOO_LARGE))?;
        Ok(Self { auth, body })
    }
}

async fn webhook(State(hooks): State<Arc<Webhooks>>, event: Webhook) -> StatusCode {
    match hooks.handle(&event.auth, &event.body).await {
        Answer::Ok => StatusCode::OK,
        Answer::Malformed => StatusCode::BAD_REQUEST,
        Answer::Refused => StatusCode::UNAUTHORIZED,
        Answer::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

// This loopback listener only serves the local LiveKit instance. Bound the
// number of partial requests that can occupy sockets simultaneously.
const MAX_WEBHOOK_CONNECTIONS: usize = 128;

async fn serve(
    listener: tokio::net::TcpListener,
    hooks: Arc<Webhooks>,
    stop: tokio::sync::watch::Receiver<bool>,
) {
    let routes = Router::new()
        .route("/livekit", post(webhook))
        .fallback(async || StatusCode::NOT_FOUND)
        .method_not_allowed_fallback(async || StatusCode::NOT_FOUND)
        .with_state(hooks);
    songbird_service::http::serve(
        listener,
        None,
        routes,
        songbird_service::http::Limits {
            connections: MAX_WEBHOOK_CONNECTIONS,
            buffer_bytes: 16 * 1024,
            headers: 100,
            timeout: Duration::from_secs(5),
        },
        |_, _| {},
        stop,
    )
    .await;
}

fn main() -> std::process::ExitCode {
    songbird_service::main::<CallsService>()
}

#[cfg(test)]
mod credential_scope_tests {
    use super::*;

    /// Push credentials can be configured in the push service only: this service's
    /// configuration refuses them, at the top level and in its own section.
    #[test]
    fn push_credentials_are_refused() {
        for (name, value) in [
            (
                "apns",
                r#"{ key = { file = "/run/songbird/secrets/apns_key.p8" } }"#,
            ),
            (
                "fcm",
                r#"{ service_account = { file = "/run/songbird/secrets/fcm.json" } }"#,
            ),
            (
                "webpush",
                r#"{ vapid_key = { file = "/run/songbird/secrets/vapid_key.pem" } }"#,
            ),
            ("push_key", r#"{ file = "/run/songbird/secrets/push_key" }"#),
        ] {
            for text in [
                format!(
                    "{name} = {value}\n[common]\nenvironment = \"dev\"\nadmin_listen = \"127.0.0.1:9100\"\n"
                ),
                format!(
                    "[common]\nenvironment = \"dev\"\nadmin_listen = \"127.0.0.1:9100\"\n[calls]\n{name} = {value}\n"
                ),
            ] {
                let e = songbird_types::config::load_from_parts::<CallsConfig, _>(
                    &text,
                    Vec::<(String, String)>::new(),
                    "SONGBIRD",
                )
                .expect_err(name);
                assert!(e.to_string().contains(name), "{name}: {e}");
            }
        }
    }
}

#[cfg(test)]
mod http_tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    #[tokio::test]
    async fn webhook_http_contract() {
        let Ok(url) = std::env::var("SONGBIRD_TEST_VALKEY") else {
            assert!(
                std::env::var_os("SONGBIRD_REQUIRE_VALKEY").is_none(),
                "webhook test needs SONGBIRD_TEST_VALKEY"
            );
            return;
        };
        let hot = songbird_valkey::ValkeyConn::connect(redis::Client::open(url).unwrap())
            .await
            .unwrap();
        let calls = Calls::new(
            &[1; 32],
            "test",
            "synthetic-only".to_owned().into(),
            "ws://localhost",
            "http://localhost:7880",
            None,
            songbird_calls::CallLimits::default(),
        )
        .unwrap();
        let hooks = Arc::new(Webhooks::new(
            Arc::new(calls),
            hot,
            WebhookMetrics::default(),
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop, rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(serve(listener, hooks, rx));
        for (request, auth, size, status) in [
            ("GET /livekit", "", 0, 404),
            ("HEAD /livekit", "", 0, 404),
            ("POST /%6civekit", "", 0, 404),
            ("POST /livekit", "", MAX_BODY + 1, 401),
            ("POST /livekit/", "", 0, 404),
            ("POST /livekit", "", 0, 401),
            (
                "POST /livekit",
                "Authorization: Bearer bad\r\n",
                MAX_BODY + 1,
                413,
            ),
        ] {
            let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
            let headers = format!(
                "{request} HTTP/1.1\r\nHost: localhost\r\n{auth}Content-Length: {size}\r\nConnection: close\r\n\r\n"
            );
            let mut bytes = headers.into_bytes();
            bytes.resize(bytes.len() + size, 0);
            let _ = socket.write_all(&bytes).await;
            let mut head = [0; 12];
            socket.read_exact(&mut head).await.unwrap();
            assert_eq!(head.as_slice(), format!("HTTP/1.1 {status}").as_bytes());
        }
        stop.send(true).unwrap();
        task.await.unwrap();
    }
}
