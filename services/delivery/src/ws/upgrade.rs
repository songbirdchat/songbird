//! HTTP/1 upgrade routes and validation shared by delivery and Autobahn.

use std::sync::{
    LazyLock,
    atomic::{AtomicU16, Ordering},
};
use std::time::Duration;

use axum::{
    Router,
    extract::FromRequestParts,
    http::{
        HeaderMap, HeaderValue, Method, StatusCode, Version,
        header::{self, HeaderName},
        request::Parts,
    },
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use sockudo_ws::{Role, WebSocketStream, handshake};
use tokio::io::{AsyncRead, AsyncWrite};
use tower_service::Service as _;

/// Largest upgrade request accepted (the same bound `sockudo-ws` applies).
pub const MAX_REQUEST_BYTES: usize = 8 * 1024;

/// Why an upgrade failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeError {
    /// No complete request within the timeout.
    Timeout,
    /// The peer went away or the socket failed.
    Io,
    /// Answered with this HTTP status and closed.
    Rejected(u16),
}

// One request per socket. The outer deadline also bounds the response flush.
static HTTP: LazyLock<http1::Builder> = LazyLock::new(|| {
    let mut builder = http1::Builder::new();
    builder
        .keep_alive(false)
        .auto_date_header(false)
        .header_read_timeout(None)
        .max_headers(32)
        .max_buf_size(MAX_REQUEST_BYTES)
        .max_header_size(MAX_REQUEST_BYTES);
    builder
});

/// Production upgrades accept only the Songbird path and subprotocol.
pub static SONGBIRD: LazyLock<Router> = LazyLock::new(|| {
    Router::new()
        .route(songbird_proto::PATH, get(accept))
        .method_not_allowed_fallback(async || StatusCode::BAD_REQUEST)
        .with_state(Endpoint::Songbird)
});

/// Echo endpoint for the standalone conformance tool.
pub static AUTOBAHN: LazyLock<Router> = LazyLock::new(|| {
    Router::new()
        .fallback(accept)
        .with_state(Endpoint::Autobahn)
});

#[derive(Clone, Copy)]
enum Endpoint {
    Songbird,
    Autobahn,
}

fn single(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    (!value.is_empty() && values.next().is_none()).then_some(value)
}

fn has_token(headers: &HeaderMap, name: HeaderName, want: &str) -> bool {
    headers.get_all(name).iter().any(|value| {
        if value.as_bytes().eq_ignore_ascii_case(want.as_bytes()) {
            return true;
        }
        value.to_str().is_ok_and(|list| {
            list.split(',')
                .any(|token| token.trim().eq_ignore_ascii_case(want))
        })
    })
}

// A single songbird.v1 offer is the common case. Allocate a set only for lists.
fn valid_protocols(headers: &HeaderMap, endpoint: Endpoint) -> bool {
    let offers = headers.get_all(header::SEC_WEBSOCKET_PROTOCOL);
    let mut values = offers.iter();
    match (values.next(), values.next()) {
        (None, _) => return matches!(endpoint, Endpoint::Autobahn),
        (Some(value), None) if value == songbird_proto::SUBPROTOCOL => return true,
        _ => {}
    }
    let mut seen = std::collections::HashSet::new();
    for value in offers {
        let Ok(list) = value.to_str() else {
            return false;
        };
        for token in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            // HTTP field names and WebSocket subprotocols share the token grammar.
            if HeaderName::from_bytes(token.as_bytes()).is_err() || !seen.insert(token) {
                return false;
            }
        }
    }
    match endpoint {
        Endpoint::Songbird => seen.contains(songbird_proto::SUBPROTOCOL),
        Endpoint::Autobahn => !seen.is_empty(),
    }
}

// RFC 6455 §9.1 requires malformed offers to fail even when the server
// negotiates no extensions. Quoted values must unescape to a single token.
fn valid_extensions(value: &HeaderValue) -> bool {
    fn token(s: &str) -> bool {
        HeaderName::from_bytes(s.trim().as_bytes()).is_ok()
    }
    fn parameter(s: &str) -> bool {
        let Some((key, raw)) = s.split_once('=') else {
            return token(s);
        };
        if !token(key) {
            return false;
        }
        let raw = raw.trim();
        let Some(quoted) = raw.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
            return token(raw);
        };
        let mut bytes = quoted.bytes();
        let mut decoded = Vec::with_capacity(quoted.len());
        while let Some(b) = bytes.next() {
            if b == b'\\' {
                let Some(next) = bytes.next() else {
                    return false;
                };
                decoded.push(next);
            } else {
                decoded.push(b);
            }
        }
        HeaderName::from_bytes(&decoded).is_ok()
    }
    let Ok(list) = value.to_str() else {
        return false;
    };
    let mut offers = list
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    offers.peek().is_some()
        && offers.all(|offer| {
            let mut parts = offer.split(';');
            parts.next().is_some_and(token) && parts.all(parameter)
        })
}

struct Offer {
    accept: String,
    endpoint: Endpoint,
}

impl FromRequestParts<Endpoint> for Offer {
    type Rejection = Rejection;

    fn from_request_parts(
        parts: &mut Parts,
        endpoint: &Endpoint,
    ) -> impl Future<Output = Result<Self, Rejection>> {
        std::future::ready(Self::validate(parts, *endpoint))
    }
}

struct Rejection(StatusCode);

impl IntoResponse for Rejection {
    fn into_response(self) -> Response {
        if self.0 == StatusCode::UPGRADE_REQUIRED {
            return (self.0, [(header::SEC_WEBSOCKET_VERSION, "13")]).into_response();
        }
        self.0.into_response()
    }
}

impl Offer {
    fn validate(parts: &Parts, endpoint: Endpoint) -> Result<Self, Rejection> {
        // Routing ignores the query. The wire protocol requires the exact target.
        if matches!(endpoint, Endpoint::Songbird) && parts.uri.query().is_some() {
            return Err(Rejection(StatusCode::NOT_FOUND));
        }
        let headers = &parts.headers;
        let bad = || Rejection(StatusCode::BAD_REQUEST);
        if parts.method != Method::GET
            || parts.version != Version::HTTP_11
            || single(headers, header::HOST).is_none()
            || !has_token(headers, header::CONNECTION, "upgrade")
            || !has_token(headers, header::UPGRADE, "websocket")
            || headers.contains_key(header::TRANSFER_ENCODING)
            || headers
                .get_all(header::CONTENT_LENGTH)
                .iter()
                .any(|v| v != "0")
        {
            return Err(bad());
        }
        let key = single(headers, header::SEC_WEBSOCKET_KEY).ok_or_else(bad)?;
        let version = single(headers, header::SEC_WEBSOCKET_VERSION).ok_or_else(bad)?;
        if version != "13" {
            return Err(Rejection(StatusCode::UPGRADE_REQUIRED));
        }
        if STANDARD.decode_slice(key, &mut [0; 24]) != Ok(16)
            || !valid_protocols(headers, endpoint)
            || !headers
                .get_all(header::SEC_WEBSOCKET_EXTENSIONS)
                .iter()
                .all(valid_extensions)
        {
            return Err(bad());
        }
        Ok(Self {
            accept: handshake::generate_accept_key(key),
            endpoint,
        })
    }
}

async fn accept(offer: Offer) -> Response {
    let mut response = (
        StatusCode::SWITCHING_PROTOCOLS,
        [
            (header::CONNECTION, "Upgrade"),
            (header::UPGRADE, "websocket"),
        ],
        [(header::SEC_WEBSOCKET_ACCEPT, offer.accept)],
    )
        .into_response();
    if matches!(offer.endpoint, Endpoint::Songbird) {
        response.headers_mut().insert(
            header::SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_static(songbird_proto::SUBPROTOCOL),
        );
    }
    response
}

/// Serve one bounded HTTP/1 request, keeping the session in the listener's task.
/// Hyper returns the original stream and any frame bytes read with the request.
pub async fn upgrade<S>(
    stream: S,
    routes: &Router,
    config: sockudo_ws::Config,
    timeout: Duration,
) -> Result<WebSocketStream<S>, UpgradeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // Hyper services take &self. This task stores the only response status
    // before recovering the stream, without a channel or an extra task.
    let status = AtomicU16::new(0);
    let service = service_fn(|request| async {
        let Ok(response) = routes.clone().call(request).await;
        status.store(response.status().as_u16(), Ordering::Relaxed);
        Ok::<_, std::convert::Infallible>(response)
    });
    let connection = HTTP.serve_connection(TokioIo::new(stream), service);
    let parts = tokio::time::timeout(timeout, connection.without_shutdown())
        .await
        .map_err(|_| UpgradeError::Timeout)?
        .map_err(|err| {
            if err.is_parse_too_large() {
                UpgradeError::Rejected(431)
            } else if err.is_parse() {
                UpgradeError::Rejected(400)
            } else {
                UpgradeError::Io
            }
        })?;
    match status.load(Ordering::Relaxed) {
        101 => Ok(WebSocketStream::from_raw_with_leftover(
            parts.io.into_inner(),
            Role::Server,
            config,
            (!parts.read_buf.is_empty()).then_some(parts.read_buf),
        )),
        0 => Err(UpgradeError::Io),
        code => Err(UpgradeError::Rejected(code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ws::{Message, SessionConfig, next, ws_config};
    use tokio::io::{AsyncWriteExt as _, duplex};

    const REQUEST: &str = concat!(
        "GET /v1/ws HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n",
        "Connection: keep-alive, Upgrade\r\n",
        "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
        "Sec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: songbird.v1\r\n",
    );

    async fn exchange(routes: &Router, head: &str, expected: u16) -> String {
        use tokio::io::AsyncReadExt as _;
        let (mut client, server) = duplex(2 * MAX_REQUEST_BYTES);
        client.write_all(head.as_bytes()).await.unwrap();
        client.write_all(b"\r\n").await.unwrap();
        let config = ws_config(&SessionConfig::default(), 1024);
        let result = upgrade(server, routes, config, Duration::from_secs(1)).await;
        let mut reply = String::new();
        let err = result.err();
        client.read_to_string(&mut reply).await.unwrap();
        let version = head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .last()
            .unwrap();
        assert!(
            reply.starts_with(&format!("{version} {expected} ")),
            "{reply:?} {err:?}"
        );
        assert_eq!(
            err,
            (expected != 101).then_some(UpgradeError::Rejected(expected))
        );
        reply
    }

    #[tokio::test]
    async fn negotiation_selects_only_songbird_and_never_compresses() {
        let request = format!(
            "{REQUEST}Sec-WebSocket-Extensions: permessage-deflate; client_max_window_bits=\"15\"\r\n"
        );
        let reply = exchange(&SONGBIRD, &request, 101).await;
        let (response, _) = handshake::parse_response(reply.as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(response.accept, Some("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
        assert_eq!(response.protocol, Some(songbird_proto::SUBPROTOCOL));
        assert_eq!(response.extensions, None);
        let request = REQUEST
            .replace("/v1/ws", "/runCase?case=1")
            .replace("Sec-WebSocket-Protocol: songbird.v1\r\n", "");
        let reply = exchange(&AUTOBAHN, &request, 101).await;
        let (response, _) = handshake::parse_response(reply.as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(response.protocol, None);
    }

    #[tokio::test]
    async fn invalid_handshakes_are_rejected_before_switching_protocols() {
        let reply = exchange(
            &SONGBIRD,
            &REQUEST.replace("Version: 13", "Version: 12"),
            426,
        )
        .await;
        assert!(
            reply
                .to_ascii_lowercase()
                .contains("sec-websocket-version: 13\r\n")
        );
        exchange(&SONGBIRD, &REQUEST.replace("/v1/ws", "/v1/ws?x"), 404).await;
        for head in [
            REQUEST.replace("HTTP/1.1", "HTTP/1.0"),
            REQUEST.replace("GET ", "POST "),
            REQUEST.replace("GET ", "HEAD "),
            REQUEST.replace("Host: localhost\r\n", ""),
            REQUEST.replace("keep-alive, Upgrade", "NotUpgrade"),
            REQUEST.replace("websocket", "xwebsocket"),
            REQUEST.replace("dGhlIHNhbXBsZSBub25jZQ==", "AA=="),
            REQUEST.replace("songbird.v1", "SONGBIRD.V1"),
            REQUEST.replace("songbird.v1", "songbird.v1, songbird.v1"),
            REQUEST.replace("songbird.v1", "bad token, songbird.v1"),
            format!("{REQUEST}Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"),
            format!("{REQUEST}Sec-WebSocket-Version: 13\r\n"),
            format!("{REQUEST}Sec-WebSocket-Extensions: bogus; invalid param\r\n"),
            format!("{REQUEST}Content-Length: 1\r\n"),
            format!("{REQUEST}Transfer-Encoding: chunked\r\n"),
        ] {
            exchange(&SONGBIRD, &head, 400).await;
        }
    }

    #[tokio::test]
    async fn bounds_request_bytes_fields_and_handshake_time() {
        let prefix = format!("{REQUEST}X-Pad: ");
        let pad = "a".repeat(MAX_REQUEST_BYTES - prefix.len() - 4);
        exchange(&SONGBIRD, &format!("{prefix}{pad}\r\n"), 101).await;
        exchange(&SONGBIRD, &format!("{prefix}{pad}a\r\n"), 431).await;
        exchange(
            &SONGBIRD,
            &format!("{REQUEST}{}", "X: a\r\n".repeat(27)),
            431,
        )
        .await;
        let (mut client, server) = duplex(512);
        client.write_all(b"GET /v1/ws").await.unwrap();
        let config = ws_config(&SessionConfig::default(), 1024);
        let result = upgrade(server, &SONGBIRD, config, Duration::from_millis(20)).await;
        assert_eq!(result.err(), Some(UpgradeError::Timeout));
    }

    #[tokio::test]
    async fn upgrade_preserves_pipelined_frames_and_rejects_wrong_endpoints() {
        for (path, protocol, expected) in [
            ("/wrong", "songbird.v1", Some(404)),
            ("/v1/ws", "other", Some(400)),
            ("/v1/ws", "other, songbird.v1", None),
        ] {
            let (mut client, server) = duplex(2048);
            let request = format!(
                "GET {path} HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: {protocol}\r\n\r\n"
            );
            let mut data = request.into_bytes();
            data.extend_from_slice(&[0x82, 0x81, 1, 2, 3, 4, 43]);
            client.write_all(&data).await.unwrap();
            let config = ws_config(&SessionConfig::default(), 1024);
            let result = upgrade(server, &SONGBIRD, config, Duration::from_secs(1)).await;
            if let Some(status) = expected {
                assert_eq!(result.err(), Some(UpgradeError::Rejected(status)));
            } else {
                let mut socket = result.unwrap();
                let message = tokio::time::timeout(Duration::from_secs(1), next(&mut socket))
                    .await
                    .unwrap();
                assert!(
                    matches!(message, Some(Ok(Message::Binary(data))) if data.as_ref() == [42])
                );
            }
        }
    }
}
