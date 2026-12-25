//! Axum handles the HTTP upgrade. The delivery loop owns the WebSocket and
//! uses sockudo-ws directly for framing, heartbeats and batched writes.

use std::future::poll_fn;
use std::pin::Pin;
use std::time::Duration;

use futures_core::Stream as _;
use futures_sink::Sink as _;
use sockudo_ws::{Message, WebSocketStream};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _};

use crate::config::SessionConfig;

mod upgrade;
pub use upgrade::{AUTOBAHN, MAX_REQUEST_BYTES, SONGBIRD, UpgradeError, upgrade};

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
        .write_buffer_size(s.write_buffer_bytes)
        .build()
}

/// The session may cancel `next()` whenever an outbound delivery wins its select.
/// A cancelled write ends the connection. Implementations must preserve read progress.
pub(crate) trait Socket {
    async fn answer_error(&mut self, error: &sockudo_ws::Error);
    async fn next(&mut self) -> Option<sockudo_ws::Result<Message>>;
    async fn feed(&mut self, msg: Message) -> sockudo_ws::Result<()>;
    async fn flush(&mut self) -> sockudo_ws::Result<()>;
    async fn close(&mut self, code: u16, reason: &str) -> sockudo_ws::Result<()>;
}

impl<S: AsyncRead + AsyncWrite + Unpin> Socket for WebSocketStream<S> {
    async fn answer_error(&mut self, error: &sockudo_ws::Error) {
        answer_error(self, error).await;
    }
    async fn next(&mut self) -> Option<sockudo_ws::Result<Message>> {
        next(self).await
    }
    async fn feed(&mut self, msg: Message) -> sockudo_ws::Result<()> {
        feed(self, msg).await
    }
    async fn flush(&mut self) -> sockudo_ws::Result<()> {
        flush(self).await
    }
    async fn close(&mut self, code: u16, reason: &str) -> sockudo_ws::Result<()> {
        WebSocketStream::close(self, code, reason).await
    }
}

/// Sockudo 3.2 marks the stream terminal before returning a parse error.
/// Send the unmasked server Close directly on the transport, after the read
/// wins selection. A terminal error ends the connection even if writing fails.
#[cold]
pub async fn answer_error<S: AsyncRead + AsyncWrite + Unpin>(
    socket: &mut WebSocketStream<S>,
    error: &sockudo_ws::Error,
) {
    use sockudo_ws::Error;
    let code: u16 = match error {
        Error::MessageTooLarge | Error::FrameTooLarge => 1009,
        Error::InvalidUtf8 => 1007,
        Error::InvalidFrame(_) | Error::Protocol(_) | Error::InvalidCloseCode(_) => 1002,
        _ => return,
    };
    let [hi, lo] = code.to_be_bytes();
    let stream = socket.get_mut();
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        let _ = stream.write_all(&[0x88, 2, hi, lo]).await;
        let _ = stream.shutdown().await;
    })
    .await;
}

/// Next message; cancel-safe (state lives in the stream).
pub async fn next<S>(ws: &mut WebSocketStream<S>) -> Option<sockudo_ws::Result<Message>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    poll_fn(|cx| Pin::new(&mut *ws).poll_next(cx)).await
}

/// Queues a message; writes only when the coalescing buffer is past its high-water mark.
pub async fn feed<S>(ws: &mut WebSocketStream<S>, msg: Message) -> sockudo_ws::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    poll_fn(|cx| Pin::new(&mut *ws).poll_ready(cx)).await?;
    Pin::new(&mut *ws).start_send(msg)
}

/// Writes everything queued (one vectored write when possible).
pub async fn flush<S>(ws: &mut WebSocketStream<S>) -> sockudo_ws::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    poll_fn(|cx| Pin::new(&mut *ws).poll_flush(cx)).await
}
