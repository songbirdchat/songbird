//! Dedicated RESP2 subscriptions. A disconnect or cancelled read is explicit:
//! reconnect, then drain durable mailboxes for any missed notifications.
use crate::{
    Endpoint, Error, Result,
    resp::MAX_BYTES,
    transport::deadline,
    valkey::{Auth, Link},
};
use redis::{Value, cmd};
use std::collections::{HashMap, VecDeque};

const MAX_CHANNELS: usize = 16384;
const MAX_CHANNEL_LEN: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Classic,
    Sharded,
}

pub struct Message {
    pub channel: Vec<u8>,
    pub payload: Vec<u8>,
}
impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Message")
    }
}

enum Event {
    Message(Message),
    Confirmed,
}
impl Mode {
    fn verb(self, sub: bool) -> &'static str {
        match (self, sub) {
            (Self::Classic, true) => "SUBSCRIBE",
            (Self::Classic, false) => "UNSUBSCRIBE",
            (Self::Sharded, true) => "SSUBSCRIBE",
            (Self::Sharded, false) => "SUNSUBSCRIBE",
        }
    }

    fn decode(self, v: Value, ack: Option<(bool, &[u8])>) -> Result<Event> {
        if matches!(v, Value::ServerError(_)) {
            return Err(Error::Redis);
        }
        let Value::Array(values) = v else {
            return Err(Error::Protocol);
        };
        let [Value::BulkString(kind), Value::BulkString(channel), data]: [Value; 3] =
            values.try_into().map_err(|_| Error::Protocol)?
        else {
            return Err(Error::Protocol);
        };
        if let Some((sub, expected)) = ack
            && kind.eq_ignore_ascii_case(self.verb(sub).as_bytes())
            && channel == expected
            && matches!(data,Value::Int(n) if n>=0)
        {
            return Ok(Event::Confirmed);
        }
        let expected = match self {
            Self::Classic => b"message".as_slice(),
            Self::Sharded => b"smessage",
        };
        if kind != expected || channel.len() > MAX_CHANNEL_LEN {
            return Err(Error::Protocol);
        }
        let Value::BulkString(payload) = data else {
            return Err(Error::Protocol);
        };
        Ok(Event::Message(Message { channel, payload }))
    }
}

pub struct Subscriber {
    endpoint: Endpoint,
    auth: Option<Auth>,
    mode: Mode,
    link: Option<Link>,
    subscriptions: HashMap<Vec<u8>, u32>,
    queued: VecDeque<Message>,
    queued_bytes: usize,
}
impl std::fmt::Debug for Subscriber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscriber")
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}
impl Subscriber {
    pub async fn connect(endpoint: Endpoint, auth: Option<Auth>, mode: Mode) -> Result<Self> {
        let link = deadline(endpoint.timeout, Link::open(&endpoint, auth.as_ref())).await?;
        Ok(Self {
            endpoint,
            auth,
            mode,
            link: Some(link),
            subscriptions: HashMap::new(),
            queued: VecDeque::new(),
            queued_bytes: 0,
        })
    }

    pub async fn subscribe(&mut self, channel: &[u8]) -> Result<()> {
        if self.link.is_none() {
            return Err(Error::Closed);
        }
        if let Some(n) = self.subscriptions.get_mut(channel) {
            *n = n.checked_add(1).ok_or(Error::Limit)?;
            return Ok(());
        }
        if self.subscriptions.len() >= MAX_CHANNELS
            || channel.is_empty()
            || channel.len() > MAX_CHANNEL_LEN
        {
            return Err(Error::Limit);
        }
        self.change(channel, true).await?;
        self.subscriptions.insert(channel.to_vec(), 1);
        Ok(())
    }

    pub async fn unsubscribe(&mut self, channel: &[u8]) -> Result<()> {
        let n = self.subscriptions.get_mut(channel).ok_or(Error::Invalid)?;
        if *n > 1 {
            *n -= 1;
            return Ok(());
        }
        if self.link.is_some() {
            self.change(channel, false).await?;
        }
        self.subscriptions.remove(channel);
        Ok(())
    }

    async fn change(&mut self, channel: &[u8], sub: bool) -> Result<()> {
        let mut link = self.link.take().ok_or(Error::Closed)?;
        deadline(self.endpoint.timeout, async {
            let command = cmd(self.mode.verb(sub)).arg(channel).get_packed_command();
            link.socket.write(command).await?;
            loop {
                let mut budget = MAX_BYTES;
                match self
                    .mode
                    .decode(link.read(&mut budget).await?, Some((sub, channel)))?
                {
                    Event::Confirmed => return Ok(()),
                    Event::Message(m) => {
                        let n = m.channel.len() + m.payload.len();
                        if self.queued.len() >= 1024 || n > MAX_BYTES - self.queued_bytes {
                            return Err(Error::Busy);
                        }
                        self.queued_bytes += n;
                        self.queued.push_back(m);
                    }
                }
            }
        })
        .await?;
        self.link = Some(link);
        Ok(())
    }

    /// Rebuild subscriptions from confirmed local state. Reconcile from the
    /// mailbox after this returns, even if the new TCP connection succeeded.
    pub async fn reconnect(&mut self) -> Result<()> {
        self.link = None;
        let mut next = Self::connect(self.endpoint.clone(), self.auth.clone(), self.mode).await?;
        for channel in self.subscriptions.keys() {
            next.change(channel, true).await?;
        }
        next.subscriptions = std::mem::take(&mut self.subscriptions);
        *self = next;
        Ok(())
    }

    pub async fn recv(&mut self) -> Result<Message> {
        if let Some(m) = self.queued.pop_front() {
            self.queued_bytes -= m.channel.len() + m.payload.len();
            return Ok(m);
        }
        let mut link = self.link.take().ok_or(Error::Closed)?;
        let mut budget = MAX_BYTES;
        let Event::Message(m) = self.mode.decode(link.read(&mut budget).await?, None)? else {
            return Err(Error::Protocol);
        };
        self.link = Some(link);
        Ok(m)
    }
}
