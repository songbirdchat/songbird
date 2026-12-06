//! The content relay (D-0222, PROTOCOL §1.4): how apps fetch a link's page for its preview
//! without the site seeing their address, in the style of Signal's content proxy.
//!
//! Per connection:
//! 1. Accept TCP; over [`Limits::max_connections`](crate::config::Limits) the socket is closed.
//! 2. Complete the outer TLS handshake (the relay's own certificate) and read one
//!    `CONNECT <host>:443 HTTP/1.1` request, both within `handshake_timeout_secs`.
//! 3. Refuse anything but a DNS name on port 443. Resolve it, and refuse it unless every address
//!    it resolves to is a public one: the relay never reaches its own network, loopback, private,
//!    link-local, shared or reserved ranges (no server-side request forgery). Connect to one of
//!    those addresses (so a second lookup can't move the connection elsewhere).
//! 4. Answer `200`, then copy bytes both ways: the app's TLS session runs end to end with the
//!    site, which the relay can't read. A tunnel ends after `content.max_tunnel_secs` or
//!    `content.max_tunnel_bytes`, whichever comes first: previews are small.
//!
//! The relay sees the host name and nothing else of what is fetched; the site sees the relay's
//! address, never the app's. Nothing is logged or stored.

use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;

use crate::config::ProxyConfig;
use crate::sni::validate_host;

/// Pause after a failed `accept` before trying again.
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(50);
/// Largest `CONNECT` request accepted, headers included.
pub const MAX_REQUEST: usize = 1024;
/// The only port a tunnel may reach: sites' HTTPS.
pub const PORT: u16 = 443;

/// Why a request is refused, and the status the app is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Not a well-formed `CONNECT host:443` request: `400`.
    Malformed,
    /// A destination the relay won't reach (an IP literal, another port, a name that resolves to
    /// a non-public address): `403`.
    Forbidden,
    /// The site couldn't be reached: `502`.
    Unreachable,
}

impl Refusal {
    fn answer(self) -> &'static [u8] {
        match self {
            Self::Malformed => b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n",
            Self::Forbidden => b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n",
            Self::Unreachable => b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n",
        }
    }
}

/// The host of a `CONNECT` request (lowercase), from its bytes up to the blank line.
///
/// # Errors
/// [`Refusal::Malformed`] for anything but `CONNECT <authority> HTTP/1.1` with an authority of
/// a DNS name and a port; [`Refusal::Forbidden`] for an IP literal or a port other than 443.
pub fn parse_connect(request: &[u8]) -> Result<String, Refusal> {
    let text = std::str::from_utf8(request).map_err(|_| Refusal::Malformed)?;
    let head = text.strip_suffix("\r\n\r\n").ok_or(Refusal::Malformed)?;
    let mut lines = head.split("\r\n");
    let line = lines.next().ok_or(Refusal::Malformed)?;
    let mut parts = line.split(' ');
    let (Some("CONNECT"), Some(authority), Some("HTTP/1.1"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(Refusal::Malformed);
    };
    // Headers are allowed (Host, for one) and ignored; each must at least look like one.
    if !lines.all(|h| {
        h.split_once(':')
            .is_some_and(|(n, _)| !n.is_empty() && !n.contains(' '))
    }) {
        return Err(Refusal::Malformed);
    }
    if authority.starts_with('[') {
        return Err(Refusal::Forbidden); // an IPv6 literal
    }
    let (host, port) = authority.rsplit_once(':').ok_or(Refusal::Malformed)?;
    let port: u16 = port.parse().map_err(|_| Refusal::Malformed)?;
    if port != PORT || host.parse::<IpAddr>().is_ok() {
        return Err(Refusal::Forbidden);
    }
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    // A name with no dot (`localhost`, a LAN machine) or a name the relay's own network
    // answers for is never a site's.
    if validate_host(host.as_bytes()).is_err()
        || !host.contains('.')
        || host.rsplit('.').next().is_some_and(|tld| {
            matches!(
                tld,
                "localhost" | "local" | "internal" | "lan" | "home" | "arpa"
            )
        })
    {
        return Err(Refusal::Forbidden);
    }
    Ok(host)
}

/// Whether `ip` is a public unicast address: what a tunnel may reach.
#[must_use]
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => is_public_v4(a),
        IpAddr::V6(a) => is_public_v6(a),
    }
}

fn is_public_v4(a: Ipv4Addr) -> bool {
    let [o0, o1, o2, _] = a.octets();
    !(a.is_unspecified()
        || a.is_loopback()
        || a.is_private()
        || a.is_link_local()
        || a.is_broadcast()
        || a.is_documentation()
        || a.is_multicast()
        || o0 == 0 // "this network"
        || (o0 == 100 && (o1 & 0xc0) == 64) // shared address space (CGNAT), 100.64.0.0/10
        || (o0 == 192 && o1 == 0 && o2 == 0) // IETF protocol assignments
        || (o0 == 198 && (o1 & 0xfe) == 18) // benchmarking, 198.18.0.0/15
        || o0 >= 240) // reserved
}

fn is_public_v6(a: Ipv6Addr) -> bool {
    if let Some(v4) = a.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let s = a.segments();
    // NAT64 (64:ff9b::/96) carries an IPv4 address: judge that.
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        let [a0, a1] = s[6].to_be_bytes();
        let [a2, a3] = s[7].to_be_bytes();
        return is_public_v4(Ipv4Addr::new(a0, a1, a2, a3));
    }
    // Global unicast only (2000::/3), less documentation (2001:db8::/32), ORCHID and the
    // 6to4/Teredo relays that lead back into IPv4 ranges.
    (s[0] & 0xe000) == 0x2000
        && !(s[0] == 0x2001 && s[1] == 0x0db8)
        && !(s[0] == 0x2001 && s[1] < 0x0200) // 2001::/23: Teredo, benchmarking, ORCHID
        && s[0] != 0x2002 // 6to4
}

/// A running content relay.
pub struct ContentRelay {
    config: ProxyConfig,
    acceptor: TlsAcceptor,
    permits: Arc<Semaphore>,
    private: bool,
}

impl std::fmt::Debug for ContentRelay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContentRelay")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl ContentRelay {
    /// A content relay for `config`, with `acceptor` for the outer TLS.
    #[must_use]
    pub fn new(config: ProxyConfig, acceptor: TlsAcceptor) -> Self {
        let permits = Arc::new(Semaphore::new(config.limits.max_connections));
        Self {
            config,
            acceptor,
            permits,
            private: false,
        }
    }

    /// Lets tunnels reach private and loopback addresses, and IP literals: for tests that run
    /// a site on this machine, never a deployment (no configuration turns it on).
    #[must_use]
    pub fn reaching_private_addresses_for_tests(mut self) -> Self {
        self.private = true;
        self
    }

    /// Accepts connections until `shutdown` completes, then waits up to `drain` for open
    /// tunnels.
    pub async fn serve(
        self: Arc<Self>,
        listener: TcpListener,
        shutdown: impl Future<Output = ()>,
        drain: Duration,
    ) {
        tokio::pin!(shutdown);
        loop {
            let accepted = tokio::select! {
                () = &mut shutdown => break,
                a = listener.accept() => a,
            };
            let Ok((tcp, _)) = accepted else {
                tokio::select! {
                    () = &mut shutdown => break,
                    () = tokio::time::sleep(ACCEPT_ERROR_BACKOFF) => {}
                }
                continue;
            };
            let Ok(permit) = Arc::clone(&self.permits).try_acquire_owned() else {
                continue;
            };
            let relay = Arc::clone(&self);
            tokio::spawn(async move {
                // Every failure ends the same way: the socket closes. Nothing is logged.
                let _ = relay.handle(tcp).await;
                drop(permit);
            });
        }
        drop(listener);
        let all = u32::try_from(self.config.limits.max_connections).unwrap_or(u32::MAX);
        let _ = timeout(drain, self.permits.acquire_many(all)).await;
    }

    async fn handle(&self, tcp: TcpStream) -> io::Result<()> {
        let limits = &self.config.limits;
        tcp.set_nodelay(true)?;
        let handshake = async {
            let mut tls = self.acceptor.accept(tcp).await?;
            let mut buf = [0u8; MAX_REQUEST];
            let mut filled = 0usize;
            // Byte by byte up to the blank line, so nothing after it (the app's ClientHello)
            // is read here.
            loop {
                let Some(slot) = buf.get_mut(filled..=filled) else {
                    return Ok((tls, Err(Refusal::Malformed)));
                };
                if tls.read(slot).await? == 0 {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
                }
                filled += 1;
                if buf.get(..filled).is_some_and(|b| b.ends_with(b"\r\n\r\n")) {
                    let request = buf.get(..filled).unwrap_or_default();
                    return Ok((tls, self.parse(request)));
                }
            }
        };
        let (mut client, host) = timeout(
            Duration::from_secs(limits.handshake_timeout_secs),
            handshake,
        )
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
        let up = match host {
            Ok(host) => self.connect(&host).await,
            Err(r) => Err(r),
        };
        let up = match up {
            Ok(up) => up,
            Err(refusal) => {
                client.write_all(refusal.answer()).await?;
                client.shutdown().await?;
                return Ok(());
            }
        };
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        client.flush().await?;
        let content = &self.config.content;
        let budget = Arc::new(AtomicU64::new(content.max_tunnel_bytes));
        let mut a = Capped {
            inner: client,
            left: Arc::clone(&budget),
        };
        let mut b = Capped {
            inner: up,
            left: budget,
        };
        // Lifetime and size bound every tunnel; either ending closes both sides.
        let _ = timeout(
            Duration::from_secs(content.max_tunnel_secs),
            tokio::io::copy_bidirectional(&mut a, &mut b),
        )
        .await;
        Ok(())
    }

    fn parse(&self, request: &[u8]) -> Result<String, Refusal> {
        match parse_connect(request) {
            Err(Refusal::Forbidden) if self.private => {
                // Tests: an IP literal or a dotless name on port 443 or any port.
                let text = std::str::from_utf8(request).map_err(|_| Refusal::Malformed)?;
                let authority = text.split(' ').nth(1).ok_or(Refusal::Malformed)?.to_owned();
                Ok(authority)
            }
            other => other.map(|h| format!("{h}:{PORT}")),
        }
    }

    /// A connection to `authority` (`host:443`), only to public addresses.
    async fn connect(&self, authority: &str) -> Result<TcpStream, Refusal> {
        let limits = &self.config.limits;
        let deadline = Duration::from_secs(limits.connect_timeout_secs);
        let addrs: Vec<SocketAddr> = timeout(deadline, tokio::net::lookup_host(authority))
            .await
            .map_err(|_| Refusal::Unreachable)?
            .map_err(|_| Refusal::Unreachable)?
            .take(16)
            .collect();
        if addrs.is_empty() {
            return Err(Refusal::Unreachable);
        }
        // Every address must be public: a name that also points inside isn't reached at all.
        if !self.private && !addrs.iter().all(|a| is_public(a.ip())) {
            return Err(Refusal::Forbidden);
        }
        for addr in addrs {
            if let Ok(Ok(up)) = timeout(deadline, TcpStream::connect(addr)).await {
                let _ = up.set_nodelay(true);
                return Ok(up);
            }
        }
        Err(Refusal::Unreachable)
    }
}

/// A stream whose reads draw on a budget shared by both directions; an empty budget reads as
/// the end.
struct Capped<S> {
    inner: S,
    left: Arc<AtomicU64>,
}

impl<S: AsyncRead + Unpin> AsyncRead for Capped<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.left.load(Ordering::Relaxed) == 0 {
            return Poll::Ready(Ok(()));
        }
        let before = buf.filled().len();
        let r = Pin::new(&mut this.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = r {
            let n = u64::try_from(buf.filled().len().saturating_sub(before)).unwrap_or(u64::MAX);
            let _ = this
                .left
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |l| {
                    Some(l.saturating_sub(n))
                });
        }
        r
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Capped<S> {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, b: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, b)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_site_on_443_is_asked_for() {
        let ok = |r: &str| parse_connect(r.as_bytes());
        assert_eq!(
            ok("CONNECT Example.COM:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n"),
            Ok("example.com".into())
        );
        assert_eq!(
            ok("CONNECT news.example.org.:443 HTTP/1.1\r\n\r\n"),
            Ok("news.example.org".into())
        );
        for (bad, why) in [
            (
                "CONNECT example.com:80 HTTP/1.1\r\n\r\n",
                Refusal::Forbidden,
            ),
            (
                "CONNECT 93.184.216.34:443 HTTP/1.1\r\n\r\n",
                Refusal::Forbidden,
            ),
            (
                "CONNECT [2606:2800::1]:443 HTTP/1.1\r\n\r\n",
                Refusal::Forbidden,
            ),
            ("CONNECT localhost:443 HTTP/1.1\r\n\r\n", Refusal::Forbidden),
            (
                "CONNECT printer.local:443 HTTP/1.1\r\n\r\n",
                Refusal::Forbidden,
            ),
            (
                "CONNECT db.songbird.internal:443 HTTP/1.1\r\n\r\n",
                Refusal::Forbidden,
            ),
            (
                "CONNECT ex_ample.com:443 HTTP/1.1\r\n\r\n",
                Refusal::Forbidden,
            ),
            ("GET / HTTP/1.1\r\n\r\n", Refusal::Malformed),
            (
                "CONNECT example.com:443 HTTP/1.0\r\n\r\n",
                Refusal::Malformed,
            ),
            ("CONNECT example.com:443 HTTP/1.1\r\n", Refusal::Malformed),
            ("CONNECT example.com HTTP/1.1\r\n\r\n", Refusal::Malformed),
            (
                "CONNECT example.com:443 HTTP/1.1\r\nbad header\r\n\r\n",
                Refusal::Malformed,
            ),
        ] {
            assert_eq!(ok(bad), Err(why), "{bad:?}");
        }
    }

    #[test]
    fn tunnels_reach_public_addresses_alone() {
        for public in [
            "93.184.216.34",
            "1.1.1.1",
            "2606:4700:4700::1111",
            "64:ff9b::808:808",
        ] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
        for inside in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254", // cloud metadata
            "100.64.0.1",
            "0.0.0.0",
            "192.0.0.8",
            "198.18.0.1",
            "203.0.113.5",
            "224.0.0.1",
            "255.255.255.255",
            "240.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "2001:db8::1",
            "2002:c0a8:101::1",
            "2001::1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
        ] {
            assert!(!is_public(inside.parse().unwrap()), "{inside}");
        }
    }
}
