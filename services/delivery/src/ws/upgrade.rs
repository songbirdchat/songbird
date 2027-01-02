//! HTTP/1 upgrade routes and validation shared by delivery and Autobahn.

use std::sync::{
    LazyLock,
    atomic::{AtomicU16, Ordering},
};
use std::time::Duration;

use super::offer::{Endpoint, Offer, Rejection};
use axum::{
    Router,
    extract::FromRequestParts,
    http::{HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::get,
};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use sockudo_ws::{Role, WebSocketStream};
use tokio::io::{AsyncRead, AsyncWrite};
use tower_service::Service as _;

use super::{MAX_REQUEST_BYTES, UpgradeError};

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

impl FromRequestParts<Endpoint> for Offer {
    type Rejection = Rejection;

    fn from_request_parts(
        parts: &mut Parts,
        endpoint: &Endpoint,
    ) -> impl Future<Output = Result<Self, Rejection>> {
        std::future::ready(Self::validate(parts, *endpoint))
    }
}

impl IntoResponse for Rejection {
    fn into_response(self) -> Response {
        if self.0 == StatusCode::UPGRADE_REQUIRED {
            return (self.0, [(header::SEC_WEBSOCKET_VERSION, "13")]).into_response();
        }
        self.0.into_response()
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
    #[cfg(feature = "compio-ws")]
    use crate::ws::validate_direct;
    use crate::ws::{Message, SessionConfig, next, ws_config};
    use sockudo_ws::handshake;
    use tokio::io::{AsyncWriteExt as _, duplex};

    const REQUEST: &str = concat!(
        "GET /v1/ws HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n",
        "Connection: keep-alive, Upgrade\r\n",
        "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
        "Sec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: songbird.v1\r\n",
    );

    #[cfg(feature = "compio-ws")]
    #[test]
    fn direct_upgrade_preserves_pipelined_bytes() {
        assert_eq!(validate_direct(REQUEST.as_bytes()), Ok(None));
        let mut buf = format!("{REQUEST}\r\n").into_bytes();
        let end = buf.len();
        buf.extend_from_slice(b"\x82\x80\x00\x01\x02\x03");
        assert_eq!(
            validate_direct(&buf),
            Ok(Some((end, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=".into())))
        );
    }

    async fn exchange(routes: &Router, head: &str, expected: u16) -> String {
        use tokio::io::AsyncReadExt as _;
        #[cfg(feature = "compio-ws")]
        if std::ptr::eq(routes, &raw const *SONGBIRD) {
            let input = format!("{head}\r\n");
            let status = validate_direct(input.as_bytes()).map_or_else(
                |e| e,
                |parsed| {
                    assert!(parsed.is_some());
                    101
                },
            );
            assert_eq!(status, expected, "direct upgrade for {head:?}");
        }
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
