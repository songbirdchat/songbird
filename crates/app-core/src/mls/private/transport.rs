//! Client side of the anonymous log. The host supplies only the anonymous
//! exchange. An unavailable endpoint never falls back to signed HTTP.
use super::{
    Capabilities, Error, Result,
    delivery::{Attempt, Transport},
};
use songbird_proto::private_group::rpc;
type Id = [u8; 16];

#[allow(async_fn_in_trait, reason = "one device writer")]
pub trait Exchange {
    async fn exchange(&self, bytes: Vec<u8>) -> Result<(u16, Vec<u8>)>;
}
impl<N: crate::messenger::Net> Exchange for N {
    async fn exchange(&self, bytes: Vec<u8>) -> Result<(u16, Vec<u8>)> {
        self.private_log(bytes).await
    }
}
pub struct Log<'a, T>(pub &'a T);
impl<T> std::fmt::Debug for Log<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Log(..)")
    }
}
impl<T: Exchange> Log<'_, T> {
    pub async fn request(&self, bytes: Vec<u8>) -> Result<Option<Vec<u8>>> {
        let kind = rpc::Frame::parse(&bytes).ok_or(Error::Malformed)?.kind;
        let (status, response) = self.0.exchange(bytes).await?;
        match status {
            200 if response.len() <= rpc::MAX_WIRE => Ok(Some(response)),
            204 if response.is_empty() => Ok(None),
            400 | 403 => Err(Error::Verify),
            404 => Err(Error::Server(404)),
            // A rejected creation has no remote state. Other operations
            // keep their existing retry semantics, including lost responses.
            429 if kind == rpc::CREATE => Err(Error::Server(429)),
            _ => Err(Error::Network),
        }
    }
    pub async fn create(&self, g: Id, read_hash: [u8; 32], keys: &Capabilities) -> Result<()> {
        let public = keys.public();
        let proof = keys
            .countersign(&[rpc::CREATE_PREFIX, &g, &read_hash, public.as_flattened()].concat())?;
        let body = rpc::encode(rpc::CREATE, g, &[&read_hash, public.as_flattened(), &proof]);
        self.write(body).await
    }
    pub async fn write(&self, bytes: Vec<u8>) -> Result<()> {
        match self.request(bytes).await? {
            Some(data) if data.is_empty() => Ok(()),
            _ => Err(Error::Network),
        }
    }
}
impl<T: Exchange> Transport for Log<'_, T> {
    async fn record(&self, g: Id, epoch: u64, seq: u64, key: &Id) -> Result<Option<Vec<u8>>> {
        self.request(rpc::record(g, epoch, seq, key)).await
    }
    async fn submit(&self, g: Id, a: &Attempt) -> Result<()> {
        let body = if a.class == super::Class::Edit {
            rpc::encode(
                rpc::EDIT,
                g,
                &[
                    &a.epoch.to_be_bytes(),
                    &a.rev.to_be_bytes(),
                    &a.after.to_be_bytes(),
                    &a.signature,
                    &a.wire,
                ],
            )
        } else {
            rpc::post(g, a.epoch, a.rev, a.after, &a.signature, &a.wire)
        };
        match self.0.exchange(body).await? {
            (200, data) if data.is_empty() => Ok(()),
            // Another entry has this slot. The caller reads the slot back after every write, so
            // it applies the winner and tries the next one now, not after a network failure's wait.
            (409, _) => Ok(()),
            (400 | 403, _) => Err(Error::Verify),
            (404, _) => Err(Error::Server(404)),
            _ => Err(Error::Network),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "synthetic exchanges only")]
    use super::*;
    use crate::mls::private::Class;

    struct Answer(u16, Vec<u8>);
    impl Exchange for Answer {
        fn exchange(&self, _: Vec<u8>) -> impl Future<Output = Result<(u16, Vec<u8>)>> {
            std::future::ready(Ok((self.0, self.1.clone())))
        }
    }

    /// The exchange above answers at once, so the future is ready at its first poll.
    fn now<T>(f: impl Future<Output = T>) -> T {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match std::pin::pin!(f).poll(&mut cx) {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => unreachable!("the answer is ready"),
        }
    }

    #[test]
    fn a_taken_slot_is_read_back_and_a_failure_waits() {
        let attempt = Attempt {
            class: Class::Post,
            id: [1; 16],
            epoch: 2,
            rev: 2,
            after: 7,
            wire: vec![1; 40],
            signature: [0; 64],
        };
        let submit = |status, body: Vec<u8>| {
            let net = Answer(status, body);
            now(Log(&net).submit([3; 16], &attempt))
        };
        assert!(submit(200, vec![]).is_ok());
        assert!(submit(409, vec![]).is_ok(), "the slot says who won");
        for status in [204, 429, 500, 503] {
            assert!(matches!(submit(status, vec![]), Err(Error::Network)));
        }
        assert!(matches!(submit(200, vec![1]), Err(Error::Network)));
        for status in [400, 403] {
            assert!(matches!(submit(status, vec![]), Err(Error::Verify)));
        }
    }
}
