//! Songbird `delivery` service binary. See the library crate for the design.
#![forbid(unsafe_code)]

use std::io::BufReader;
use std::sync::Arc;
use std::time::Duration;

use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject as _;
use songbird_delivery::config::{
    ClusterSettings, IggySettings, MailboxBackend, RouterBackend, SurrealSettings,
    ValkeyRouterSettings,
};
use songbird_delivery::{
    DeliveryConfig, DeliveryMetrics, DeliverySettings, Directory, Pusher, Shared, server,
};
use songbird_link::LinkTls;
use songbird_mailbox::AnyMailbox;
use songbird_mailbox::iggy::{ClusterConfig, IggyConfig, IggyConnection, IggyMailbox};
use songbird_mailbox::memory::MemoryMailbox;
use songbird_mailbox::surreal::{SurrealConfig, SurrealMailbox};
use songbird_router::direct::{self, Address, DirectRouter};
use songbird_router::valkey::{ValkeyRouter, ValkeyRouterConfig};
use songbird_router::{AnyRouter, LocalRouter};
use songbird_service::telemetry::Metrics;
use songbird_service::{BoxError, Ctx, Service};
use tokio::sync::watch;

mod allocator;

struct Delivery {
    settings: DeliverySettings,
    directory: Directory,
    metrics: DeliveryMetrics,
    tls: Option<Arc<rustls::ServerConfig>>,
    store: Store,
    route: Route,
    /// The account registry and its poll interval.
    registry: Option<(songbird_surreal::Config, Duration)>,
    /// The job queue for push wake-ups: client, jobs secret, debounce.
    jobs: Option<(redis::Client, [u8; 32], Duration)>,
    /// The worker's device link: TLS and listener.
    internal: Option<(LinkTls, std::net::SocketAddr)>,
}

/// Valkey connection settings resolved at startup: URL with credentials, CA, client identity.
struct ValkeyConn {
    url: String,
    tls_ca_pem: Option<Vec<u8>>,
    tls_client: Option<(Vec<u8>, Vec<u8>)>,
}

fn valkey_conn(s: &ValkeyRouterSettings) -> Result<ValkeyConn, BoxError> {
    let pass = s.pass.resolve()?;
    let user = s.user.clone().unwrap_or_default();
    let (scheme, host_port) = match &s.tls_domain {
        // With TLS the URL names the certificate's host (it must resolve to Valkey).
        Some(domain) if s.tls_ca.is_some() => {
            let port = s.addr.rsplit_once(':').map_or("6379", |(_, p)| p);
            ("rediss", format!("{domain}:{port}"))
        }
        _ => ("redis", s.addr.clone()),
    };
    let tls_client = match (&s.tls_cert, &s.tls_key) {
        (Some(cert), Some(key)) => Some((
            std::fs::read(cert)?,
            key.resolve()?.expose().as_bytes().to_vec(),
        )),
        _ => None,
    };
    Ok(ValkeyConn {
        url: format!("{scheme}://{user}:{}@{host_port}/", pass.expose()),
        tls_ca_pem: s.tls_ca.as_ref().map(std::fs::read).transpose()?,
        tls_client,
    })
}

/// Resolves the Valkey router settings (secrets, CA) at startup, before anything listens.
fn router_config(s: &ValkeyRouterSettings) -> Result<ValkeyRouterConfig, BoxError> {
    let conn = valkey_conn(s)?;
    let mut node_id = [0u8; 8];
    aws_lc_rs::rand::fill(&mut node_id).map_err(|_| "no system randomness")?;
    Ok(ValkeyRouterConfig {
        url: conn.url,
        tls_ca_pem: conn.tls_ca_pem,
        tls_client: conn.tls_client,
        cluster_secret: idempotency_secret(&s.cluster_secret)
            .map_err(|_| "cluster_secret must be 64 hex characters")?,
        subscribers: s.subscribers,
        node_id: u64::from_be_bytes(node_id),
    })
}

/// Resolves cluster mode: node link TLS and the lease store (the router's Valkey).
fn cluster_config(
    c: &ClusterSettings,
    valkey: &ValkeyRouterSettings,
) -> Result<ClusterConfig, BoxError> {
    let link_tls = link_tls(c)?;
    let conn = valkey_conn(valkey)?;
    Ok(ClusterConfig {
        node_name: c.node_name.clone(),
        link_listen: c.link_listen,
        link_advertise: c.link_advertise,
        link_tls,
        valkey_url: conn.url,
        valkey_tls_ca_pem: conn.tls_ca_pem,
        valkey_tls_client: conn.tls_client,
        lease_ttl: Duration::from_millis(c.lease_ttl_ms),
        zone: c.zone.clone(),
        senders: c.senders.clone(),
    })
}

/// The router chosen by configuration, resolved before anything listens.
enum Route {
    Local,
    Valkey(Box<ValkeyRouterConfig>),
    Direct(Box<(direct::NodeConfig, redis::Client)>),
}

fn route(d: &DeliverySettings) -> Result<Route, BoxError> {
    let valkey = || d.router.valkey.as_ref().ok_or("router.valkey is required");
    Ok(match d.router.backend {
        RouterBackend::Local => Route::Local,
        RouterBackend::Valkey => Route::Valkey(Box::new(router_config(valkey()?)?)),
        RouterBackend::Direct => {
            let c = d.cluster.as_ref().ok_or("cluster is required")?;
            let at = d
                .router
                .direct
                .as_ref()
                .ok_or("router.direct is required")?;
            let members_key = match d.mailbox.backend {
                MailboxBackend::Iggy => {
                    let i = d.mailbox.iggy.as_ref().ok_or("mailbox.iggy is required")?;
                    direct::members_key(&i.stream, &i.topic)
                }
                MailboxBackend::Surrealdb => {
                    let db = d
                        .mailbox
                        .surrealdb
                        .as_ref()
                        .ok_or("mailbox.surrealdb is required")?;
                    format!(
                        "songbird-surreal:{}:{}:routes",
                        hex::encode(&db.namespace),
                        hex::encode(&db.database)
                    )
                }
                MailboxBackend::Memory => {
                    return Err("direct routing requires a shared mailbox".into());
                }
            };
            let cfg = direct::NodeConfig {
                listen: at.listen,
                advertise: Address {
                    name: c.node_name.clone(),
                    addr: at.advertise,
                },
                tls: link_tls(c)?,
                senders: c.senders.clone(),
                members_key,
            };
            Route::Direct(Box::new((cfg, valkey()?.connection().client()?)))
        }
    })
}

/// This node's identity on links to other nodes.
fn link_tls(c: &ClusterSettings) -> Result<LinkTls, BoxError> {
    let chain = std::fs::read(&c.cert_chain)?;
    let key = c.key.resolve()?;
    let ca = std::fs::read(&c.ca)?;
    Ok(LinkTls::from_pem(
        &chain,
        key.expose().as_bytes(),
        &ca,
        &c.node_name,
    )?)
}

/// The mailbox store chosen by configuration, resolved before anything listens.
enum Store {
    Memory,
    Surreal(Box<SurrealConfig>),
    Iggy(Box<IggyConfig>),
}

impl std::fmt::Debug for Delivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Delivery").finish_non_exhaustive()
    }
}

fn idempotency_secret(r: &songbird_types::SecretRef) -> Result<[u8; 32], BoxError> {
    let secret_hex = r.resolve()?;
    let mut out = [0u8; 32];
    hex::decode_to_slice(secret_hex.expose().trim(), &mut out)
        .map_err(|_| "idempotency_secret must be 64 hex characters")?;
    Ok(out)
}

/// Resolves the Iggy settings (secrets) at startup, before anything listens.
fn iggy_config(
    s: &IggySettings,
    max_per_device: usize,
    generation: u64,
) -> Result<IggyConfig, BoxError> {
    let connection = IggyConnection {
        addr: s.addr.clone(),
        tls_domain: s.tls_domain.clone(),
        tls_ca_file: s
            .tls_ca
            .as_ref()
            .map(|p| p.to_str().map(str::to_owned).ok_or("tls_ca must be UTF-8"))
            .transpose()?,
        user: s.user.clone(),
        pass: s.pass.resolve()?.expose().to_owned(),
    };
    let mut cfg = IggyConfig::new(
        connection,
        idempotency_secret(&s.idempotency_secret)?,
        s.key_dir.clone(),
        idempotency_secret(&s.master_key).map_err(|_| "master_key must be 64 hex characters")?,
    );
    cfg.key_window = Duration::from_secs(s.key_window_secs);
    cfg.key_interval = Duration::from_millis(s.key_interval_ms);
    cfg.stream.clone_from(&s.stream);
    cfg.topic.clone_from(&s.topic);
    cfg.partitions = s.partitions;
    cfg.max_batch = s.max_batch;
    cfg.max_per_device = u64::try_from(max_per_device).unwrap_or(u64::MAX);
    cfg.ack_interval = Duration::from_millis(s.ack_interval_ms);
    cfg.timeout = Duration::from_millis(s.timeout_ms);
    cfg.relocate_after = Duration::from_secs(s.relocate_after_secs);
    cfg.segment_expiry = Duration::from_secs(s.segment_expiry_secs);
    cfg.segment_bytes = s.segment_mib.saturating_mul(1 << 20);
    cfg.cache_bytes = s.cache_mib.saturating_mul(1 << 20);
    cfg.store_generation = generation;
    Ok(cfg)
}

/// Resolves the SurrealDB settings (secrets, CA) at startup, before anything listens.
fn surreal_config(s: &SurrealSettings, max_per_device: usize) -> Result<SurrealConfig, BoxError> {
    let tls = match &s.tls_ca {
        None => None,
        Some(path) => {
            let file = std::fs::File::open(path)?;
            let mut roots = rustls::RootCertStore::empty();
            for cert in CertificateDer::pem_reader_iter(BufReader::new(file)) {
                roots.add(cert?)?;
            }
            let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
            let cfg = rustls::ClientConfig::builder_with_provider(provider)
                .with_protocol_versions(&[&rustls::version::TLS13])?
                .with_root_certificates(roots)
                .with_no_client_auth();
            Some(Arc::new(cfg))
        }
    };
    let idempotency_secret = idempotency_secret(&s.idempotency_secret)?;
    Ok(SurrealConfig {
        rpc: songbird_surreal::Config {
            addr: s.addr.clone(),
            host: s.host.clone(),
            tls,
            user: s.user.clone(),
            pass: s.pass.resolve()?.expose().to_owned(),
            namespace: s.namespace.clone(),
            database: s.database.clone(),
            timeout: Duration::from_millis(s.timeout_ms),
            max_message_bytes: 64 << 20,
        },
        max_batch: s.max_batch,
        max_wait: Duration::from_micros(s.max_wait_us),
        ack_interval: Duration::from_millis(s.ack_interval_ms),
        max_per_device: u64::try_from(max_per_device).unwrap_or(u64::MAX),
        idempotency_secret,
    })
}

impl Service for Delivery {
    const NAME: &'static str = "delivery";
    type Config = DeliveryConfig;

    fn new(config: DeliveryConfig, metrics: &mut Metrics) -> Result<Self, BoxError> {
        // The registry's write-conflict retries and busy answers.
        for (name, help, read) in songbird_accounts::METRICS {
            metrics.register_counter_fn(name, help, read)?;
        }
        let d = config.delivery;
        let directory = match &d.directory.file {
            Some(path) => Directory::load(path)?,
            None => Directory::empty(),
        };
        tracing::info!(devices = directory.len(), "device directory loaded");
        let tls = d.tls.as_ref().map(server::tls_config).transpose()?;
        let store = match d.mailbox.backend {
            MailboxBackend::Memory => Store::Memory,
            MailboxBackend::Surrealdb => {
                let s = d
                    .mailbox
                    .surrealdb
                    .as_ref()
                    .ok_or("mailbox.surrealdb is required")?;
                Store::Surreal(Box::new(surreal_config(s, d.mailbox.max_per_device)?))
            }
            MailboxBackend::Iggy => {
                let s = d.mailbox.iggy.as_ref().ok_or("mailbox.iggy is required")?;
                let mut cfg = iggy_config(s, d.mailbox.max_per_device, d.mailbox.store_generation)?;
                if let Some(c) = &d.cluster {
                    let valkey = d
                        .router
                        .valkey
                        .as_ref()
                        .ok_or("cluster needs router.valkey")?;
                    cfg.cluster = Some(cluster_config(c, valkey)?);
                }
                Store::Iggy(Box::new(cfg))
            }
        };
        let route = route(&d)?;
        let registry = d
            .registry
            .as_ref()
            .map(|r| Ok::<_, BoxError>((r.surrealdb.config()?, Duration::from_millis(r.poll_ms))))
            .transpose()?;
        let jobs = d
            .jobs
            .as_ref()
            .map(|j| {
                Ok::<_, BoxError>((
                    j.valkey.client()?,
                    *j.secret.resolve_key32()?,
                    Duration::from_millis(j.push_debounce_ms),
                ))
            })
            .transpose()?;
        let internal = d
            .internal
            .as_ref()
            .map(|i| {
                let chain = std::fs::read(&i.cert_chain)?;
                let key = i.key.resolve()?;
                let ca = std::fs::read(&i.ca)?;
                let tls = LinkTls::from_pem(&chain, key.expose().as_bytes(), &ca, &i.node_name)?;
                Ok::<_, BoxError>((tls, i.listen))
            })
            .transpose()?;
        let m = DeliveryMetrics::default();
        m.register(metrics)?;
        Ok(Self {
            settings: d,
            directory,
            metrics: m,
            tls,
            store,
            route,
            registry,
            jobs,
            internal,
        })
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the start-up and shutdown sequence, in order"
    )]
    async fn run(self, mut ctx: Ctx) -> Result<(), BoxError> {
        let runtime = self.settings.runtime;
        // The mailbox runs on its own multi-thread runtime: each Iggy partition's writer
        // gets a thread, apart from the delivery cores and from this control thread.
        // The Iggy SDK and request gate require Tokio. Never enter their executor
        // from the native path or dispatch a session operation to their pool.
        let native = cfg!(feature = "compio-ws")
            && self.settings.router.backend == RouterBackend::Direct
            && matches!(self.store, Store::Surreal(_))
            && self.settings.requests.is_none();
        let storage_threads = runtime.storage_thread_count(&self.settings.mailbox);
        let storage = StorageRuntime(if native {
            None
        } else {
            Some(
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(storage_threads)
                    .thread_name("storage")
                    .enable_all()
                    .build()?,
            )
        });
        let (max_per_device, generation) = (
            self.settings.mailbox.max_per_device,
            self.settings.mailbox.store_generation,
        );
        let store = self.store;
        let mailbox = if native {
            open_mailbox(store, max_per_device, generation, true).await?
        } else {
            storage
                .handle()
                .spawn(open_mailbox(store, max_per_device, generation, false))
                .await??
        };
        tracing::info!(
            tokio_storage_threads = if native { 0 } else { storage_threads },
            native,
            "mailbox started"
        );
        let router = if native {
            open_router(self.route, true).await?
        } else {
            storage
                .handle()
                .spawn(open_router(self.route, false))
                .await??
        };
        let cores = runtime.worker_count();
        // One listener per core on the same address: the kernel spreads connections.
        let listeners =
            songbird_runtime::reuseport_listeners(self.settings.listen, cores, runtime.backlog)?;
        tracing::info!(
            tls = self.tls.is_some(),
            cores,
            pinned = runtime.pin,
            "websocket listeners bound"
        );
        let listeners: Arc<std::sync::Mutex<Vec<Option<std::net::TcpListener>>>> = Arc::new(
            std::sync::Mutex::new(listeners.into_iter().map(Some).collect()),
        );
        let (stop_tx, stop_rx) = watch::channel(false);
        let (directory, follow) = load_directory(self.registry, self.directory).await?;
        // Standings: from the registry's entitlements snapshot, followed.
        let standings = match &follow {
            Some((registry, ..)) => Some(Arc::new(songbird_entitlements::Live::from(
                songbird_entitlements::load(registry).await?,
            ))),
            None => None,
        };
        let franking = franker(self.settings.franking_key.as_ref())?;
        let gate = match (&self.settings.requests, &follow) {
            (Some(r), Some((registry, ..))) => {
                let secret = r.secret.resolve_key32()?;
                let keys = songbird_send::GateKeys::from_cluster_secret(&secret)
                    .map_err(|_| BoxError::from("gate key derivation failed"))?;
                if !registry
                    .pin_fingerprint("requests", &keys.fingerprint())
                    .await?
                {
                    return Err(BoxError::from(
                        "the requests secret differs from the other nodes' (registry pin)",
                    ));
                }
                let mut g = songbird_send::RegistryGate::new(
                    Arc::clone(registry),
                    songbird_valkey::ValkeyConn::connect(r.valkey.client()?).await?,
                    keys,
                    r.limits,
                );
                if let Some(s) = &standings {
                    g = g.with_standings(Arc::clone(s));
                }
                let gate: Arc<dyn songbird_send::Gate> = Arc::new(g);
                tracing::info!("message requests and broadcasts enabled");
                Some((gate, r.limits.max_broadcast_accounts))
            }
            _ => None,
        };
        let mut shared = Shared::new(
            self.settings,
            directory,
            mailbox,
            router,
            self.metrics.clone(),
        );
        shared = shared.with_policy(songbird_delivery::Policy {
            franking,
            max_broadcast_accounts: gate.as_ref().map_or(
                songbird_send::RequestLimits::default().max_broadcast_accounts,
                |(_, n)| *n,
            ),
            gate: gate.map(|(g, _)| g),
            standings: standings.clone(),
        });
        let standings_task = match (&follow, standings) {
            (Some((registry, ..)), Some(live)) => {
                Some(tokio::spawn(songbird_entitlements::follow(
                    Arc::clone(registry),
                    live,
                    Duration::from_secs(1),
                    stop_rx.clone(),
                )))
            }
            _ => None,
        };
        // Sessions wake devices until the last one ended, so the queue stops after them.
        let (served_tx, served_rx) = watch::channel(false);
        let mut pusher_task = None;
        if let Some(jobs) = self.jobs {
            let (pusher, task) = start_pusher(jobs, &self.metrics, served_rx).await?;
            shared = shared.with_push(pusher);
            pusher_task = Some(task);
        }
        let shared = Arc::new(shared);
        let follower = follow.map(|(registry, generation, every)| {
            shared
                .generation
                .store(generation, std::sync::atomic::Ordering::Release);
            tokio::spawn(songbird_delivery::directory::follow_registry(
                registry,
                Arc::clone(&shared.directory),
                Arc::clone(&shared.generation),
                every,
                stop_rx.clone(),
            ))
        });
        // Changes the api makes arrive as notices over the router's Valkey; without it (one
        // node, development) the poll alone finds them.
        let listener = match (&follower, &shared.config.router.valkey) {
            (Some(_), Some(valkey)) => Some(tokio::spawn(songbird_send::notices::listen(
                valkey.connection().client()?,
                Arc::clone(&shared.directory),
                stop_rx.clone(),
            ))),
            _ => None,
        };
        let internal = match self.internal {
            Some(i) => Some(start_internal(i, Arc::clone(&shared), stop_rx.clone()).await?),
            None => None,
        };
        let tls = self.tls;
        #[cfg(feature = "compio-ws")]
        let (compio_stop, native_rx) = flume::bounded::<()>(0);
        let worker_shared = shared.clone();
        let worker_config = songbird_runtime::Config {
            workers: cores,
            pin: runtime.pin,
        };
        let prepare = move |core: songbird_runtime::Core| {
            songbird_service::telemetry::sharded::set_core_shard(core.index);
            let listener = listeners
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_mut(core.index)
                .and_then(Option::take)?;
            Some((
                listener,
                tls.clone(),
                worker_shared.clone(),
                stop_rx.clone(),
            ))
        };
        // A worker can fail to register its listener. Do not mark the node
        // ready until every per-core reactor is accepting connections.
        let (started, mut ready) = tokio::sync::mpsc::channel(cores);
        let workers = songbird_runtime::start_threads(worker_config, move |core| {
            let Some((listener, tls, shared, stop)) = prepare(core) else {
                let _ = started.try_send(Err(std::io::Error::other("missing listener")));
                return;
            };
            #[cfg(feature = "compio-ws")]
            if native {
                server::direct_worker(listener, tls, shared, native_rx.clone(), core, |r| {
                    started.try_send(r).is_ok()
                });
                return;
            }
            let tls = tls.map(tokio_rustls::TlsAcceptor::from);
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = started.try_send(Err(e));
                    return;
                }
            };
            runtime.block_on(async {
                match tokio::net::TcpListener::from_std(listener) {
                    Ok(listener) => {
                        if started.try_send(Ok(())).is_ok() {
                            server::serve_core(listener, tls, shared, stop, core).await;
                        }
                    }
                    Err(e) => {
                        let _ = started.try_send(Err(e));
                    }
                }
            });
        })?;
        for _ in 0..cores {
            ready
                .recv()
                .await
                .ok_or("delivery worker stopped at startup")??;
        }
        let serve = tokio::task::spawn_blocking(move || workers.join());
        ctx.health.set_ready(true);
        // A fenced Iggy writer (another node took the partitions over) makes this node unready.
        let watch_shared = shared.clone();
        let health = ctx.health.clone();
        let watcher = tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            loop {
                tick.tick().await;
                if let AnyMailbox::Iggy(m) = &watch_shared.mailbox
                    && !m.is_healthy()
                {
                    tracing::error!("mailbox writer fenced; marking not ready");
                    health.set_ready(false);
                    return;
                }
            }
        });
        ctx.shutdown().await;
        watcher.abort();
        #[cfg(feature = "compio-ws")]
        drop(compio_stop);
        let _ = stop_tx.send(true);
        let panicked = serve.await?;
        let _ = served_tx.send(true);
        for t in [pusher_task, follower, listener, internal, standings_task]
            .into_iter()
            .flatten()
        {
            let _ = t.await;
        }
        shared.router.leave().await;
        // Cluster mode: key stores written and replicated, leases released, so the standbys take
        // over at once instead of after a lease period.
        if let AnyMailbox::Iggy(m) = &shared.mailbox {
            m.shutdown().await;
        }
        drop(shared);
        drop(storage);
        if panicked > 0 {
            return Err(format!("{panicked} delivery cores panicked").into());
        }
        Ok(())
    }
}

type Follow = (Arc<songbird_accounts::Registry>, u64, Duration);

/// The directory: from the registry when configured, else the static file.
async fn load_directory(
    registry: Option<(songbird_surreal::Config, Duration)>,
    fallback: Directory,
) -> Result<(Directory, Option<Follow>), BoxError> {
    let Some((cfg, every)) = registry else {
        return Ok((fallback, None));
    };
    let db = songbird_accounts::Db::connect(cfg).await?;
    let registry = Arc::new(songbird_accounts::Registry::connect(db).await?);
    #[cfg(feature = "private-groups")]
    if !registry.legacy_groups_empty().await? {
        return Err("prelaunch groups remain, refusing to start on this registry".into());
    }
    let generation = registry.store_generation().await?;
    let directory = Directory::from_registry(&registry).await?;
    tracing::info!(
        devices = directory.len(),
        "device directory loaded from the registry"
    );
    tracing::info!(generation, "store generation from the registry");
    Ok((directory, Some((registry, generation, every))))
}

/// Push jobs for offline devices.
async fn start_pusher(
    (client, secret, debounce): (redis::Client, [u8; 32], Duration),
    metrics: &DeliveryMetrics,
    stop: watch::Receiver<bool>,
) -> Result<(Pusher, tokio::task::JoinHandle<()>), BoxError> {
    let queue = songbird_jobs::Queue::connect(
        client,
        &secret,
        songbird_jobs::QueueConfig::new("delivery".into()),
    )
    .await?;
    let (pusher, rx) = Pusher::new(metrics.push());
    let task = tokio::spawn(songbird_delivery::push::run(
        Arc::new(queue),
        rx,
        debounce,
        metrics.push(),
        stop,
    ));
    tracing::info!("push jobs enabled");
    Ok((pusher, task))
}

/// The worker's device link.
async fn start_internal(
    (tls, listen): (LinkTls, std::net::SocketAddr),
    shared: Arc<Shared<AnyMailbox, AnyRouter>>,
    stop: watch::Receiver<bool>,
) -> Result<tokio::task::JoinHandle<()>, BoxError> {
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!("worker device link listening");
    Ok(tokio::spawn(songbird_link::serve(
        listener,
        tls,
        "worker.".into(),
        songbird_delivery::internal::handler(shared),
        Arc::new(songbird_link::LinkStats::default()),
        stop,
    )))
}

/// Connects the configured mailbox (on the storage runtime: its tasks stay there).
async fn open_mailbox(
    store: Store,
    max_per_device: usize,
    generation: u64,
    native: bool,
) -> Result<AnyMailbox, BoxError> {
    #[cfg(not(feature = "compio-ws"))]
    debug_assert!(!native);
    Ok(match store {
        Store::Surreal(cfg) => {
            #[cfg(feature = "compio-ws")]
            if native {
                return Ok(AnyMailbox::Surreal(
                    SurrealMailbox::connect_compio(*cfg).await?,
                ));
            }
            let m = SurrealMailbox::connect(*cfg).await?;
            tracing::info!("surrealdb mailbox connected");
            AnyMailbox::Surreal(m)
        }
        Store::Iggy(cfg) => {
            let m = IggyMailbox::connect(*cfg).await?;
            tracing::info!("iggy mailbox connected and replayed");
            AnyMailbox::Iggy(m)
        }
        Store::Memory => AnyMailbox::Memory(MemoryMailbox::new(max_per_device, generation)),
    })
}

/// Connects the configured router (on the storage runtime, where its tasks run).
async fn open_router(route: Route, native: bool) -> Result<AnyRouter, BoxError> {
    #[cfg(not(feature = "compio-ws"))]
    debug_assert!(!native);
    Ok(match route {
        Route::Local => AnyRouter::Local(LocalRouter::new()),
        Route::Valkey(cfg) => {
            let r = ValkeyRouter::connect(*cfg).await?;
            tracing::info!("valkey router connected");
            AnyRouter::Valkey(Box::new(r))
        }
        Route::Direct(direct) => {
            let (cfg, valkey) = *direct;
            #[cfg(feature = "compio-ws")]
            if native {
                return Ok(AnyRouter::Direct(
                    DirectRouter::compio_node(cfg, valkey).await?,
                ));
            }
            let r = DirectRouter::node(cfg, valkey).await?;
            tracing::info!(peers = r.peers_up(), "direct router joined");
            AnyRouter::Direct(r)
        }
    })
}

/// The mailbox's runtime, shut down in the background when dropped, on every path out of `run`
/// (dropping a runtime in place inside another runtime's context panics).
struct StorageRuntime(Option<tokio::runtime::Runtime>);

impl StorageRuntime {
    fn handle(&self) -> tokio::runtime::Handle {
        match &self.0 {
            Some(rt) => rt.handle().clone(),
            None => tokio::runtime::Handle::current(),
        }
    }
}

impl Drop for StorageRuntime {
    fn drop(&mut self) {
        if let Some(rt) = self.0.take() {
            rt.shutdown_background();
        }
    }
}

fn main() -> std::process::ExitCode {
    sockudo_ws::init_clock();
    songbird_service::main::<Delivery>()
}

/// The franking key from the secrets store, if configured.
fn franker(
    key: Option<&songbird_types::SecretRef>,
) -> Result<Option<songbird_send::Franker>, BoxError> {
    key.map(|k| {
        let secret = k.resolve_key32()?;
        songbird_send::Franker::from_secret(&secret)
            .map_err(|_| BoxError::from("franking key derivation failed"))
    })
    .transpose()
}
