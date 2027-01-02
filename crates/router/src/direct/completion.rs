//! A node owns one Compio reactor for its multiplexed links. No session
//! is moved to this thread. Only framed peer requests cross the queue.
use super::*;
use compio::{
    net::TcpListener,
    runtime::{Runtime, spawn, spawn_blocking},
    time::{sleep, timeout},
};
use futures_channel::oneshot;
use std::io;

impl DirectRouter {
    /// Start a direct router with Compio on both sides of each TLS link.
    ///
    /// # Errors
    /// Listener setup, reactor startup or initial membership registration failed.
    pub async fn compio_node(
        cfg: NodeConfig,
        client: redis::Client,
    ) -> Result<Self, DirectRouterError> {
        Self::start_compio(
            cfg.tls.clone(),
            cfg.members_key.clone(),
            Some(cfg),
            client,
            #[cfg(feature = "fdb-owners")]
            None,
        )
        .await
    }

    /// Use the mailbox cluster for short-lived routing leases.
    /// # Errors
    /// Listener setup, reactor startup or registration failed.
    #[cfg(feature = "fdb-owners")]
    pub async fn compio_node_with_owners(
        cfg: NodeConfig,
        client: redis::Client,
        store: songbird_mailbox::fdb::owners::Owners,
    ) -> Result<Self, DirectRouterError> {
        let leases = leases::Leases::new(store, cfg.advertise.id())?;
        Self::start_compio(
            cfg.tls.clone(),
            cfg.members_key.clone(),
            Some(cfg),
            client,
            Some(leases),
        )
        .await
    }

    /// Sender-only membership and TLS links. This process never advertises a listener.
    ///
    /// # Errors
    /// Returns reactor and membership errors.
    pub async fn compio_sender(
        tls: LinkTls,
        key: &str,
        client: redis::Client,
    ) -> Result<Self, DirectRouterError> {
        Self::start_compio(
            tls,
            key.to_owned(),
            None,
            client,
            #[cfg(feature = "fdb-owners")]
            None,
        )
        .await
    }
    async fn start_compio(
        tls: LinkTls,
        key: String,
        cfg: Option<NodeConfig>,
        client: redis::Client,
        #[cfg(feature = "fdb-owners")] leases: Option<leases::Leases>,
    ) -> Result<Self, DirectRouterError> {
        let (ready, result) = oneshot::channel();
        let (finish, finished) = flume::bounded::<()>(0);
        let (stop, mut stopping) = watch::channel(false);
        let inner = Arc::new(Inner {
            native: true,
            next_batch: AtomicU64::default(),
            #[cfg(feature = "fdb-owners")]
            leases,
            local: LocalRouter::new(),
            peers: ArcSwap::from_pointee(Vec::new()),
            hints: papaya::HashMap::new(),
            tls,
            me: cfg.as_ref().map(|c| c.advertise.encode()),
            stats: Arc::default(),
        });
        let router = Self {
            inner: inner.clone(),
            valkey: None,
            members_key: Arc::from(key.as_str()),
            stop: stop.clone(),
            finished: Some(finished),
        };
        std::thread::Builder::new()
            .name("delivery-links".into())
            .spawn(move || {
                let _finish = finish;
                let rt = match Runtime::new() {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready.send(Err(e.into()));
                        return;
                    }
                };
                rt.block_on(async move {
                    #[cfg(feature = "fdb-owners")]
                    if inner.has_directory() {
                        spawn(leases::Leases::maintain(inner.clone())).detach();
                    }
                    let mut membership = Membership {
                        client,
                        conn: None,
                        key,
                        me: inner.me.clone(),
                    };
                    let start = async {
                        if let Some(cfg) = cfg {
                            start_listener(&inner, cfg).await?;
                        }
                        let listed = membership.update(false).await?;
                        inner.meet(&listed, &stop);
                        let peers = inner.peers.load_full();
                        let _ = timeout(MEET_TIMEOUT, async {
                            while peers.iter().any(|p| p.state() != State::Up) {
                                sleep(Duration::from_millis(5)).await;
                            }
                        })
                        .await;
                        Ok::<_, DirectRouterError>(())
                    }
                    .await;
                    let success = start.is_ok();
                    if ready.send(start).is_ok() && success {
                        loop {
                            futures_util::select_biased! {
                                _=stopping.wait_for(|v|*v).fuse()=>break,
                                ()=sleep(REFRESH).fuse()=>{},
                            }
                            if let Ok(listed) = membership.update(false).await {
                                inner.meet(&listed, &stop);
                            }
                        }
                    }
                    if success {
                        #[cfg(feature = "fdb-owners")]
                        let _ = timeout(MEMBER_TTL, async {
                            while inner.stats.pending_leases.load(Ordering::Acquire) > 0 {
                                sleep(Duration::from_millis(5)).await;
                            }
                        })
                        .await;
                        let _ = membership.update(true).await;
                    }
                });
            })?;
        result
            .await
            .map_err(|_| io::Error::other("peer reactor stopped during startup"))??;
        Ok(router)
    }
}

async fn start_listener(inner: &Arc<Inner>, cfg: NodeConfig) -> io::Result<()> {
    let listener = TcpListener::bind(cfg.listen).await?;
    let admit = std::iter::once(("delivery.".to_owned(), Rights::Node))
        .chain(
            cfg.senders
                .into_iter()
                .filter(|p| p != "delivery.")
                .map(|p| (p, Rights::Sender)),
        )
        .map(|(prefix, rights)| Admit {
            prefix,
            handler: handler(inner, rights),
        })
        .collect();
    spawn(songbird_link::completion::serve(
        listener,
        cfg.tls,
        admit,
        Arc::default(),
    ))
    .detach();
    Ok(())
}

// Membership is control traffic only. Reuse redis-rs authentication, TLS
// and ACL handling on a blocking worker, keeping the ring available for I/O.
struct Membership {
    client: redis::Client,
    conn: Option<redis::Connection>,
    key: String,
    me: Option<String>,
}
impl Membership {
    async fn update(&mut self, leave: bool) -> Result<Vec<String>, DirectRouterError> {
        let (client, previous, key, me) = (
            self.client.clone(),
            self.conn.take(),
            self.key.clone(),
            self.me.clone(),
        );
        let result = spawn_blocking(move || {
            let mut connection = if let Some(c) = previous {
                c
            } else {
                let c = client.get_connection_with_timeout(MEMBER_TTL)?;
                c.set_read_timeout(Some(MEMBER_TTL))?;
                c.set_write_timeout(Some(MEMBER_TTL))?;
                c
            };
            let list = if let Some(me) = me {
                if leave {
                    redis::cmd("ZREM")
                        .arg(key)
                        .arg(me)
                        .query::<()>(&mut connection)?;
                    Vec::new()
                } else {
                    members::beat_command(&key, &me, MEMBER_TTL)
                        .query::<(i64, Vec<String>)>(&mut connection)?
                        .1
                }
            } else if leave {
                Vec::new()
            } else {
                members::list_command(&key).query(&mut connection)?
            };
            Ok::<_, redis::RedisError>((connection, list))
        })
        .await
        .map_err(|_| io::Error::other("membership worker stopped"))??;
        self.conn = Some(result.0);
        Ok(result.1)
    }
}
