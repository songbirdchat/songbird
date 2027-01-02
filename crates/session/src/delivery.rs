//! The delivery connection (`crates/client`), authenticated with this device's key and
//! reconnecting with the client's backoff.
//!
//! Envelopes are end-to-end ciphertext: the [`Inbox`] (the `Messenger`, through its actor)
//! decrypts and stores each one, in order, and only then is it acknowledged. One that couldn't
//! be stored stays on the server and comes again: the connection is made again once, quietly,
//! [`RETRY_WAITING`] later.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::BoxFuture;
use songbird_client::{Client, ClientConfig, DeviceKey, Event, ProxyRoute, ResumeState};
use songbird_types::DeviceId;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

use crate::endpoint::{Endpoint, EndpointError};
use crate::observable::Observable;

/// How long after a delivery that couldn't be stored the connection is made again.
pub(crate) const RETRY_WAITING: Duration = Duration::from_secs(20);
/// Right after registration delivery's device directory may lag a poll.
const NEW_DEVICE_GRACE: Duration = Duration::from_secs(10);

/// The delivery connection's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// Not connected, and not trying (no account yet, or stopped).
    Off,
    /// Connecting or authenticating.
    Connecting,
    /// Connected: messages flow.
    Connected,
    /// Lost; trying again after the client's backoff.
    Retrying,
    /// The server closed the connection for this device with this code and won't take it back
    /// (removed, or the account deleted): only the user can act.
    Refused(u16),
}

/// What the connection hands the core.
pub trait Inbox: Send + Sync + 'static {
    /// Connected (again): the work each connection starts (keys, the outbox).
    fn connected(&self) -> BoxFuture<'static, ()>;
    /// Decrypts and stores an envelope: `true` once stored, and only then is it acknowledged.
    fn deliver(&self, envelope: Bytes) -> BoxFuture<'static, bool>;
    /// An ephemeral event (typing): decrypted, never stored or acknowledged.
    fn ephemeral(&self, payload: Bytes) -> BoxFuture<'static, ()>;
    /// An attention event (a nudge), only ever honoured from this class (§10.5).
    fn attention(&self, payload: Bytes) -> BoxFuture<'static, ()>;
}

/// Who connects: the device and its key's seed.
struct Device {
    vault: Option<Arc<crate::vault::Vault>>,
    id: [u8; 16],
    seed: Zeroizing<[u8; 32]>,
}

/// The device and where what arrives goes, kept for every reconnect.
type Setup = (Arc<Device>, Arc<dyn Inbox>);

struct Inner {
    handle: Handle,
    endpoint: Arc<Endpoint>,
    link: Arc<Observable<Link>>,
    client: Mutex<Option<Arc<Client>>>,
    reader: Mutex<Option<JoinHandle<()>>>,
    setup: Mutex<Option<Setup>>,
    /// Deliveries that couldn't be stored on this connection.
    waiting: AtomicU32,
    /// A quiet reconnect is due.
    retry_due: AtomicBool,
    /// Where frames are counted (network usage), when they are.
    traffic: Option<Arc<crate::usage::Traffic>>,
    /// Frames handed to the inbox, and connections made: a headless pass waits for this to
    /// stay still before it closes.
    activity: AtomicU64,
}

/// The delivery connection. Cheap to clone.
#[derive(Clone)]
pub struct Delivery {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Delivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Delivery")
            .field("link", &self.inner.link.get())
            .finish_non_exhaustive()
    }
}

/// The domains a web proxy link may use (`https://<domain>/proxy#host`).
pub const PROXY_WEB_DOMAINS: &[&str] = &["songbird.chat"];

/// The proxy address (`host:port`) in a proxy link (`songbird://proxy#host[:port]`, or the
/// web form on one of [`PROXY_WEB_DOMAINS`]; PROTOCOL §1.1), or `None` when it isn't one. As
/// [`Endpoint::proxy`] it sends every connection through that proxy.
#[must_use]
pub fn proxy_address(link: &str) -> Option<String> {
    let p = songbird_types::proxy_link::ProxyLink::parse(link.trim(), PROXY_WEB_DOMAINS).ok()?;
    Some(format!("{}:{}", p.host, p.port))
}

/// The proxy route of `endpoint`'s proxy (PROTOCOL §1.1), with the system's roots outside.
///
/// # Errors
/// [`EndpointError::Invalid`] when the proxy address isn't one, or this device can't set up
/// TLS.
pub(crate) fn proxy_route(endpoint: &Endpoint) -> Result<Option<ProxyRoute>, EndpointError> {
    let Some(host) = &endpoint.proxy else {
        return Ok(None);
    };
    let link =
        songbird_types::proxy_link::ProxyLink::parse(&format!("songbird://proxy#{host}"), &[])
            .map_err(|_| EndpointError::Invalid("proxy address"))?;
    let tls = crate::tls::client_tls(endpoint)?;
    Ok(Some(ProxyRoute::from_link(&link, tls)))
}

impl Delivery {
    /// The connection to `endpoint`'s delivery, run on `handle`, its state shown in `link`; off
    /// until [`Self::start`].
    #[must_use]
    pub fn new(handle: Handle, endpoint: Arc<Endpoint>, link: Arc<Observable<Link>>) -> Self {
        Self {
            inner: Arc::new(Inner {
                handle,
                endpoint,
                link,
                client: Mutex::new(None),
                reader: Mutex::new(None),
                setup: Mutex::new(None),
                waiting: AtomicU32::new(0),
                retry_due: AtomicBool::new(false),
                traffic: None,
                activity: AtomicU64::new(0),
            }),
        }
    }

    /// This connection, counting its frames into `traffic` (network usage). Called as it's
    /// made, before it has a clone.
    #[must_use]
    pub(crate) fn counting(mut self, traffic: Arc<crate::usage::Traffic>) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.traffic = Some(traffic);
        }
        self
    }

    /// Counts a frame of `sent` and `received` payload bytes (network usage).
    pub(crate) fn count(&self, sent: usize, received: usize) {
        if let Some(t) = &self.inner.traffic {
            let framed = |n: usize| if n == 0 { 0 } else { n + crate::usage::FRAME };
            t.count(crate::usage::Lane::Messages, framed(sent), framed(received));
        }
    }

    /// The connection's state, now and from now on.
    #[must_use]
    pub fn link(&self) -> &Observable<Link> {
        &self.inner.link
    }

    /// The running client, for sends.
    #[must_use]
    pub fn client(&self) -> Option<Arc<Client>> {
        self.inner
            .client
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Connects as `device` (with its key's `seed`), handing what arrives to `inbox`; the
    /// connection then lives, reconnecting, until [`Self::stop`].
    ///
    /// # Errors
    /// As [`Self::prepare`].
    pub fn start(
        &self,
        device: [u8; 16],
        seed: &[u8; 32],
        inbox: Arc<dyn Inbox>,
    ) -> Result<(), EndpointError> {
        self.prepare(device, seed, inbox)?;
        self.reconnect();
        Ok(())
    }

    /// Everything [`Self::start`] does but connecting, which [`Self::reconnect`] then does.
    ///
    /// # Errors
    /// [`EndpointError`] when the endpoint can't be reached safely (a bad proxy, no TLS).
    pub fn prepare(
        &self,
        device: [u8; 16],
        seed: &[u8; 32],
        inbox: Arc<dyn Inbox>,
    ) -> Result<(), EndpointError> {
        self.prepare_with_vault(device, seed, inbox, None)
    }
    pub(crate) fn prepare_with_vault(
        &self,
        device: [u8; 16],
        seed: &[u8; 32],
        inbox: Arc<dyn Inbox>,
        vault: Option<Arc<crate::vault::Vault>>,
    ) -> Result<(), EndpointError> {
        // Checked before anything is kept, so a bad endpoint is said at once.
        self.config()?;
        *self
            .inner
            .setup
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((
            Arc::new(Device {
                vault,
                id: device,
                seed: Zeroizing::new(*seed),
            }),
            inbox,
        ));
        Ok(())
    }

    fn config(&self) -> Result<ClientConfig, EndpointError> {
        let ep = &self.inner.endpoint;
        let mut cfg = ClientConfig::new(ep.ws_addr.clone(), ep.ws_name.clone());
        if let Some(route) = proxy_route(ep)? {
            // TLS to the proxy, delivery's own TLS inside it.
            cfg.tls = Some(route.tls.clone());
            cfg.proxy = Some(route);
        } else if ep.delivery_tls() {
            // TLS 1.3 to anything but this machine: the device signs the TLS exporter,
            // so delivery itself terminates it.
            cfg.tls = Some(crate::tls::client_tls(ep)?);
        }
        cfg.new_device_grace = NEW_DEVICE_GRACE;
        Ok(cfg)
    }

    /// Makes the connection again (a send that went unanswered, a delivery to retry, the app's
    /// Reconnect). Does nothing before [`Self::start`].
    pub fn reconnect(&self) {
        let Some((device, inbox)) = self
            .inner
            .setup
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        else {
            return;
        };
        self.disconnect();
        let Ok(cfg) = self.config() else {
            return;
        };
        let Ok(key) = DeviceKey::from_seed(DeviceId::from_bytes(device.id), &device.seed) else {
            log::warn!("delivery: this device's key was refused");
            return;
        };
        let key = if let Some(vault) = &device.vault {
            key.with_mailbox_keys(Arc::new(crate::mailbox_keys::Keys {
                vault: vault.clone(),
                device: device.id,
            }))
        } else {
            key
        };
        self.inner.waiting.store(0, Ordering::SeqCst);
        self.inner.link.set(Link::Connecting);
        let this = self.clone();
        let reader = self.inner.handle.spawn(async move {
            let (client, events) = Client::start(cfg, key, ResumeState::default());
            let client = Arc::new(client);
            *this
                .inner
                .client
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&client));
            this.read(client, events, inbox).await;
        });
        *self
            .inner
            .reader
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(reader);
    }

    async fn read(
        &self,
        client: Arc<Client>,
        mut events: tokio::sync::mpsc::Receiver<Event>,
        inbox: Arc<dyn Inbox>,
    ) {
        while let Some(event) = events.recv().await {
            self.inner.activity.fetch_add(1, Ordering::SeqCst);
            match event {
                Event::Connected { .. } => {
                    self.inner.link.set(Link::Connected);
                    // Its own task: deliveries go on meanwhile (the actor orders the work).
                    self.inner.handle.spawn(inbox.connected());
                }
                // Stored, then acknowledged; in `seq` order.
                Event::Deliver { seq, envelope } => {
                    self.count(0, envelope.len());
                    if inbox.deliver(envelope).await {
                        let _ = client.ack(seq).await;
                    } else {
                        self.inner.waiting.fetch_add(1, Ordering::SeqCst);
                        self.retry_waiting();
                    }
                }
                Event::Ephemeral { payload } => {
                    self.count(0, payload.len());
                    inbox.ephemeral(payload).await;
                }
                Event::Attention { payload } => {
                    self.count(0, payload.len());
                    inbox.attention(payload).await;
                }
                Event::Disconnected { .. } => self.inner.link.set(Link::Retrying),
                Event::Failed { code } => {
                    self.inner.link.set(Link::Refused(code));
                    break;
                }
                // The client resends its send log itself; a resend the server refused left the
                // log, and app-core's outbox (flushed at every connection) has what it needs.
                Event::StoreGenerationChanged { .. } | Event::ResendRefused { .. } => {
                    log::info!("delivery: the server's store changed; the outbox goes again");
                    self.inner.handle.spawn(inbox.connected());
                }
            }
        }
    }

    /// Several failures, one reconnect, [`RETRY_WAITING`] later, if still connected.
    fn retry_waiting(&self) {
        if self.inner.retry_due.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = self.clone();
        self.inner.handle.spawn(async move {
            tokio::time::sleep(RETRY_WAITING).await;
            this.inner.retry_due.store(false, Ordering::SeqCst);
            if this.inner.waiting.load(Ordering::SeqCst) > 0
                && this.inner.link.get() == Link::Connected
            {
                this.reconnect();
            }
        });
    }

    /// Closes the connection (sends in flight fail as network failures; they stay queued).
    fn disconnect(&self) {
        if let Some(r) = self
            .inner
            .reader
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            r.abort();
        }
        drop(
            self.inner
                .client
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
    }

    /// Closes the connection cleanly until the next [`Self::reconnect`], keeping the device: an
    /// app put away on a phone (iOS freezes it, its socket open) says so here, so the server
    /// sees it gone at once and wakes it with a push instead of writing to a frozen socket
    /// until the heartbeat gives up.
    pub fn go_offline(&self) {
        self.disconnect();
        self.inner.link.set(Link::Off);
    }

    /// How much has come in so far (frames handed to the inbox, connections made): unchanged
    /// for a while, the server has nothing more waiting.
    pub(crate) fn activity(&self) -> u64 {
        self.inner.activity.load(Ordering::SeqCst)
    }

    /// Closes the connection cleanly, waiting (up to `wait`) for the client to send its last
    /// coalesced ACK and the close frame, so nothing stored here is delivered again; then off,
    /// as [`Self::go_offline`]. For a core about to stop, whose runtime would drop the client's
    /// task before it wrote them.
    pub(crate) async fn close_cleanly(&self, wait: Duration) {
        let reader = self
            .inner
            .reader
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(r) = reader {
            r.abort();
            // Its handle to the client goes with it.
            let _ = r.await;
        }
        let client = self
            .inner
            .client
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        self.inner.link.set(Link::Off);
        let Some(client) = client else {
            return;
        };
        match Arc::try_unwrap(client) {
            Ok(client) => {
                if tokio::time::timeout(wait, client.close()).await.is_err() {
                    log::info!("delivery: the close didn't finish in time");
                }
            }
            // A send holds it: dropping the last handle closes it the same way, unwaited.
            Err(client) => drop(client),
        }
    }

    /// Stops for good: closes the connection and forgets the device.
    pub fn stop(&self) {
        self.inner
            .setup
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        self.disconnect();
        self.inner.link.set(Link::Off);
    }
}
