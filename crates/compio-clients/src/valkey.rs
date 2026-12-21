//! Single-owner command connection. Each command must produce exactly one RESP2 reply.
//! Use a separate Subscriber for push traffic. Never replay an ambiguous write.
use crate::{
    Endpoint, Error, Result, resp,
    transport::{Socket, deadline},
};
use bytes::BytesMut;
use crossfire::{mpsc, oneshot};
use redis::{Arg, Cmd, FromRedisValue, Value, cmd};
use secrecy::{ExposeSecret, SecretString};
use std::time::Instant;
use zeroize::Zeroize;

#[derive(Clone, Debug)]
pub struct Auth {
    pub username: Option<String>,
    pub password: SecretString,
}

pub(crate) struct Link {
    pub socket: Socket,
    pub buf: BytesMut,
}

impl Link {
    pub(crate) async fn open(endpoint: &Endpoint, auth: Option<&Auth>) -> Result<Self> {
        let mut link = Self {
            socket: endpoint.open().await?,
            buf: BytesMut::with_capacity(8192),
        };
        if let Some(auth) = auth {
            let mut login = cmd("AUTH");
            if let Some(user) = &auth.username {
                login.arg(user);
            }
            login.arg(auth.password.expose_secret());
            let mut wire = link.socket.write(login.get_packed_command()).await?;
            wire.zeroize();
            let mut budget = 4096;
            if link.read(&mut budget).await? != Value::Okay {
                return Err(Error::Auth);
            }
        }
        Ok(link)
    }
    pub(crate) async fn read(&mut self, budget: &mut usize) -> Result<Value> {
        resp::read(&mut self.socket, &mut self.buf, budget).await
    }
}

pub struct Client {
    endpoint: Endpoint,
    auth: Option<Auth>,
    link: Option<Link>,
    out: Vec<u8>,
    counts: Vec<u64>,
}
impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("connected", &self.link.is_some())
            .finish_non_exhaustive()
    }
}

pub(crate) const MAX_PIPE: usize = 1024;
const MAX_JOB: usize = 64 * 1024;
const BATCH: usize = 64;

pub(crate) fn check(c: &Cmd, limit: usize) -> Result<usize> {
    let Some(Arg::Simple(name)) = c.args_iter().next() else {
        return Err(Error::Invalid);
    };
    if name.is_empty()
        || name.len() > 128
        || c.is_no_response()
        || [
            b"SUBSCRIBE".as_slice(),
            b"PSUBSCRIBE",
            b"SSUBSCRIBE",
            b"UNSUBSCRIBE",
            b"PUNSUBSCRIBE",
            b"SUNSUBSCRIBE",
            b"MONITOR",
            b"HELLO",
            b"CLIENT",
            b"RESET",
            b"QUIT",
            b"SELECT",
            b"AUTH",
            b"MULTI",
            b"EXEC",
            b"WATCH",
            b"READONLY",
            b"READWRITE",
            b"ASKING",
            b"SYNC",
            b"PSYNC",
            b"SHUTDOWN",
        ]
        .iter()
        .any(|x| name.eq_ignore_ascii_case(x))
    {
        return Err(Error::Invalid);
    }
    let mut remaining = limit.saturating_sub(24);
    for arg in c.args_iter() {
        let n = match arg {
            Arg::Simple(v) => v.len(),
            Arg::Cursor => 20,
            _ => return Err(Error::Invalid),
        };
        remaining = remaining
            .checked_sub(n.saturating_add(24))
            .ok_or(Error::Limit)?;
    }
    Ok(remaining)
}

pub(crate) fn convert<T: FromRedisValue>(v: Value) -> Result<T> {
    T::from_redis_value(v.extract_error().map_err(|_| Error::Redis)?).map_err(|_| Error::Protocol)
}

impl Client {
    #[must_use]
    pub fn new(endpoint: Endpoint, auth: Option<Auth>) -> Self {
        Self {
            endpoint,
            auth,
            link: None,
            out: Vec::with_capacity(4096),
            counts: Vec::new(),
        }
    }
    pub async fn connect(&mut self) -> Result<()> {
        if self.link.is_none() {
            self.link = Some(
                deadline(
                    self.endpoint.timeout,
                    Link::open(&self.endpoint, self.auth.as_ref()),
                )
                .await?,
            );
        }
        Ok(())
    }

    pub async fn query<T: FromRedisValue>(&mut self, c: &Cmd) -> Result<T> {
        convert(self.raw(c).await?)
    }
    pub(crate) async fn raw(&mut self, c: &Cmd) -> Result<Value> {
        check(c, resp::MAX_BYTES)?;
        self.out.clear();
        c.write_packed_command(&mut self.out);
        self.exchange(1, |_, _| {}).await
    }

    pub(crate) async fn asking(&mut self, c: &Cmd) -> Result<Value> {
        check(c, resp::MAX_BYTES - 32)?;
        self.out.clear();
        self.out.extend_from_slice(b"*1\r\n$6\r\nASKING\r\n");
        c.write_packed_command(&mut self.out);
        let mut ok = false;
        let reply = self.exchange(2, |_, v| ok = v == Value::Okay).await?;
        if !ok {
            return Err(Error::Redirect);
        }
        Ok(reply)
    }

    /// The caller can inspect individual server errors without losing other replies.
    pub async fn pipeline(&mut self, commands: &[Cmd]) -> Result<Vec<Value>> {
        let mut values = Vec::new();
        self.batch(commands.iter(), &mut values).await?;
        Ok(values)
    }

    pub(crate) async fn batch<'a>(
        &mut self,
        commands: impl ExactSizeIterator<Item = &'a Cmd>,
        replies: &mut Vec<Value>,
    ) -> Result<()> {
        let n = commands.len();
        if n == 0 || n > MAX_PIPE {
            return Err(Error::Limit);
        }
        self.out.clear();
        for c in commands {
            check(c, resp::MAX_BYTES.saturating_sub(self.out.len()))?;
            c.write_packed_command(&mut self.out);
        }
        replies.clear();
        replies.reserve(n);
        let last = self.exchange(n, |_, v| replies.push(v)).await?;
        replies.push(last);
        Ok(())
    }

    // Only put a connection back after draining every reply. Dropping this
    // future, including on timeout, discards unread bytes with the socket.
    async fn exchange(&mut self, n: usize, mut push: impl FnMut(usize, Value)) -> Result<Value> {
        deadline(self.endpoint.timeout, async {
            let mut link = match self.link.take() {
                Some(s) => s,
                None => Link::open(&self.endpoint, self.auth.as_ref()).await?,
            };
            self.out = link.socket.write(std::mem::take(&mut self.out)).await?;
            let mut budget = resp::MAX_BYTES;
            for i in 1..n {
                push(i, link.read(&mut budget).await?);
            }
            let last = link.read(&mut budget).await?;
            if !link.buf.is_empty() {
                return Err(Error::Protocol);
            }
            self.link = Some(link);
            Ok(last)
        })
        .await
    }

    /// Encode binary fields directly into the reusable outbound slab.
    /// No command objects or newly allocated reply vector in steady state.
    pub async fn publish_batch(&mut self, messages: &[(&[u8], &[u8])]) -> Result<&[u64]> {
        if messages.is_empty() || messages.len() > MAX_PIPE {
            return Err(Error::Limit);
        }
        self.out.clear();
        let mut digits = itoa::Buffer::new();
        for &(channel, data) in messages {
            if channel.len().saturating_add(data.len()).saturating_add(64)
                > resp::MAX_BYTES - self.out.len()
            {
                return Err(Error::Limit);
            }
            self.out.extend_from_slice(b"*3\r\n$7\r\nPUBLISH\r\n");
            for value in [channel, data] {
                self.out.push(b'$');
                self.out
                    .extend_from_slice(digits.format(value.len()).as_bytes());
                self.out.extend_from_slice(b"\r\n");
                self.out.extend_from_slice(value);
                self.out.extend_from_slice(b"\r\n");
            }
        }
        let mut counts = std::mem::take(&mut self.counts);
        counts.clear();
        counts.reserve(messages.len());
        let mut record = |v: Value| {
            if let Value::Int(n) = v
                && let Ok(n) = u64::try_from(n)
            {
                counts.push(n);
            }
        };
        let last = self.exchange(messages.len(), |_, v| record(v)).await?;
        record(last);
        self.counts = counts;
        if self.counts.len() != messages.len() {
            return Err(Error::Redis);
        }
        Ok(&self.counts)
    }

    pub async fn publish(&mut self, channel: &[u8], payload: &[u8]) -> Result<u64> {
        self.publish_batch(&[(channel, payload)])
            .await?
            .first()
            .copied()
            .ok_or(Error::Protocol)
    }
}

struct Job {
    command: Cmd,
    expires: Instant,
    reply: oneshot::TxOneshot<Result<Value>>,
}

/// A cloneable handle to a single Compio task. Admission is nonblocking.
/// The task drains queued calls in batches without waiting for a timer.
#[derive(Clone)]
pub struct Manager {
    tx: crossfire::MAsyncTx<mpsc::Array<Job>>,
    timeout: std::time::Duration,
}
impl std::fmt::Debug for Manager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Manager")
    }
}
impl Manager {
    pub fn start(mut client: Client, capacity: usize) -> Result<Self> {
        if !(1..=1024).contains(&capacity) {
            return Err(Error::Limit);
        }
        let timeout = client.endpoint.timeout;
        let (tx, rx) = mpsc::bounded_async::<Job>(capacity);
        compio::runtime::spawn(async move {
            let mut batch = Vec::with_capacity(BATCH);
            let mut replies = Vec::with_capacity(BATCH);
            while let Ok(first) = rx.recv().await {
                batch.push(first);
                while batch.len() < BATCH {
                    let Ok(next) = rx.try_recv() else {
                        break;
                    };
                    batch.push(next);
                }
                let now = Instant::now();
                batch.retain(|job| !job.reply.is_disconnected() && job.expires > now);
                if batch.is_empty() {
                    continue;
                }
                match client
                    .batch(batch.iter().map(|j| &j.command), &mut replies)
                    .await
                {
                    Ok(()) => {
                        for (job, v) in batch.drain(..).zip(replies.drain(..)) {
                            job.reply.send(Ok(v));
                        }
                    }
                    Err(e) => {
                        for job in batch.drain(..) {
                            job.reply.send(Err(e));
                        }
                    }
                }
            }
        })
        .detach();
        Ok(Self { tx, timeout })
    }
    pub async fn query<T: FromRedisValue>(&self, command: Cmd) -> Result<T> {
        check(&command, MAX_JOB)?;
        let (reply, rx) = oneshot::oneshot();
        let expires = Instant::now() + self.timeout;
        self.tx
            .try_send(Job {
                command,
                expires,
                reply,
            })
            .map_err(|e| match e {
                crossfire::TrySendError::Full(_) => Error::Busy,
                crossfire::TrySendError::Disconnected(_) => Error::Closed,
            })?;
        let result = compio::time::timeout_at(expires, rx.recv_async())
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|_| {
                if Instant::now() >= expires {
                    Error::Timeout
                } else {
                    Error::Closed
                }
            })?;
        convert(result?)
    }
}
