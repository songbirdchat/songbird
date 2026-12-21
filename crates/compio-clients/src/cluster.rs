//! Redis Cluster primary routing. Destinations must be explicitly configured,
//! including TLS identity. Never send credentials to an advertised stranger.
use crate::{
    Endpoint, Error, Result,
    valkey::{Auth, Client, convert},
};
use redis::{Cmd, FromRedisValue, Value, cmd};
use std::net::{IpAddr, SocketAddr};

const SLOTS: usize = 16384;
const HOPS: usize = 5;

#[must_use]
pub fn slot(key: &[u8]) -> u16 {
    let tag = key.iter().position(|&b| b == b'{').and_then(|i| {
        let rest = key.get(i + 1..)?;
        rest.iter()
            .position(|&b| b == b'}')
            .filter(|&j| j != 0)
            .and_then(|j| rest.get(..j))
    });
    crc16::State::<crc16::XMODEM>::calculate(tag.unwrap_or(key)) & 0x3fff
}

#[derive(Debug)]
pub struct Cluster {
    nodes: Vec<(Endpoint, Client)>,
    owners: Vec<usize>,
}
impl Cluster {
    /// Initially route through the first node, learning MOVEDs lazily.
    /// Call refresh once at startup to prefill the entire slot map.
    pub fn new(endpoints: Vec<Endpoint>, auth: Option<&Auth>) -> Result<Self> {
        if endpoints.is_empty() || endpoints.len() > 1024 {
            return Err(Error::Invalid);
        }
        for (i, e) in endpoints.iter().enumerate() {
            if endpoints.iter().take(i).any(|other| other.addr == e.addr) {
                return Err(Error::Invalid);
            }
        }
        let nodes = endpoints
            .into_iter()
            .map(|e| (e.clone(), Client::new(e, auth.cloned())))
            .collect();
        Ok(Self {
            nodes,
            owners: vec![0; SLOTS],
        })
    }
    fn node(&self, addr: SocketAddr) -> Result<usize> {
        self.nodes
            .iter()
            .position(|(e, _)| e.addr == addr)
            .ok_or(Error::Redirect)
    }

    /// Install only a complete, nonoverlapping map from a known peer.
    pub async fn refresh(&mut self) -> Result<()> {
        let mut last = Error::Transport;
        for (endpoint, client) in &mut self.nodes {
            let ip = endpoint.addr.ip();
            match client
                .query::<Vec<Value>>(cmd("CLUSTER").arg("SLOTS"))
                .await
            {
                Ok(rows) => {
                    self.owners = self.parse_map(rows, ip)?;
                    return Ok(());
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn parse_map(&self, rows: Vec<Value>, seed: IpAddr) -> Result<Vec<usize>> {
        let mut map = vec![usize::MAX; SLOTS];
        for row in rows {
            let Value::Array(cols) = row else {
                return Err(Error::Protocol);
            };
            let [
                Value::Int(start),
                Value::Int(end),
                Value::Array(primary),
                ..,
            ] = cols.as_slice()
            else {
                return Err(Error::Protocol);
            };
            let [host, Value::Int(port), ..] = primary.as_slice() else {
                return Err(Error::Protocol);
            };
            let ip = match host {
                Value::Nil => seed,
                Value::BulkString(s) if s.is_empty() => seed,
                Value::BulkString(s) => std::str::from_utf8(s)
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .ok_or(Error::Redirect)?,
                _ => return Err(Error::Protocol),
            };
            let node = self.node(SocketAddr::new(
                ip,
                u16::try_from(*port).map_err(|_| Error::Protocol)?,
            ))?;
            let start = usize::try_from(*start).map_err(|_| Error::Protocol)?;
            let end = usize::try_from(*end).map_err(|_| Error::Protocol)?;
            let entries = map.get_mut(start..=end).ok_or(Error::Protocol)?;
            if entries.is_empty() || entries.iter().any(|&v| v != usize::MAX) {
                return Err(Error::Protocol);
            }
            entries.fill(node);
        }
        if map.contains(&usize::MAX) {
            return Err(Error::Protocol);
        }
        Ok(map)
    }

    /// Supply the routing key explicitly, including for scripts and multi-key commands.
    /// Follow only definite server redirections. Transport failures are never retried.
    pub async fn query<T: FromRedisValue>(&mut self, key: &[u8], command: &Cmd) -> Result<T> {
        let id = slot(key);
        let mut node = *self.owners.get(usize::from(id)).ok_or(Error::Invalid)?;
        let mut asking = false;
        for _ in 0..HOPS {
            let (ep, client) = self.nodes.get_mut(node).ok_or(Error::Invalid)?;
            let value = if asking {
                client.asking(command).await?
            } else {
                client.raw(command).await?
            };
            let Value::ServerError(ref error) = value else {
                return convert(value);
            };
            asking = match error.code() {
                "MOVED" => false,
                "ASK" => true,
                _ => return Err(Error::Redis),
            };
            let (reported, target) = error
                .details()
                .and_then(|s| s.split_once(' '))
                .ok_or(Error::Redirect)?;
            if reported.parse::<u16>().ok() != Some(id) {
                return Err(Error::Redirect);
            }
            let addr = if let Some(port) = target.strip_prefix(':') {
                SocketAddr::new(ep.addr.ip(), port.parse().map_err(|_| Error::Redirect)?)
            } else {
                target.parse().map_err(|_| Error::Redirect)?
            };
            node = self.node(addr)?;
            if !asking {
                *self.owners.get_mut(usize::from(id)).ok_or(Error::Invalid)? = node;
            }
        }
        Err(Error::Redirect)
    }
    /// One concurrent pipeline per primary, with results in caller order.
    /// Never replay a partial batch. MOVED/ASK stay visible as server errors
    /// so the caller can reconcile ordered writes and refresh the slot map.
    pub async fn pipeline(&mut self, calls: &[(&[u8], Cmd)]) -> Result<Vec<Result<Value>>> {
        if calls.is_empty() || calls.len() > crate::valkey::MAX_PIPE {
            return Err(Error::Limit);
        }
        let mut budget = crate::resp::MAX_BYTES;
        let mut parts = vec![Vec::new(); self.nodes.len()];
        for (i, (key, command)) in calls.iter().enumerate() {
            budget = crate::valkey::check(command, budget)?;
            let node = *self
                .owners
                .get(usize::from(slot(key)))
                .ok_or(Error::Invalid)?;
            parts
                .get_mut(node)
                .ok_or(Error::Invalid)?
                .push((i, command));
        }
        let mut results = vec![Err(Error::Protocol); calls.len()];
        let jobs = self
            .nodes
            .iter_mut()
            .zip(parts)
            .filter(|(_, part)| !part.is_empty())
            .map(|((_, client), part)| async move {
                let mut values = Vec::with_capacity(part.len());
                let status = client
                    .batch(part.iter().map(|(_, cmd)| *cmd), &mut values)
                    .await;
                (part, status, values)
            });
        for (part, status, values) in futures_util::future::join_all(jobs).await {
            let mut replies = values.into_iter();
            for (i, _) in part {
                *results.get_mut(i).ok_or(Error::Invalid)? =
                    status.and_then(|()| replies.next().ok_or(Error::Protocol));
            }
        }
        Ok(results)
    }

    pub async fn spublish(&mut self, channel: &[u8], payload: &[u8]) -> Result<u64> {
        self.query(channel, cmd("SPUBLISH").arg(channel).arg(payload))
            .await
    }

    pub fn primary(&self, key: &[u8]) -> Result<Endpoint> {
        let node = *self
            .owners
            .get(usize::from(slot(key)))
            .ok_or(Error::Invalid)?;
        Ok(self.nodes.get(node).ok_or(Error::Invalid)?.0.clone())
    }
}
