//! Reconnect after a Valkey restart so lease renewal and publishing can resume.
//!
//! Commands go through one multiplexed connection; when a command fails because the connection
//! dropped, timed out or hit an I/O error, the connection is discarded and the next command
//! connects again. The failing command is not retried here: callers decide (a publish is best
//! effort, a lease renewal runs again next round).

use std::time::Duration;

use redis::aio::MultiplexedConnection;
use redis::{FromRedisValue, RedisResult};

/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// A self-healing command connection.
pub struct ValkeyConn {
    #[cfg(feature = "compio-gate")]
    native: Option<flume::Sender<Command>>,
    client: redis::Client,
    current: tokio::sync::Mutex<Option<MultiplexedConnection>>,
}

impl std::fmt::Debug for ValkeyConn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValkeyConn").finish_non_exhaustive()
    }
}

fn io_failure(e: &redis::RedisError) -> bool {
    e.is_io_error() || e.is_connection_dropped() || e.is_timeout() || e.is_connection_refusal()
}

impl ValkeyConn {
    /// Connects now (so a bad address or password fails at start-up).
    ///
    /// # Errors
    /// Connecting failed.
    pub async fn connect(client: redis::Client) -> RedisResult<Self> {
        let c = Self::open(&client).await?;
        Ok(Self {
            #[cfg(feature = "compio-gate")]
            native: None,
            client,
            current: tokio::sync::Mutex::new(Some(c)),
        })
    }

    async fn open(client: &redis::Client) -> RedisResult<MultiplexedConnection> {
        match tokio::time::timeout(CONNECT_TIMEOUT, client.get_multiplexed_async_connection()).await
        {
            Ok(r) => r,
            Err(_) => Err(redis::RedisError::from(std::io::Error::from(
                std::io::ErrorKind::TimedOut,
            ))),
        }
    }

    async fn get(&self) -> RedisResult<MultiplexedConnection> {
        let mut cur = self.current.lock().await;
        if let Some(c) = cur.as_ref() {
            return Ok(c.clone());
        }
        let c = Self::open(&self.client).await?;
        *cur = Some(c.clone());
        Ok(c)
    }

    async fn forget(&self) {
        *self.current.lock().await = None;
    }

    /// Runs a command; a connection failure discards the connection for the next one.
    ///
    /// # Errors
    /// The command or the connection failed.
    pub async fn query<T: FromRedisValue>(&self, cmd: &redis::Cmd) -> RedisResult<T> {
        #[cfg(feature = "compio-gate")]
        if let Some(tx) = &self.native {
            let (send, recv) = flume::bounded(1);
            tx.try_send((cmd.get_packed_command(), send))
                .map_err(|_| closed())?;
            let v = recv.recv_async().await.map_err(|_| closed())??;
            return Ok(T::from_redis_value(v)?);
        }
        let mut c = self.get().await?;
        let r = cmd.query_async(&mut c).await;
        if let Err(e) = &r
            && io_failure(e)
        {
            self.forget().await;
        }
        r
    }

    /// Runs a pipeline; as [`ValkeyConn::query`].
    ///
    /// # Errors
    /// The pipeline or the connection failed.
    pub async fn query_pipe<T: FromRedisValue>(&self, pipe: &redis::Pipeline) -> RedisResult<T> {
        #[cfg(feature = "compio-gate")]
        if self.native.is_some() {
            return Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into());
        }
        let mut c = self.get().await?;
        let r = pipe.query_async(&mut c).await;
        if let Err(e) = &r
            && io_failure(e)
        {
            self.forget().await;
        }
        r
    }
}

#[cfg(feature = "compio-gate")]
type Command = (Vec<u8>, flume::Sender<RedisResult<redis::Value>>);
#[cfg(feature = "compio-gate")]
fn closed() -> redis::RedisError {
    std::io::Error::from(std::io::ErrorKind::WouldBlock).into()
}

#[cfg(feature = "compio-gate")]
impl ValkeyConn {
    /// Bounded single-command pool for the delivery policy gate. Keep redis-rs
    /// TLS, ACLs and socket timeouts off the session reactors. Never replay a
    /// failed operation, since it may already have spent a rate-limit token.
    ///
    /// # Errors
    /// Returns reactor, connection and authentication errors.
    pub async fn connect_compio_gate(client: redis::Client) -> RedisResult<Self> {
        use redis::ConnectionLike as _;
        fn open(c: &redis::Client) -> RedisResult<redis::Connection> {
            let conn = c.get_connection_with_timeout(CONNECT_TIMEOUT)?;
            conn.set_read_timeout(Some(CONNECT_TIMEOUT))?;
            conn.set_write_timeout(Some(CONNECT_TIMEOUT))?;
            Ok(conn)
        }
        let (ready, started) = flume::bounded(1);
        let (tx, rx) = flume::bounded::<Command>(256);
        let source = client.clone();
        std::thread::Builder::new()
            .name("compio-gate".into())
            .spawn(move || {
                let rt = match compio::runtime::Runtime::new() {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready.send(Err(e.into()));
                        return;
                    }
                };
                let first = match open(&source) {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                rt.block_on(async move {
                    let mut first = Some(first);
                    let mut jobs = Vec::new();
                    for _ in 0..8 {
                        let mut connection = first.take();
                        let rx = rx.clone();
                        let source = source.clone();
                        jobs.push(compio::runtime::spawn(async move {
                            while let Ok((cmd, reply)) = rx.recv_async().await {
                                let client = source.clone();
                                let current = connection.take();
                                let result = compio::runtime::spawn_blocking(move || {
                                    let mut c = match current {
                                        Some(c) => c,
                                        None => open(&client)?,
                                    };
                                    let value = c.req_packed_command(&cmd)?;
                                    Ok::<_, redis::RedisError>((c, value))
                                })
                                .await;
                                let _ = reply.send(match result {
                                    Ok(Ok((c, v))) => {
                                        connection = Some(c);
                                        Ok(v)
                                    }
                                    Ok(Err(e)) => Err(e),
                                    Err(_) => Err(closed()),
                                });
                            }
                        }));
                    }
                    for job in jobs {
                        let _ = job.await;
                    }
                });
            })?;
        started.recv_async().await.map_err(|_| closed())??;
        Ok(Self {
            client,
            native: Some(tx),
            current: tokio::sync::Mutex::new(None),
        })
    }
}
