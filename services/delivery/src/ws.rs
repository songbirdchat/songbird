//! WebSocket limits and bounded HTTP upgrade policy shared with Autobahn.

use crate::config::SessionConfig;
use sockudo_ws::handshake;

/// Largest upgrade request accepted (the same bound `sockudo-ws` applies).
pub const MAX_REQUEST_BYTES: usize = 8 * 1024;

/// What an upgrade must ask for.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// Required request path (`None`: any).
    pub path: Option<&'static str>,
    /// Required subprotocol among those offered (`None`: none is selected).
    pub protocol: Option<&'static str>,
}

/// The Songbird endpoint: `/v1/ws`, subprotocol `songbird.v1`.
pub const SONGBIRD: Policy = Policy {
    path: Some(songbird_proto::PATH),
    protocol: Some(songbird_proto::SUBPROTOCOL),
};

/// Why an upgrade failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeError {
    /// The peer went away or the socket failed.
    Io,
    /// Answered with this HTTP status and closed.
    Rejected(u16),
}

/// The WebSocket settings every delivery connection uses (and the Autobahn echo server).
#[must_use]
pub fn ws_config(s: &SessionConfig, max_message: usize) -> sockudo_ws::Config {
    sockudo_ws::Config::builder()
        // Bounded before buffering (invariant 7): a frame or message over the protocol's largest
        // legal message is refused with close 1009 by the WebSocket layer.
        .max_message_size(max_message)
        .max_frame_size(max_message)
        // Ciphertext does not compress; per-connection deflate windows cost memory.
        .compression(sockudo_ws::Compression::Disabled)
        .auto_ping(true)
        .ping_interval(s.ping_interval_secs)
        .pong_timeout(s.idle_timeout_secs.saturating_sub(s.ping_interval_secs))
        .idle_timeout(s.idle_timeout_secs)
        .read_buffer_size(s.read_buffer_bytes)
        .write_coalescing(true)
        .max_backpressure(s.write_buffer_bytes)
        .close_timeout(2)
        .write_buffer_size(s.write_buffer_bytes)
        .build()
}

pub(crate) fn status_line(status: u16) -> &'static [u8] {
    match status {
        404 => b"HTTP/1.1 404 Not Found\r\n",
        426 => b"HTTP/1.1 426 Upgrade Required\r\nSec-WebSocket-Version: 13\r\n",
        431 => b"HTTP/1.1 431 Request Header Fields Too Large\r\n",
        _ => b"HTTP/1.1 400 Bad Request\r\n",
    }
}

pub(crate) fn parse_upgrade(
    buf: &[u8],
    policy: Policy,
) -> Result<Option<(bytes::Bytes, usize)>, u16> {
    let (accept, selected, consumed) = match handshake::parse_request(buf) {
        Ok(None) if buf.len() > MAX_REQUEST_BYTES => return Err(431),
        Ok(None) => return Ok(None),
        Err(sockudo_ws::Error::InvalidHttp("request too large")) => {
            return Err(431);
        }
        Err(sockudo_ws::Error::HandshakeFailed("unsupported WebSocket version")) => {
            return Err(426);
        }
        Err(_) => return Err(400),
        Ok(Some((_, consumed))) if consumed > MAX_REQUEST_BYTES => return Err(431),
        Ok(Some((req, consumed))) => {
            if policy.path.is_some_and(|p| req.path.as_ref() != p) {
                return Err(404);
            }
            let selected = match policy.protocol {
                None => None,
                Some(want) => {
                    let offered = req.protocol.unwrap_or("");
                    if !offered.split(',').any(|p| p.trim() == want) {
                        return Err(400);
                    }
                    Some(want)
                }
            };
            // Extensions are never negotiated (no permessage-deflate).
            (handshake::generate_accept_key(req.key), selected, consumed)
        }
    };
    let response = handshake::build_response(&accept, selected, None);
    Ok(Some((response, consumed)))
}
