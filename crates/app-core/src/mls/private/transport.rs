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
        self.write(body).await
    }
}
