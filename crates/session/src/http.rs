//! The core's one HTTP client (PHX-plan.md; LOCK-plan.md question 2): hyper over rustls on
//! aws-lc-rs, for all of the app's API traffic.
//!
//! - **One code path** on every platform: the NSH app used `NSURLSession` on Apple and its own
//!   stack elsewhere. Nothing can reach a system HTTP cache, because there is none (D-0188 had
//!   to turn Apple's `URLCache` off by hand).
//! - **TLS** is rustls with aws-lc-rs and Mozilla's roots (`songbird_client::web_tls`), never
//!   OpenSSL. Plain HTTP goes only to this machine (development).
//! - **Connections are kept** for reuse, a few per origin, for [`IDLE`]. A request that never
//!   left on a kept connection the server had closed goes again on a new one; anything else is
//!   the caller's to repeat.
//! - **The proxy** (PROTOCOL §1.1, D-0164): with one set, requests to Songbird's own hosts go
//!   through it (TLS to the proxy, the server's own TLS inside), never around it.
//! - **Unlinked requests** ([`Request::unlinked`]: sealed sends and presence, D-0330) share
//!   nothing with the device's own: each goes on a connection of its own, closed after its
//!   answer, with TLS session resumption off (a resumed session's ticket would tie it to the
//!   connection that got the ticket). The server still sees the IP address and the time.
//! - **A burst** ([`Request::burst`]: sealed message sends, D-0332) is unlinked too, but sends
//!   using the same access key in quick succession share one such connection: it is kept for [`BURST_IDLE`]
//!   after a send and at most [`BURST_LIFE`] in all, only one at a time, and dropped whenever the
//!   network changes or the app goes away ([`Http::end_burst`]). It saves the sends after the
//!   first a TCP and a TLS handshake; they were already tied together by address and time.
//! - **Every request runs on the core's runtime** and has a deadline, so a connection that died
//!   without a word can't hold a caller for the system's idle limit.
//! - **Bodies go in frames** of [`FRAME`] bytes, so an upload can say how much has gone
//!   ([`Request::on_progress`], GAP-24).

use std::collections::{HashMap, VecDeque};
use std::sync::Weak;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use http_body_util::{BodyExt as _, Limited};
use hyper::client::conn::http1::{self, SendRequest};
use hyper_util::rt::TokioIo;
use songbird_client::https::{ProxyHttpError, Tunnel};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::runtime::Handle;

use crate::endpoint::{EndpointError, parse_url};

/// How long a kept connection may sit unused before it is closed rather than reused.
pub(crate) const IDLE: Duration = Duration::from_secs(30);
/// How long a burst connection may sit unused (D-0332): below the api's 10 s header timeout,
/// so the server never closes it first.
pub(crate) const BURST_IDLE: Duration = if cfg!(test) {
    Duration::from_millis(400)
} else {
    Duration::from_secs(8)
};
/// How long a burst connection may live in all (D-0332).
pub(crate) const BURST_LIFE: Duration = if cfg!(test) {
    Duration::from_millis(1_200)
} else {
    Duration::from_secs(60)
};

/// Whether a connection kept at `wall` (the wall clock) is still young enough to reuse: the
/// wall clock goes on while the computer sleeps. A clock set back counts as fresh.
/// A kept connection, with when it was kept by the steady and the wall clock.
type Kept = (Sender, Instant, SystemTime);

fn fresh(wall: SystemTime) -> bool {
    SystemTime::now()
        .duration_since(wall)
        .map_or(true, |d| d < IDLE)
}
/// Kept connections per origin.
const KEEP_PER_ORIGIN: usize = 4;
/// The most of a body handed to the connection at once.
const FRAME: usize = 64 * 1024;

/// Told how many of a request body's bytes have gone, as they go.
pub(crate) type Progress = Arc<dyn Fn(u64) + Send + Sync>;
/// The most a response body may hold (an attachment's largest padded ciphertext and then some).
pub(crate) const MAX_BODY: usize = songbird_client::https::MAX_BODY;
/// TCP connect and TLS handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long an answer may go without a byte before it counts as stalled: a dead transfer
/// fails here, where a request's own deadline (sized for the largest body, up to a day and a
/// half for a 2 GiB file) would keep it spinning. The answer's head gets as long once a small
/// request is sent; a large upload's head waits for its body, so only its deadline applies.
const STALL: Duration = if cfg!(test) {
    Duration::from_millis(600)
} else {
    Duration::from_secs(45)
};
/// Up to this much request body, the answer's head must start within [`STALL`].
const SMALL_REQUEST: usize = 64 * 1024;

/// One request.
#[derive(Clone, Default)]
pub struct Request {
    /// Optional response limit for small API reads, including legacy JSON.
    pub(crate) response_limit: Option<usize>,
    /// `GET`, `POST`, `PUT`, `DELETE`, …
    pub method: String,
    /// The absolute URL.
    pub url: String,
    /// Headers, in order (a `host` header is set from the URL).
    pub headers: Vec<(String, String)>,
    /// The body (empty for none).
    pub body: Vec<u8>,
    /// Told as the body goes ([`Self::on_progress`]).
    pub(crate) progress: Option<Progress>,
    /// On a connection of its own, with no TLS resumption ([`Self::unlinked`]).
    pub(crate) unlinked: bool,
    /// Unlinked, on the burst connection ([`Self::burst`]).
    pub(crate) burst: bool,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // URLs carry ids and headers carry signatures: neither goes to logs.
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("body_len", &self.body.len())
            .field("unlinked", &self.unlinked)
            .field("burst", &self.burst)
            .finish_non_exhaustive()
    }
}

impl Request {
    /// A request with no headers or body.
    #[must_use]
    pub fn new(method: &str, url: impl Into<String>) -> Self {
        Self {
            method: method.to_owned(),
            url: url.into(),
            ..Self::default()
        }
    }

    /// Adds a header.
    #[must_use]
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    /// Sets the body, with its `content-length`.
    #[must_use]
    pub fn body(mut self, body: Vec<u8>) -> Self {
        self.headers
            .push(("content-length".into(), body.len().to_string()));
        self.body = body;
        self
    }

    /// Tells `progress` how many of the body's bytes have gone to the connection, as they go
    /// (through a proxy: all of them once the answer is in).
    #[must_use]
    pub(crate) fn on_progress(mut self, progress: Progress) -> Self {
        self.progress = Some(progress);
        self
    }

    /// Sends this request so that nothing ties it to the device's other requests (D-0330): a
    /// new connection, never reused or kept, whose TLS session resumes none and leaves none to
    /// resume. For what the server must not attribute to this device (sealed sends, presence),
    /// which carries no device signature either.
    #[must_use]
    pub fn unlinked(mut self) -> Self {
        self.unlinked = true;
        self
    }

    // Never pool an unidentified request without exactly one scope. Hash the header
    // locally so the idle slot need not retain the bearer credential.
    fn burst_scope(&self) -> Option<aws_lc_rs::digest::Digest> {
        use aws_lc_rs::digest::{SHA256, digest};
        if !self.burst || !self.unlinked {
            return None;
        }
        let mut keys = self
            .headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("unidentified-access-key"));
        let (_, key) = keys.next()?;
        (key.len() == 32 && keys.next().is_none()).then(|| digest(&SHA256, key.as_bytes()))
    }

    /// [`Self::unlinked`], but on the burst connection when one is open and young enough
    /// (D-0332): sealed message sends, which come in bursts while someone chats. Nothing else
    /// uses that connection, and through a proxy each request still gets its own.
    #[must_use]
    pub fn burst(mut self) -> Self {
        self.unlinked = true;
        self.burst = true;
        self
    }
}

// Only idle senders count against this limit. A concurrent send never waits for a slot.
const BURST_SLOTS: usize = if cfg!(feature = "sealed-pool") { 4 } else { 1 };
type Slots = Mutex<VecDeque<Burst>>;

/// Lifecycle events invalidate in-flight leases and drain each client's own idle senders.
/// Clients sharing these events never share a socket, even for the same key and origin.
#[derive(Default)]
pub(crate) struct BurstLifecycle {
    generation: AtomicU64,
    clients: Mutex<Vec<Weak<Slots>>>,
}

impl BurstLifecycle {
    fn register(&self, slots: &Arc<Slots>) {
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);
        clients.retain(|client| client.strong_count() > 0);
        clients.push(Arc::downgrade(slots));
    }
}

// One timer per idle slot. Taking or evicting the slot cancels the timer.
struct Expiry(tokio::task::AbortHandle);

impl Drop for Expiry {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The burst connection (D-0332), with when it was opened and last used, by both clocks (the
/// wall clock goes on while the computer sleeps), and the generation it belongs to.
struct Burst {
    origin: Origin,
    sender: Sender,
    lease: Lease,
    _expiry: Expiry,
    used: (Instant, SystemTime),
}

#[derive(Clone, Copy)]
struct Lease {
    born: (Instant, SystemTime),
    lifetime: Duration,
    scope: aws_lc_rs::digest::Digest,
    generation: u64,
}

impl Burst {
    fn matches(&self, origin: &Origin, scope: aws_lc_rs::digest::Digest) -> bool {
        self.origin == *origin
            && aws_lc_rs::constant_time::verify_slices_are_equal(
                self.lease.scope.as_ref(),
                scope.as_ref(),
            )
            .is_ok()
    }

    fn fresh(&self) -> bool {
        let within = |at: &(Instant, SystemTime), limit: Duration| {
            at.0.elapsed() < limit
                && SystemTime::now()
                    .duration_since(at.1)
                    .map_or(true, |d| d < limit)
        };
        !self.sender.is_closed()
            && within(&self.used, BURST_IDLE)
            && within(&self.lease.born, self.lease.lifetime)
    }
}

/// Where a connection goes after its answer.
#[derive(Clone, Copy)]
enum After {
    /// Closed (unlinked).
    Close,
    /// Kept for reuse.
    Keep,
    /// Back as the burst connection, opened at this time.
    Burst(Lease),
}

/// A request body handed over in frames of [`FRAME`], counted as each goes.
struct Counted {
    data: Bytes,
    at: usize,
    progress: Option<Progress>,
}

impl hyper::body::Body for Counted {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Bytes>, Self::Error>>> {
        let this = self.get_mut();
        if this.at >= this.data.len() {
            return std::task::Poll::Ready(None);
        }
        let end = (this.at + FRAME).min(this.data.len());
        let frame = this.data.slice(this.at..end);
        this.at = end;
        if let Some(p) = &this.progress {
            p(u64::try_from(end).unwrap_or(u64::MAX));
        }
        std::task::Poll::Ready(Some(Ok(hyper::body::Frame::data(frame))))
    }

    fn is_end_stream(&self) -> bool {
        self.at >= self.data.len()
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        hyper::body::SizeHint::with_exact(
            u64::try_from(self.data.len() - self.at).unwrap_or(u64::MAX),
        )
    }
}

/// One response.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Response {
    /// The status code.
    pub status: u16,
    /// Headers, names lowercase, in order.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Response")
            .field("status", &self.status)
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

impl Response {
    /// A header's value.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Why a request failed. None carries a URL, a header or a body.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum HttpError {
    /// The URL isn't one this client may reach.
    #[error("{0}")]
    Url(#[from] EndpointError),
    /// The server couldn't be reached.
    #[error("the server couldn't be reached")]
    Connect,
    /// The TLS handshake failed (a certificate not trusted, or not for this host).
    #[error("a secure connection couldn't be made")]
    Tls,
    /// The request failed on the way.
    #[error("the request failed")]
    Request,
    /// The answer was larger than the most a body may hold (an attachment's largest).
    #[error("the answer was too large")]
    TooLarge,
    /// No answer within the deadline.
    #[error("the server didn't answer in time")]
    Timeout,
    /// Through the proxy.
    #[error("through the proxy: {0}")]
    Proxy(ProxyHttpError),
    /// The core is stopping.
    #[error("the core is stopping")]
    Stopped,
}

type Sender = SendRequest<Counted>;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Origin {
    tls: bool,
    host: String,
    port: u16,
}

impl Origin {
    /// The `host` header: the port only when it isn't the scheme's own.
    fn authority(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == if self.tls { 443 } else { 80 } {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }
}

struct Inner {
    handle: Handle,
    tls: Arc<rustls::ClientConfig>,
    /// `tls` with session resumption off, for unlinked requests.
    unlinked_tls: Arc<rustls::ClientConfig>,
    /// Kept connections, with when each was kept by both clocks: `Instant` stops while the
    /// computer sleeps (macOS), the wall clock doesn't, so one kept before a sleep is never
    /// reused after it (the server has long closed it, and the request would wait out its
    /// timeout instead of failing at once).
    idle: Mutex<HashMap<Origin, Vec<Kept>>>,
    proxy: Option<(Tunnel, Vec<String>)>,
    /// The proxy route with resumption off in both sessions, for unlinked requests.
    unlinked_proxy: Option<Tunnel>,
    /// Least recently used first.
    bursts: Arc<Slots>,
    lifecycle: Arc<BurstLifecycle>,
    /// Where what crosses the network is counted (network usage), when it is.
    traffic: Option<Arc<crate::usage::Traffic>>,
}

/// The HTTP client. Cheap to clone; clones share kept connections.
#[derive(Clone)]
pub struct Http {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Http {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Http")
            .field("proxy", &self.inner.proxy.is_some())
            .finish_non_exhaustive()
    }
}

/// `c` with TLS session resumption off: no ticket or session ID offered, none stored. Clones of
/// a config share its session store, so the store is replaced, not merely left unused.
#[must_use]
pub(crate) fn without_resumption(c: &rustls::ClientConfig) -> Arc<rustls::ClientConfig> {
    let mut c = c.clone();
    c.resumption = rustls::client::Resumption::disabled();
    Arc::new(c)
}

/// TLS settings for HTTP: `base` (rustls on aws-lc-rs) offering HTTP/1.1.
#[must_use]
pub(crate) fn http_tls(base: &rustls::ClientConfig) -> Arc<rustls::ClientConfig> {
    let mut c = base.clone();
    c.alpn_protocols = vec![b"http/1.1".to_vec()];
    Arc::new(c)
}

impl Http {
    /// A client running its requests on `handle`, with `tls` for HTTPS and, when set, the
    /// proxy for `own_hosts`.
    #[must_use]
    pub fn new(
        handle: Handle,
        tls: Arc<rustls::ClientConfig>,
        proxy: Option<(Tunnel, Vec<String>)>,
    ) -> Self {
        let unlinked_tls = without_resumption(&tls);
        let unlinked_proxy = proxy.as_ref().map(|(t, _)| {
            let mut t = t.clone();
            t.inner = without_resumption(&t.inner);
            t.proxy.tls = without_resumption(&t.proxy.tls);
            t
        });
        Self {
            inner: Arc::new(Inner {
                handle,
                tls,
                unlinked_tls,
                idle: Mutex::new(HashMap::new()),
                proxy,
                unlinked_proxy,
                bursts: Arc::default(),
                lifecycle: Arc::default(),
                traffic: None,
            }),
        }
    }

    /// This client, counting what it sends and receives into `traffic` (network usage). Called
    /// as it's made, before it has a clone.
    #[must_use]
    pub(crate) fn counting(mut self, traffic: Arc<crate::usage::Traffic>) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.traffic = Some(traffic);
        }
        self
    }

    /// Bind to the core's lifecycle before cloning this client.
    #[must_use]
    pub(crate) fn bursts_end_with(mut self, lifecycle: Arc<BurstLifecycle>) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            lifecycle.register(&inner.bursts);
            inner.lifecycle = lifecycle;
        }
        self
    }

    /// Ends all sealed bursts now, including those of a standalone client.
    pub fn end_burst(&self) {
        end_bursts(&self.inner.lifecycle);
        self.inner
            .bursts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Sends `req` and reads the whole answer, within `deadline`. Runs on the core's runtime,
    /// whoever awaits it.
    ///
    /// # Errors
    /// [`HttpError`].
    pub async fn send(&self, req: Request, deadline: Duration) -> Result<Response, HttpError> {
        let inner = Arc::clone(&self.inner);
        let counted = self
            .inner
            .traffic
            .clone()
            .map(|t| (t, crate::usage::lane_of(&req.url), req.body.len()));
        let work = async move {
            let r = tokio::time::timeout(deadline, inner.send(req))
                .await
                .map_err(|_| HttpError::Timeout)?;
            if let (Some((traffic, lane, out)), Ok(answer)) = (&counted, &r) {
                traffic.count(
                    *lane,
                    out + crate::usage::HTTP_HEADERS,
                    answer.body.len() + crate::usage::HTTP_HEADERS,
                );
            }
            r
        };
        self.inner
            .handle
            .spawn(work)
            .await
            .map_err(|_| HttpError::Stopped)?
    }

    /// Connections kept for reuse now (tests).
    #[cfg(test)]
    fn kept(&self) -> usize {
        self.inner
            .idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(Vec::len)
            .sum()
    }
}

impl Inner {
    async fn send(&self, req: Request) -> Result<Response, HttpError> {
        let (tls, host, port, path) = parse_url(&req.url)?;
        if let Some((tunnel, own)) = &self.proxy
            && own.contains(&host)
        {
            // The tunnel makes a connection per request; unlinked, its sessions resume none.
            let tunnel = match (&self.unlinked_proxy, req.unlinked) {
                (Some(t), true) => t,
                _ => tunnel,
            };
            let len = u64::try_from(req.body.len()).unwrap_or(u64::MAX);
            let r = tunnel
                .request_bounded(
                    &req.method,
                    &req.url,
                    &req.headers,
                    req.body,
                    false,
                    req.response_limit.unwrap_or(MAX_BODY),
                )
                .await
                .map_err(HttpError::Proxy)?;
            if let Some(p) = &req.progress {
                p(len);
            }
            return Ok(Response {
                status: r.status,
                headers: r.headers,
                body: r.body,
            });
        }
        let origin = Origin { tls, host, port };
        let scope = req.burst_scope();
        let generation = self.lifecycle.generation.load(AtomicOrdering::Acquire);
        if let Some(key) = scope
            && let Some((mut sender, lease)) = self.take_burst(&origin, generation, key)
            && sender.ready().await.is_ok()
            && generation == self.lifecycle.generation.load(AtomicOrdering::Acquire)
        {
            match self
                .exchange(sender, &origin, &path, &req, After::Burst(lease))
                .await
            {
                // The server had closed it: a new one below.
                Err(Exchange::NotSent) => {}
                Err(Exchange::Failed(e)) => return Err(e),
                Ok(r) => return Ok(r),
            }
        }
        if req.unlinked {
            let sender = self.connect(&origin, &self.unlinked_tls).await?;
            let after = if let Some(scope) = scope {
                // A fresh age limit per connection, from half to all of the hard cap.
                let [jitter] = crate::wire::random();
                After::Burst(Lease {
                    born: (Instant::now(), SystemTime::now()),
                    lifetime: BURST_LIFE * (255 + u32::from(jitter)) / 510,
                    generation,
                    scope,
                })
            } else {
                After::Close
            };
            return match self.exchange(sender, &origin, &path, &req, after).await {
                Ok(r) => Ok(r),
                Err(Exchange::NotSent) => Err(HttpError::Request),
                Err(Exchange::Failed(e)) => Err(e),
            };
        }
        while let Some(mut sender) = self.kept(&origin) {
            if sender.ready().await.is_err() {
                continue;
            }
            match self
                .exchange(sender, &origin, &path, &req, After::Keep)
                .await
            {
                // It never left: the server had closed this connection. Another one.
                Err(Exchange::NotSent) => {}
                Err(Exchange::Failed(e)) => return Err(e),
                Ok(r) => return Ok(r),
            }
        }
        let sender = self.connect(&origin, &self.tls).await?;
        match self
            .exchange(sender, &origin, &path, &req, After::Keep)
            .await
        {
            Ok(r) => Ok(r),
            Err(Exchange::NotSent) => Err(HttpError::Request),
            Err(Exchange::Failed(e)) => Err(e),
        }
    }

    fn take_burst(
        &self,
        origin: &Origin,
        generation: u64,
        scope: aws_lc_rs::digest::Digest,
    ) -> Option<(Sender, Lease)> {
        let mut slots = self.bursts.lock().unwrap_or_else(PoisonError::into_inner);
        if generation != self.lifecycle.generation.load(AtomicOrdering::Acquire) {
            return None;
        }
        slots.retain(|slot| slot.fresh() && slot.lease.generation == generation);
        let Some(index) = slots.iter().position(|slot| slot.matches(origin, scope)) else {
            // The one-slot policy discards on a switch, even if the new send fails.
            if BURST_SLOTS == 1 {
                slots.clear();
            }
            return None;
        };
        let burst = slots.remove(index)?;
        Some((burst.sender, burst.lease))
    }

    fn keep_burst(&self, origin: &Origin, sender: Sender, lease: Lease) {
        let mut slots = self.bursts.lock().unwrap_or_else(PoisonError::into_inner);
        // Check under the same lock used by the lifecycle drain. An older response
        // must never repopulate a pool that has already been cleared.
        if sender.is_closed()
            || lease.generation != self.lifecycle.generation.load(AtomicOrdering::Acquire)
        {
            return;
        }
        slots.retain(|slot| slot.fresh() && slot.lease.generation == lease.generation);
        if slots.iter().any(|slot| slot.matches(origin, lease.scope)) {
            return;
        }
        let used = (Instant::now(), SystemTime::now());
        let expires = (used.0 + BURST_IDLE).min(lease.born.0 + lease.lifetime);
        if expires <= used.0
            || lease
                .born
                .1
                .elapsed()
                .is_ok_and(|age| age >= lease.lifetime)
        {
            return;
        }
        if slots.len() >= BURST_SLOTS {
            slots.pop_front();
        }
        let weak = Arc::downgrade(&self.bursts);
        let timer = self.handle.spawn(async move {
            tokio::time::sleep_until(expires.into()).await;
            if let Some(pool) = weak.upgrade() {
                pool.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .retain(Burst::fresh);
            }
        });
        slots.push_back(Burst {
            origin: origin.clone(),
            sender,
            lease,
            used,
            _expiry: Expiry(timer.abort_handle()),
        });
    }

    fn kept(&self, origin: &Origin) -> Option<Sender> {
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        let list = idle.get_mut(origin)?;
        while let Some((sender, at, wall)) = list.pop() {
            if at.elapsed() < IDLE && fresh(wall) && !sender.is_closed() {
                return Some(sender);
            }
        }
        None
    }

    fn keep(&self, origin: &Origin, sender: Sender) {
        if sender.is_closed() {
            return;
        }
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        let list = idle.entry(origin.clone()).or_default();
        list.retain(|(s, at, wall)| at.elapsed() < IDLE && fresh(*wall) && !s.is_closed());
        if list.len() < KEEP_PER_ORIGIN {
            list.push((sender, Instant::now(), SystemTime::now()));
        }
    }

    async fn connect(
        &self,
        origin: &Origin,
        tls: &Arc<rustls::ClientConfig>,
    ) -> Result<Sender, HttpError> {
        let connecting = async {
            let tcp = TcpStream::connect((origin.host.as_str(), origin.port))
                .await
                .map_err(|_| HttpError::Connect)?;
            tcp.set_nodelay(true).map_err(|_| HttpError::Connect)?;
            if origin.tls {
                let name = rustls_pki_types::ServerName::try_from(origin.host.clone())
                    .map_err(|_| HttpError::Url(EndpointError::Invalid("host")))?;
                let stream = tokio_rustls::TlsConnector::from(Arc::clone(tls))
                    .connect(name, tcp)
                    .await
                    .map_err(|_| HttpError::Tls)?;
                handshake(stream).await
            } else {
                handshake(tcp).await
            }
        };
        tokio::time::timeout(CONNECT_TIMEOUT, connecting)
            .await
            .map_err(|_| HttpError::Connect)?
    }

    async fn exchange(
        &self,
        mut sender: Sender,
        origin: &Origin,
        path: &str,
        req: &Request,
        after: After,
    ) -> Result<Response, Exchange> {
        let mut builder = hyper::Request::builder()
            .method(req.method.as_str())
            .uri(path)
            .header(hyper::header::HOST, origin.authority());
        for (k, v) in &req.headers {
            if !k.eq_ignore_ascii_case("host") {
                builder = builder.header(k.as_str(), v.as_str());
            }
        }
        let request = builder
            .body(Counted {
                data: Bytes::from(req.body.clone()),
                at: 0,
                progress: req.progress.clone(),
            })
            .map_err(|_| Exchange::Failed(HttpError::Request))?;
        let sending = sender.send_request(request);
        let answered = if req.body.len() <= SMALL_REQUEST {
            tokio::time::timeout(STALL, sending)
                .await
                .map_err(|_| Exchange::Failed(HttpError::Timeout))?
        } else {
            sending.await
        };
        let res = match answered {
            Ok(res) => res,
            Err(e) if e.is_canceled() => return Err(Exchange::NotSent),
            Err(_) => return Err(Exchange::Failed(HttpError::Request)),
        };
        let status = res.status().as_u16();
        let headers = res
            .headers()
            .iter()
            .filter_map(|(k, v)| Some((k.as_str().to_owned(), v.to_str().ok()?.to_owned())))
            .collect();
        let body = read_body(res.into_body(), req.response_limit.unwrap_or(MAX_BODY))
            .await
            .map_err(Exchange::Failed)?;
        match after {
            After::Close => {}
            After::Keep => self.keep(origin, sender),
            After::Burst(lease) => self.keep_burst(origin, sender, lease),
        }
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}

/// Reads a whole answer body, up to [`MAX_BODY`], failing when no byte comes for [`STALL`].
async fn read_body(body: hyper::body::Incoming, limit: usize) -> Result<Vec<u8>, HttpError> {
    let mut body = Limited::new(body, limit.min(MAX_BODY));
    let mut out = Vec::new();
    loop {
        let frame = tokio::time::timeout(STALL, body.frame())
            .await
            .map_err(|_| HttpError::Timeout)?;
        match frame {
            None => return Ok(out),
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    out.extend_from_slice(&data);
                }
            }
            Some(Err(e)) => {
                return Err(
                    if e.downcast_ref::<http_body_util::LengthLimitError>()
                        .is_some()
                    {
                        HttpError::TooLarge
                    } else {
                        HttpError::Request
                    },
                );
            }
        }
    }
}

/// A reconnect or loss of focus ends all bursts immediately (D-0355).
pub(crate) fn end_bursts(lifecycle: &BurstLifecycle) {
    let mut clients = lifecycle
        .clients
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    lifecycle.generation.fetch_add(1, AtomicOrdering::AcqRel);
    clients.retain(|client| {
        let Some(slots) = client.upgrade() else {
            return false;
        };
        slots.lock().unwrap_or_else(PoisonError::into_inner).clear();
        true
    });
}

enum Exchange {
    /// The request never left (a kept connection the server had closed).
    NotSent,
    Failed(HttpError),
}

async fn handshake<S>(stream: S) -> Result<Sender, HttpError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (sender, conn) = http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|_| HttpError::Connect)?;
    tokio::spawn(async move {
        let _ = conn.await;
    });
    Ok(sender)
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use http_body_util::Full;
    use hyper::server::conn::http1 as server;
    use hyper::service::service_fn;
    use tokio::net::TcpListener;

    use super::*;

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    }

    /// A server that answers each request with its method, path, host and body, and counts the
    /// connections it accepted. `delay` holds every answer.
    async fn echo(
        tls: Option<Arc<rustls::ServerConfig>>,
        delay: Duration,
    ) -> (std::net::SocketAddr, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let conns = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&conns);
        tokio::spawn(async move {
            loop {
                let Ok((tcp, _)) = listener.accept().await else {
                    return;
                };
                counted.fetch_add(1, Ordering::SeqCst);
                let tls = tls.clone();
                tokio::spawn(async move {
                    let svc = service_fn(
                        move |req: hyper::Request<hyper::body::Incoming>| async move {
                            tokio::time::sleep(delay).await;
                            let head = format!(
                                "{} {} {}|",
                                req.method(),
                                req.uri(),
                                req.headers()
                                    .get("host")
                                    .and_then(|h| h.to_str().ok())
                                    .unwrap_or_default()
                            );
                            let body = req.into_body().collect().await.unwrap().to_bytes();
                            let mut out = head.into_bytes();
                            out.extend_from_slice(&body);
                            Ok::<_, Infallible>(hyper::Response::new(Full::new(Bytes::from(out))))
                        },
                    );
                    match tls {
                        Some(cfg) => {
                            let Ok(s) = tokio_rustls::TlsAcceptor::from(cfg).accept(tcp).await
                            else {
                                return;
                            };
                            let _ = server::Builder::new()
                                .serve_connection(TokioIo::new(s), svc)
                                .await;
                        }
                        None => {
                            let _ = server::Builder::new()
                                .serve_connection(TokioIo::new(tcp), svc)
                                .await;
                        }
                    }
                });
            }
        });
        (addr, conns)
    }

    fn client_tls(roots: rustls::RootCertStore) -> Arc<rustls::ClientConfig> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let c = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        http_tls(&c)
    }

    fn web() -> Arc<rustls::ClientConfig> {
        http_tls(&songbird_client::web_tls().unwrap())
    }

    /// A server that sends an answer's head and its first bytes, then nothing.
    async fn stalls() -> std::net::SocketAddr {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = tcp.read(&mut buf).await;
                    let _ = tcp
                        .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 100000\r\n\r\nfirst bytes")
                        .await;
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    drop(tcp);
                });
            }
        });
        addr
    }

    #[test]
    fn a_stalled_answer_fails_long_before_its_deadline() {
        let rt = rt();
        let addr = rt.block_on(stalls());
        let http = Http::new(rt.handle().clone(), web(), None);
        let started = Instant::now();
        // A download's deadline, sized for the largest body, is hours; the stall ends it.
        let r = rt.block_on(http.send(
            Request::new("GET", format!("http://{addr}/file")),
            Duration::from_secs(3600),
        ));
        assert_eq!(r.err(), Some(HttpError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn response_limits_are_specific_to_the_request() {
        let rt = rt();
        let (addr, _) = rt.block_on(echo(None, Duration::ZERO));
        let http = Http::new(rt.handle().clone(), web(), None);
        let request = || Request::new("POST", format!("http://{addr}/read")).body(vec![7; 128]);
        let timeout = Duration::from_secs(5);
        let mut capped = request();
        capped.response_limit = Some(64);
        assert_eq!(
            rt.block_on(http.send(capped, timeout)).err(),
            Some(HttpError::TooLarge)
        );
        assert!(
            rt.block_on(http.send(request(), timeout))
                .unwrap()
                .body
                .ends_with(&[7; 128])
        );
    }

    #[test]
    fn a_body_tells_how_much_has_gone_as_it_goes() {
        let rt = rt();
        let (addr, _) = rt.block_on(echo(None, Duration::ZERO));
        let http = Http::new(rt.handle().clone(), web(), None);
        let body = vec![3u8; 3 * FRAME + 100];
        let told = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&told);
        let progress: Progress = Arc::new(move |n| seen.lock().unwrap().push(n));
        let r = rt
            .block_on(
                http.send(
                    Request::new("PUT", format!("http://{addr}/up"))
                        .body(body.clone())
                        .on_progress(progress),
                    Duration::from_secs(5),
                ),
            )
            .unwrap();
        assert!(r.body.ends_with(&body));
        let frame = u64::try_from(FRAME).unwrap();
        assert_eq!(
            *told.lock().unwrap(),
            [frame, 2 * frame, 3 * frame, 3 * frame + 100]
        );
    }

    #[test]
    fn requests_reuse_kept_connections() {
        let rt = rt();
        let (addr, conns) = rt.block_on(echo(None, Duration::ZERO));
        let http = Http::new(rt.handle().clone(), web(), None);
        rt.block_on(async {
            for i in 0..3 {
                let r = http
                    .send(
                        Request::new("POST", format!("http://{addr}/v1/x?n={i}"))
                            .body(b"hello".to_vec()),
                        Duration::from_secs(5),
                    )
                    .await
                    .unwrap();
                assert_eq!(r.status, 200);
                assert_eq!(
                    String::from_utf8(r.body).unwrap(),
                    format!("POST /v1/x?n={i} {addr}|hello")
                );
            }
        });
        assert_eq!(conns.load(Ordering::SeqCst), 1, "one connection, kept");
        assert_eq!(http.kept(), 1);
    }

    #[test]
    fn a_deadline_ends_a_request_that_hangs() {
        let rt = rt();
        let (addr, _) = rt.block_on(echo(None, Duration::from_secs(30)));
        let http = Http::new(rt.handle().clone(), web(), None);
        let started = Instant::now();
        let r = rt.block_on(http.send(
            Request::new("GET", format!("http://{addr}/slow")),
            Duration::from_millis(200),
        ));
        assert_eq!(r, Err(HttpError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(http.kept(), 0, "the hung connection isn't kept");
    }

    #[test]
    fn plain_http_goes_only_to_this_machine() {
        let rt = rt();
        let http = Http::new(rt.handle().clone(), web(), None);
        let r = rt.block_on(http.send(
            Request::new("GET", "http://192.0.2.1/v1"),
            Duration::from_secs(1),
        ));
        assert_eq!(r, Err(HttpError::Url(EndpointError::PlainRefused)));
    }

    fn tls_server(names: &[&str]) -> (Arc<rustls::ServerConfig>, rustls::RootCertStore) {
        let ca_key = rcgen::KeyPair::generate().unwrap();
        let mut ca_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let ca = ca_params.self_signed(&ca_key).unwrap();
        let issuer = rcgen::Issuer::new(ca_params, ca_key);
        let leaf_key = rcgen::KeyPair::generate().unwrap();
        let leaf = rcgen::CertificateParams::new(
            names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
        )
        .unwrap()
        .signed_by(&leaf_key, &issuer)
        .unwrap();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut server = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                rustls_pki_types::PrivateKeyDer::Pkcs8(leaf_key.serialize_der().into()),
            )
            .unwrap();
        server.alpn_protocols = vec![b"http/1.1".to_vec()];
        let mut roots = rustls::RootCertStore::empty();
        roots.add(ca.der().clone()).unwrap();
        (Arc::new(server), roots)
    }

    #[test]
    fn https_on_aws_lc_rs_checks_the_certificate() {
        let rt = rt();
        let (server, roots) = tls_server(&["localhost"]);
        let (addr, _) = rt.block_on(echo(Some(server), Duration::ZERO));
        let url = format!("https://localhost:{}/v1/tls", addr.port());
        // Trusted: answered.
        let http = Http::new(rt.handle().clone(), client_tls(roots), None);
        let r = rt
            .block_on(http.send(Request::new("GET", url.clone()), Duration::from_secs(5)))
            .unwrap();
        assert!(
            String::from_utf8(r.body)
                .unwrap()
                .starts_with("GET /v1/tls ")
        );
        // A certificate no trusted root signed: refused.
        let http = Http::new(rt.handle().clone(), web(), None);
        assert_eq!(
            rt.block_on(http.send(Request::new("GET", url), Duration::from_secs(5))),
            Err(HttpError::Tls)
        );
    }

    #[test]
    fn a_certificate_for_another_name_is_refused() {
        let rt = rt();
        let (server, roots) = tls_server(&["api.songbird.test"]);
        let (addr, _) = rt.block_on(echo(Some(server), Duration::ZERO));
        let http = Http::new(rt.handle().clone(), client_tls(roots), None);
        let r = rt.block_on(http.send(
            Request::new("GET", format!("https://localhost:{}/", addr.port())),
            Duration::from_secs(5),
        ));
        assert_eq!(r, Err(HttpError::Tls));
    }

    /// A TLS server answering `200 ok` to each request, counting connections and resumed
    /// handshakes.
    async fn tls_counting(
        tls: Arc<rustls::ServerConfig>,
    ) -> (std::net::SocketAddr, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let conns = Arc::new(AtomicUsize::new(0));
        let resumed = Arc::new(AtomicUsize::new(0));
        let (c, r) = (Arc::clone(&conns), Arc::clone(&resumed));
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let serial = c.fetch_add(1, Ordering::SeqCst);
                let (tls, r) = (Arc::clone(&tls), Arc::clone(&r));
                tokio::spawn(async move {
                    let Ok(s) = tokio_rustls::TlsAcceptor::from(tls).accept(tcp).await else {
                        return;
                    };
                    if s.get_ref().1.handshake_kind() == Some(rustls::HandshakeKind::Resumed) {
                        r.fetch_add(1, Ordering::SeqCst);
                    }
                    let svc = service_fn(
                        move |_req: hyper::Request<hyper::body::Incoming>| async move {
                            Ok::<_, Infallible>(
                                hyper::Response::builder()
                                    .header("x-test-connection", serial)
                                    .body(Full::new(Bytes::from("ok")))
                                    .unwrap(),
                            )
                        },
                    );
                    let _ = server::Builder::new()
                        .serve_connection(TokioIo::new(s), svc)
                        .await;
                });
            }
        });
        (addr, conns, resumed)
    }

    #[test]
    fn unlinked_requests_share_no_connection_and_resume_no_session() {
        let rt = rt();
        let (server, roots) = tls_server(&["localhost"]);
        let (addr, conns, resumed) = rt.block_on(tls_counting(server));
        let url = format!("https://localhost:{}/v1/x", addr.port());
        let http = Http::new(rt.handle().clone(), client_tls(roots), None);
        let send = |r: Request| {
            let r = rt.block_on(http.send(r, Duration::from_secs(5))).unwrap();
            assert_eq!(r.status, 200);
        };
        // The device's own request: its connection is kept, and its session can be resumed.
        send(Request::new("GET", url.clone()));
        assert_eq!(http.kept(), 1);
        // Unlinked: a connection each, never the kept one, never kept, never resumed.
        for _ in 0..3 {
            send(Request::new("PUT", url.clone()).unlinked());
        }
        assert_eq!(conns.load(Ordering::SeqCst), 4, "a new connection each");
        assert_eq!(http.kept(), 1, "unlinked connections aren't kept");
        assert_eq!(resumed.load(Ordering::SeqCst), 0);
        // The check can fail: a second ordinary connection does resume the first's session.
        http.inner
            .idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        send(Request::new("GET", url));
        assert_eq!(conns.load(Ordering::SeqCst), 5);
        assert_eq!(
            resumed.load(Ordering::SeqCst),
            1,
            "ordinary sessions resume"
        );
    }

    fn sealed(url: &str, key: u8) -> Request {
        Request::new("PUT", url)
            .header("unidentified-access-key", format!("{key:02x}").repeat(16))
            .burst()
    }

    /// Connection serials observed on the server for a sequence of synthetic access keys.
    fn sealed_connections<const N: usize>(keys: [u8; N]) -> [usize; N] {
        let rt = rt();
        let (server, roots) = tls_server(&["localhost"]);
        let (addr, _, resumed) = rt.block_on(tls_counting(server));
        let url = format!("https://localhost:{}/sealed", addr.port());
        let http = Http::new(rt.handle().clone(), client_tls(roots), None);
        let ids = keys.map(|key| {
            let r = rt
                .block_on(http.send(sealed(&url, key), Duration::from_secs(5)))
                .unwrap();
            r.header("x-test-connection").unwrap().parse().unwrap()
        });
        assert_eq!(resumed.load(Ordering::SeqCst), 0);
        ids
    }

    #[test]
    fn sealed_bursts_never_link_distinct_access_keys() {
        let ids = sealed_connections([1, 1, 2, 2, 1]);
        if cfg!(feature = "sealed-pool") {
            assert_eq!(ids, [0, 0, 1, 1, 0]);
        } else {
            assert_eq!(ids, [0, 0, 1, 1, 2]);
        }
    }

    #[cfg(feature = "sealed-pool")]
    #[test]
    fn sealed_pool_evicts_the_least_recently_used_and_never_resumes() {
        let ids = sealed_connections([1, 2, 3, 4, 1, 5, 1, 2]);
        assert_eq!(ids, [0, 1, 2, 3, 0, 4, 0, 5]);
    }

    #[test]
    fn sealed_pool_rejects_ambiguous_scopes_and_keeps_origins_separate() {
        let rt = rt();
        let (first, a) = rt.block_on(echo(None, Duration::ZERO));
        let (second, b) = rt.block_on(echo(None, Duration::ZERO));
        let first = format!("http://{first}/sealed");
        let second = format!("http://{second}/sealed");
        let http = Http::new(rt.handle().clone(), web(), None);
        let send = |req| rt.block_on(http.send(req, Duration::from_secs(5))).unwrap();
        send(sealed(&first, 1));
        send(sealed(&second, 1));
        assert_eq!(a.load(Ordering::SeqCst), 1);
        assert_eq!(b.load(Ordering::SeqCst), 1);
        for _ in 0..2 {
            send(Request::new("PUT", &first).burst());
            send(sealed(&first, 1).header("Unidentified-Access-Key", "02".repeat(16)));
        }
        assert_eq!(a.load(Ordering::SeqCst), 5);
        send(sealed(&second, 1));
        assert_eq!(b.load(Ordering::SeqCst), 1);
        assert_eq!(http.kept(), 0);
    }

    #[test]
    fn sealed_pool_drains_all_clients_on_background_and_reconnect() {
        let rt = rt();
        let (addr, conns) = rt.block_on(echo(None, Duration::ZERO));
        let url = format!("http://{addr}/sealed");
        let lifecycle = Arc::default();
        let clients = [0, 1].map(|_| {
            Http::new(rt.handle().clone(), web(), None).bursts_end_with(Arc::clone(&lifecycle))
        });
        for http in &clients {
            for key in 1..=4 {
                rt.block_on(http.send(sealed(&url, key), Duration::from_secs(5)))
                    .unwrap();
            }
        }
        assert_eq!(conns.load(Ordering::SeqCst), 8);
        end_bursts(&lifecycle);
        for http in &clients {
            assert!(http.inner.bursts.lock().unwrap().is_empty());
        }
    }

    #[cfg(feature = "sealed-pool")]
    #[test]
    fn sealed_pool_expires_each_idle_connection_without_a_send() {
        let rt = rt();
        let (addr, _) = rt.block_on(echo(None, Duration::ZERO));
        let url = format!("http://{addr}/sealed");
        let http = Http::new(rt.handle().clone(), web(), None);
        let send = |key| {
            rt.block_on(http.send(sealed(&url, key), Duration::from_secs(5)))
                .unwrap()
        };
        send(1);
        std::thread::sleep(BURST_IDLE * 2 / 3);
        send(2);
        std::thread::sleep(BURST_IDLE * 2 / 3);
        assert_eq!(http.inner.bursts.lock().unwrap().len(), 1);
        std::thread::sleep(BURST_IDLE);
        assert!(http.inner.bursts.lock().unwrap().is_empty());
    }

    #[test]
    fn a_burst_ended_during_upload_stays_ended() {
        let rt = rt();
        let (addr, conns) = rt.block_on(echo(None, Duration::ZERO));
        let url = format!("http://{addr}/v1/messages/sealed");
        let http = Http::new(rt.handle().clone(), web(), None);
        let send = |req| rt.block_on(http.send(req, Duration::from_secs(5))).unwrap();
        for warm in [false, true] {
            http.end_burst();
            let before = conns.load(Ordering::SeqCst);
            if warm {
                send(sealed(&url, 1));
            }
            let change = http.clone();
            send(
                sealed(&url, 1)
                    .body(vec![1])
                    .on_progress(Arc::new(move |_| change.end_burst())),
            );
            send(sealed(&url, 1));
            assert_eq!(conns.load(Ordering::SeqCst), before + 2);
        }
    }

    /// D-0332: sealed sends in a burst share one unlinked connection, never the device's own,
    /// never one an unlinked request (presence) used, never resumed; it ends when idle, when
    /// old, and when the core ends it (a network change, the app going away).
    #[test]
    fn a_burst_shares_one_unlinked_connection_until_idle_old_or_ended() {
        let rt = rt();
        let (server, roots) = tls_server(&["localhost"]);
        let (addr, conns, resumed) = rt.block_on(tls_counting(server));
        let url = format!("https://localhost:{}/v1/x", addr.port());
        let generation = Arc::default();
        let http = Http::new(rt.handle().clone(), client_tls(roots), None)
            .bursts_end_with(Arc::clone(&generation));
        let send = |r: Request| {
            let r = rt.block_on(http.send(r, Duration::from_secs(5))).unwrap();
            assert_eq!(r.status, 200);
        };
        let opened = || conns.load(Ordering::SeqCst);
        // The device's own request and a presence batch: neither is the burst's.
        send(Request::new("GET", url.clone()));
        send(Request::new("PUT", url.clone()).unlinked());
        assert_eq!(opened(), 2);
        // A burst: one new connection for three sends.
        for _ in 0..3 {
            send(sealed(&url, 1));
        }
        assert_eq!(opened(), 3, "the burst's sends share its connection");
        assert_eq!(http.kept(), 1, "the burst isn't among the kept connections");
        // Presence meanwhile never takes it, and doesn't end it.
        send(Request::new("PUT", url.clone()).unlinked());
        assert_eq!(opened(), 4);
        send(sealed(&url, 1));
        assert_eq!(opened(), 4, "still the burst's connection");
        // Idle past BURST_IDLE: a new one.
        std::thread::sleep(BURST_IDLE + Duration::from_millis(100));
        send(sealed(&url, 1));
        assert_eq!(opened(), 5, "an idle burst ends");
        // Ended by the core (here through the shared generation, as a reconnect does).
        end_bursts(&generation);
        send(sealed(&url, 1));
        assert_eq!(opened(), 6, "an ended burst isn't reused");
        // Kept busy, it still ends at BURST_LIFE.
        let start = Instant::now();
        while start.elapsed() < BURST_LIFE + Duration::from_millis(100) {
            send(sealed(&url, 1));
            std::thread::sleep(BURST_IDLE / 4);
        }
        let busy = opened();
        assert!(busy >= 7, "a busy burst ends by its age limit");
        http.end_burst();
        send(sealed(&url, 1));
        assert_eq!(opened(), busy + 1, "end_burst drops it at once");
        assert_eq!(
            resumed.load(Ordering::SeqCst),
            0,
            "no burst resumes a session"
        );
    }

    #[test]
    fn hosts_are_named_as_the_server_expects() {
        let o = |tls, host: &str, port| Origin {
            tls,
            host: host.into(),
            port,
        };
        assert_eq!(o(true, "api.x", 443).authority(), "api.x");
        assert_eq!(o(true, "api.x", 8443).authority(), "api.x:8443");
        assert_eq!(o(false, "::1", 80).authority(), "[::1]");
        assert_eq!(o(false, "::1", 81).authority(), "[::1]:81");
    }
}
