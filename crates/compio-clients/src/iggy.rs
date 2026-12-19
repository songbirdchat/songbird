//! Single-shard Iggy VSR client. The caller owns producer identity, epochs and retries.
//! Uses the same wire types as the 0.12.0 SDK without linking its async driver.
use crate::{
    Endpoint, Error, Result,
    transport::{Socket, deadline},
};
use bytes::BytesMut;
use compio::buf::{IntoInner as _, IoBuf as _};
use iggy_binary_protocol as wire;
use secrecy::{ExposeSecret, SecretString};
use wire::{
    Command, HEADER_SIZE, Operation, ReplyHeader, RequestHeader, WireDecode, WireEncode,
    codes::{
        GET_PARTITION_ROUTE_CODE, LOGIN_REGISTER_CODE, PING_CODE, POLL_MESSAGES_CODE,
        SEND_MESSAGES_CODE, STORE_CONSUMER_OFFSET_CODE,
    },
    primitives::{
        ack_level::AckLevel,
        consumer::WireConsumer,
        identifier::{WireIdentifier, WireName},
        partition_history::PartitionContext,
        partitioning::WirePartitioning,
        polling_strategy::WirePollingStrategy,
    },
    requests::{
        consumer_offsets::StoreConsumerOffsetRequest,
        messages::{GetPartitionRouteRequest, PollMessagesRequest, SendMessagesEncoder},
        users::login_register::{BindSecret, LoginRegisterRequest},
    },
    responses::{
        messages::{
            PartitionRouteResponse, PollMessagesResponse, SendMessagesConfirmationResponse,
        },
        users::LoginRegisterResponse,
    },
    version::{ClientVersionInfo, IGGY_PROTOCOL_VERSION, is_protocol_compatible},
};
pub use wire::{batch::BatchProducer, requests::messages::RawMessage};
use zeroize::Zeroize;

const MAX_FRAME: usize = 32 << 20;
const MAX_RECORDS: usize = 4096;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_lengths_and_unrelated_confirmations() {
        let mut reply = ReplyHeader {
            command: Command::Reply,
            operation: Operation::NonReplicated,
            size: 256,
            request: 8,
            ..Default::default()
        };
        let request = RequestHeader {
            request: 7,
            ..Default::default()
        };
        assert_eq!(validate(&request, &reply, &[]), Err(Error::Protocol));
        reply.request = 7;
        reply.size = 255;
        assert_eq!(validate(&request, &reply, &[]), Err(Error::Protocol));
        reply.size = 256;
        reply.status = 42;
        assert_eq!(validate(&request, &reply, &[]), Err(Error::Iggy(42)));
        reply.status = 0;
        reply.operation = Operation::SendMessages;
        assert_eq!(validate(&request, &reply, &[]), Err(Error::Protocol));
    }
}

fn validate<'a>(req: &RequestHeader, h: &ReplyHeader, body: &'a [u8]) -> Result<&'a [u8]> {
    if h.command != Command::Reply
        || h.request != req.request
        || usize::try_from(h.size).ok() != Some(HEADER_SIZE + body.len())
    {
        return Err(Error::Protocol);
    }
    if h.status != 0 {
        return Err(Error::Iggy(h.status));
    }
    if h.operation.request_operation() != req.operation
        || (h.has_committed_result()
            && (h.client != req.client
                || h.request_checksum != req.request_checksum
                || h.partition_incarnation != req.partition_incarnation
                || h.op == 0
                || h.commit != h.op))
    {
        return Err(Error::Protocol);
    }
    if h.operation.is_result_framed() || h.operation == Operation::Register {
        match wire::result_code(body).ok_or(Error::Protocol)? {
            0 => body
                .get(wire::result_section_len(body).ok_or(Error::Protocol)?..)
                .ok_or(Error::Protocol),
            code => Err(Error::Iggy(code)),
        }
    } else {
        Ok(body)
    }
}

fn decode<T: WireDecode>(body: &[u8]) -> Result<T> {
    let (v, count) = T::decode(body)?;
    if count != body.len() {
        return Err(Error::Protocol);
    }
    Ok(v)
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut buf = [0; N];
    getrandom::fill(&mut buf).map_err(|_| Error::Invalid)?;
    Ok(buf)
}

/// A route is bound to the incarnation captured on first discovery.
/// Reuse this value when reconnecting. Never silently follow a recreated topic.
#[derive(Clone)]
pub struct Partition {
    route: GetPartitionRouteRequest,
    context: PartitionContext,
}
impl std::fmt::Debug for Partition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Partition")
    }
}

/// Only one request in flight per connection. Cancellation invalidates the session.
pub struct Client {
    socket: Option<Socket>,
    id: u128,
    session: u64,
    seq: u64,
    timeout: std::time::Duration,
    out: BytesMut,
    input: BytesMut,
}
impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Iggy")
            .field("connected", &self.socket.is_some())
            .finish_non_exhaustive()
    }
}

impl Client {
    pub async fn connect(endpoint: &Endpoint, user: &str, password: SecretString) -> Result<Self> {
        if password.expose_secret().len() > 255 {
            return Err(Error::Invalid);
        }
        let id = u128::from_le_bytes(random()?);
        if id == 0 {
            return Err(Error::Invalid);
        }
        let login = LoginRegisterRequest {
            version_info: ClientVersionInfo {
                protocol_version: IGGY_PROTOCOL_VERSION,
                sdk_name: WireName::new("songbird")?,
                sdk_version: WireName::new(env!("CARGO_PKG_VERSION"))?,
            },
            username: WireName::new(user)?,
            password,
            bind_secret: BindSecret::new(Box::new(random()?)),
            client_context: None,
        };
        let mut c = Self {
            socket: Some(deadline(endpoint.timeout, endpoint.open()).await?),
            id,
            session: 0,
            seq: 0,
            timeout: endpoint.timeout,
            out: BytesMut::with_capacity(8192),
            input: BytesMut::with_capacity(8192),
        };
        c.prepare(&login)?;
        let response: LoginRegisterResponse = decode(c.call(LOGIN_REGISTER_CODE, None).await?)?;
        c.out.as_mut().zeroize();
        if response.session == 0 || !is_protocol_compatible(response.server_protocol_version) {
            return Err(Error::Auth);
        }
        c.session = response.session;
        Ok(c)
    }

    fn prepare(&mut self, msg: &impl WireEncode) -> Result<()> {
        if msg.encoded_size() > MAX_FRAME - HEADER_SIZE {
            return Err(Error::Limit);
        }
        self.out.clear();
        self.out.resize(HEADER_SIZE, 0);
        msg.encode(&mut self.out);
        Ok(())
    }

    async fn call(&mut self, code: u32, context: Option<PartitionContext>) -> Result<&[u8]> {
        let mut req = RequestHeader::for_request(
            code,
            self.id,
            self.seq,
            self.session,
            self.out.get(HEADER_SIZE..).ok_or(Error::Protocol)?,
        )?;
        if let Some(ctx) = context {
            ctx.stamp(&mut req);
        }
        self.seq = self.seq.checked_add(1).ok_or(Error::Limit)?;
        self.out
            .get_mut(..HEADER_SIZE)
            .ok_or(Error::Protocol)?
            .copy_from_slice(bytemuck::bytes_of(&req));
        let mut s = self.socket.take().ok_or(Error::Closed)?;
        let response = deadline(self.timeout, async {
            self.out = s.write(std::mem::take(&mut self.out)).await?;
            self.input.clear();
            let b = &mut self.input;
            let mut size = None;
            loop {
                let start = b.len();
                let limit = size.unwrap_or(8192);
                let n = (limit - start).min(65536);
                b.reserve(n);
                let target = std::mem::take(b).slice(start..start + n);
                *b = s.read(target).await?.into_inner();
                if b.len() >= HEADER_SIZE {
                    let len = wire::read_size_field(b)
                        .and_then(|v| usize::try_from(v).ok())
                        .ok_or(Error::Protocol)?;
                    if len > MAX_FRAME {
                        return Err(Error::Limit);
                    }
                    if len < b.len() {
                        return Err(Error::Protocol);
                    }
                    if len == b.len() {
                        break;
                    }
                    size = Some(len);
                }
            }
            let h = bytemuck::checked::try_pod_read_unaligned::<ReplyHeader>(
                b.get(..HEADER_SIZE).ok_or(Error::Protocol)?,
            )
            .map_err(|_| Error::Protocol)?;
            let payload = validate(&req, &h, b.get(HEADER_SIZE..).ok_or(Error::Protocol)?)?;
            Ok(b.len() - payload.len())
        })
        .await;
        if matches!(response, Ok(_) | Err(Error::Iggy(_))) {
            self.socket = Some(s);
        }
        let offset = response?;
        self.input.get(offset..).ok_or(Error::Protocol)
    }

    pub async fn ping(&mut self) -> Result<()> {
        self.out.clear();
        self.out.resize(HEADER_SIZE, 0);
        self.call(PING_CODE, None).await?;
        Ok(())
    }

    pub async fn partition(&mut self, stream: &str, topic: &str, id: u32) -> Result<Partition> {
        let route = GetPartitionRouteRequest {
            stream_id: WireIdentifier::named(stream)?,
            topic_id: WireIdentifier::named(topic)?,
            partition_id: id,
        };
        // A new topic may not be visible on the chosen shard yet. The pinned
        // protocol uses 58 for TransientNotAccepted. Retry only this read.
        let response: PartitionRouteResponse = deadline(self.timeout, async {
            for delay in [1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024] {
                self.prepare(&route)?;
                match self.call(GET_PARTITION_ROUTE_CODE, None).await {
                    Err(Error::Iggy(58)) => {
                        compio::time::sleep(std::time::Duration::from_millis(delay)).await;
                    }
                    result => return decode(result?),
                }
            }
            Err(Error::Iggy(58))
        })
        .await?;
        if response.incarnation == 0 || id >= response.partitions_count {
            return Err(Error::Protocol);
        }
        Ok(Partition {
            route,
            context: response.context(),
        })
    }

    /// One encoded batch and one socket write. Advance producer sequence only after success.
    pub async fn append(
        &mut self,
        p: &Partition,
        producer: Option<BatchProducer>,
        messages: &[RawMessage<'_>],
    ) -> Result<u64> {
        if messages.is_empty() || messages.len() > MAX_RECORDS {
            return Err(Error::Limit);
        }
        let r = &p.route;
        let part = WirePartitioning::PartitionId(r.partition_id);
        let n = SendMessagesEncoder::encoded_size(&r.stream_id, &r.topic_id, &part, messages);
        if n > MAX_FRAME - HEADER_SIZE {
            return Err(Error::Limit);
        }
        self.out.clear();
        self.out.reserve(n + HEADER_SIZE);
        self.out.resize(HEADER_SIZE, 0);
        SendMessagesEncoder::encode_with_producer(
            &mut self.out,
            &r.stream_id,
            &r.topic_id,
            &part,
            producer,
            messages,
        )?;
        let body = self.call(SEND_MESSAGES_CODE, Some(p.context)).await?;
        let [1, 0, 0, 0, rest @ ..] = body else {
            return Err(Error::Protocol);
        };
        let confirmation: SendMessagesConfirmationResponse = decode(rest)?;
        if confirmation.partition_id != r.partition_id {
            return Err(Error::Protocol);
        }
        Ok(confirmation.base_offset)
    }

    /// Borrow payloads from the receive slab until the next request.
    pub async fn poll(
        &mut self,
        p: &Partition,
        consumer: u32,
        offset: u64,
        count: u32,
    ) -> Result<PollMessagesResponse<'_>> {
        if count == 0 || usize::try_from(count).map_err(|_| Error::Limit)? > MAX_RECORDS {
            return Err(Error::Limit);
        }
        let r = &p.route;
        self.prepare(&PollMessagesRequest {
            consumer: WireConsumer::consumer(WireIdentifier::numeric(consumer)),
            stream_id: r.stream_id.clone(),
            topic_id: r.topic_id.clone(),
            partition_id: Some(r.partition_id),
            strategy: WirePollingStrategy::offset(offset),
            count,
            auto_commit: false,
        })?;
        let reply =
            PollMessagesResponse::decode(self.call(POLL_MESSAGES_CODE, Some(p.context)).await?)?;
        if reply.header.partition_id != r.partition_id || reply.header.messages_count > count {
            return Err(Error::Protocol);
        }
        if reply.header.context.incarnation != p.context.incarnation {
            return Err(Error::Fenced);
        }
        Ok(reply)
    }

    /// Explicit consumer checkpoint only. A socket flush is never a device ACK.
    pub async fn store_offset(&mut self, p: &Partition, consumer: u32, offset: u64) -> Result<()> {
        let r = &p.route;
        self.prepare(&StoreConsumerOffsetRequest {
            consumer: WireConsumer::consumer(WireIdentifier::numeric(consumer)),
            stream_id: r.stream_id.clone(),
            topic_id: r.topic_id.clone(),
            partition_id: Some(r.partition_id),
            offset,
            ack: AckLevel::Quorum,
        })?;
        self.call(STORE_CONSUMER_OFFSET_CODE, Some(p.context))
            .await?;
        Ok(())
    }
}
