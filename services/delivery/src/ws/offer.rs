//! WebSocket handshake rules shared by both transports. No socket or executor.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http::{
    HeaderMap, HeaderValue, Method, StatusCode, Version,
    header::{self, HeaderName},
    request::Parts,
};
use sockudo_ws::handshake;

#[derive(Clone, Copy)]
pub(super) enum Endpoint {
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

pub(super) struct Offer {
    pub(super) accept: String,
    pub(super) endpoint: Endpoint,
}

pub(super) struct Rejection(pub(super) StatusCode);

impl Offer {
    pub(super) fn validate(parts: &Parts, endpoint: Endpoint) -> Result<Self, Rejection> {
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

// Shared validation only. The completion driver parses the header directly
// and keeps all socket I/O outside the HTTP server.
#[cfg(feature = "compio-ws")]
pub(crate) fn validate_direct(buf: &[u8]) -> Result<Option<(usize, String)>, u16> {
    let mut slots = [httparse::EMPTY_HEADER; 32];
    let mut req = httparse::Request::new(&mut slots);
    let end = match req.parse(buf) {
        Ok(httparse::Status::Partial) => return Ok(None),
        Ok(httparse::Status::Complete(n)) => n,
        Err(httparse::Error::TooManyHeaders) => return Err(431),
        Err(_) => return Err(400),
    };
    if end > super::MAX_REQUEST_BYTES {
        return Err(431);
    }
    if req.path != Some(songbird_proto::PATH) {
        return Err(404);
    }
    if req.method != Some("GET") || req.version != Some(1) {
        return Err(400);
    }
    let (mut parts, ()) = http::Request::new(()).into_parts();
    for field in req.headers.iter() {
        let key = HeaderName::from_bytes(field.name.as_bytes()).map_err(|_| 400u16)?;
        let value = HeaderValue::from_bytes(field.value).map_err(|_| 400u16)?;
        parts.headers.append(key, value);
    }
    Offer::validate(&parts, Endpoint::Songbird)
        .map(|offer| Some((end, offer.accept)))
        .map_err(|r| r.0.as_u16())
}
