//! Private call admission. Native requests use the current role keys and
//! a branch-scoped room. The Tickets fixture covers the legacy admission path.
use aws_lc_rs::hmac;
use songbird_accounts::Registry;
use songbird_calls::{Minter, Publish, RoomId};
use songbird_keys::ed25519_verify;
use std::time::Duration;
use zeroize::Zeroizing;

pub struct Call {
    pub group: [u8; 16],
    pub epoch: u64,
    pub rev: u64,
    pub id: [u8; 16],
    pub video: bool,
}
impl Call {
    #[must_use]
    pub fn statement(&self) -> Vec<u8> {
        [
            b"pg3 call room\0".as_slice(),
            &self.group,
            &self.epoch.to_be_bytes(),
            &self.rev.to_be_bytes(),
            &self.id,
            &[u8::from(self.video)],
        ]
        .concat()
    }
    #[must_use]
    pub fn publish(&self) -> Vec<u8> {
        [b"pg3 call publish\0".as_slice(), &self.statement()].concat()
    }
}
pub struct Tickets {
    minter: Minter,
    rooms: hmac::Key,
}
pub struct Ticket {
    pub room: RoomId,
    pub token: Zeroizing<String>,
}
macro_rules! redacted {
    ($t:ty) => {
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("[redacted]")
            }
        }
    };
}
redacted!(Call);
redacted!(Ticket);
redacted!(Tickets);

#[derive(Debug)]
pub struct Denied;
impl Tickets {
    #[must_use]
    pub fn new(api: &str, secret: String, rooms: &[u8; 32]) -> Self {
        Self {
            minter: Minter::new(api, Zeroizing::new(secret), Duration::from_secs(60)),
            rooms: hmac::Key::new(hmac::HMAC_SHA256, rooms),
        }
    }
    /// Reauthorize both first admission and every application renewal.
    /// A connected SFU participant still needs explicit room retirement.
    /// # Errors
    /// All failures are opaque to the requester.
    pub async fn issue(
        &self,
        reg: &Registry,
        call: &Call,
        key: &[u8; 16],
        auth: &[u8; 64],
        post: Option<&[u8; 64]>,
    ) -> Result<Ticket, Denied> {
        let head = reg
            .private_head(&call.group, key)
            .await
            .map_err(|_| Denied)?
            .ok_or(Denied)?;
        let statement = call.statement();
        if (head.position.epoch, head.position.rev) != (call.epoch, call.rev)
            || !ed25519_verify(&head.keys.admin, &statement, auth)
        {
            return Err(Denied);
        }
        let publish = match post {
            None => Publish::Nothing,
            Some(sig) if !ed25519_verify(&head.keys.post, &call.publish(), sig) => {
                return Err(Denied);
            }
            Some(_) if call.video => Publish::Everything,
            Some(_) => Publish::Audio,
        };
        let tag = hmac::sign(&self.rooms, &statement);
        let room = RoomId::from_bytes(*tag.as_ref().first_chunk().ok_or(Denied)?);
        let identity = RoomId::random().ok_or(Denied)?.name();
        let token = Zeroizing::new(
            self.minter
                .participant(&room, &identity, publish)
                .map_err(|_| Denied)?,
        );
        Ok(Ticket { room, token })
    }
}

// Native call admission on the same anonymous, rate-limited log endpoint.
use crate::{calls::CallsApi, devices::Outcome};
use songbird_calls::{Call as Live, GroupCall, Kind, Media, now_ms};
use songbird_proto::private_group::rpc;
use songbird_valkey::ValkeyConn;

fn field<const N: usize>(s: &mut &[u8]) -> Result<[u8; N], Outcome> {
    let (a, b) = s.split_first_chunk().ok_or(Outcome::NotFound)?;
    *s = b;
    Ok(*a)
}

struct Admission {
    epoch: u64,
    rev: u64,
    read: [u8; 16],
    mode: u8,
    room: [u8; 16],
    proof: [u8; 64],
    authority: [u8; 64],
}
redacted!(Admission);
impl Admission {
    fn parse(mut s: &[u8]) -> Result<Self, Outcome> {
        if s.len() != rpc::CALL_LEN {
            return Err(Outcome::NotFound);
        }
        Ok(Self {
            epoch: u64::from_be_bytes(field(&mut s)?),
            rev: u64::from_be_bytes(field(&mut s)?),
            read: field(&mut s)?,
            mode: u8::from_be_bytes(field(&mut s)?),
            room: field(&mut s)?,
            proof: field(&mut s)?,
            authority: field(&mut s)?,
        })
    }
    fn valid(&self, g: &[u8; 16], post: &[u8; 32], admin: &[u8; 32]) -> bool {
        let input = rpc::call_input(g, self.epoch, self.rev, self.mode, &self.room);
        let speaker = || ed25519_verify(post, &input, &self.proof);
        match self.mode {
            rpc::LISTEN | rpc::SPEAK => {
                self.room != [0; 16]
                    && self.authority == [0; 64]
                    && if self.mode == rpc::LISTEN {
                        self.proof == [0; 64]
                    } else {
                        speaker()
                    }
            }
            rpc::AUDIO | rpc::VIDEO => {
                self.room == [0; 16]
                    && speaker()
                    && (ed25519_verify(admin, &input, &self.authority)
                        || ed25519_verify(admin, &rpc::call_permit(g, post), &self.authority))
            }
            _ => false,
        }
    }
    async fn current(&self, reg: &Registry, g: &[u8; 16]) -> Result<bool, Outcome> {
        let head = reg
            .private_head(g, &self.read)
            .await
            .map_err(|_| Outcome::Unavailable)?;
        Ok(head.is_some_and(|h| {
            (h.position.epoch, h.position.rev) == (self.epoch, self.rev)
                && self.valid(g, &h.keys.post, &h.keys.admin)
        }))
    }
}
impl CallsApi {
    async fn claim_private(
        &self,
        hot: &ValkeyConn,
        branch: &[u8; 16],
        media: Media,
    ) -> Result<GroupCall, Outcome> {
        let records = self.calls.records(hot);
        let room = RoomId::random().ok_or(Outcome::Unavailable)?;
        let candidate = GroupCall {
            room,
            media,
            created_ms: now_ms(),
        };
        let tag = self.calls.keys.group_tag(branch);
        let record = Live {
            kind: Kind::Group(tag),
            media,
            created_ms: candidate.created_ms,
        };
        records
            .put(&room, &record)
            .await
            .map_err(|_| Outcome::Unavailable)?;
        let result = records.claim_group(branch, &candidate).await;
        if !matches!(&result,Ok(live) if live.room==room) {
            let _ = records.forget(&room).await;
            return result.map_err(|_| Outcome::Unavailable);
        }
        if self.calls.open_room(&room, media).await.is_err() {
            let _ = records.release_group_tag(&tag, &room).await;
            let _ = records.forget(&room).await;
            return Err(Outcome::Unavailable);
        }
        self.metrics.created.inc();
        Ok(candidate)
    }

    pub(crate) async fn private_admit(
        &self,
        hot: &ValkeyConn,
        reg: &Registry,
        g: &[u8; 16],
        payload: &[u8],
    ) -> Result<Outcome, Outcome> {
        let a = Admission::parse(payload)?;
        if !a.current(reg, g).await? {
            return Err(Outcome::NotFound);
        }
        let branch = self.calls.keys.private_branch(g, a.epoch, a.rev);
        let records = self.calls.records(hot);
        let live = match self.live(&records, &branch).await? {
            Some(live) => live,
            None if a.mode == rpc::AUDIO || a.mode == rpc::VIDEO => {
                self.claim_private(
                    hot,
                    &branch,
                    if a.mode == rpc::VIDEO {
                        Media::Video
                    } else {
                        Media::Audio
                    },
                )
                .await?
            }
            None => return Err(Outcome::NotFound),
        };
        if (a.room != [0; 16] && *live.room.as_bytes() != a.room)
            || (a.mode == rpc::VIDEO && live.media != Media::Video)
            || (a.mode == rpc::AUDIO && live.media != Media::Audio)
        {
            return Err(Outcome::NotFound);
        }
        // Creation may have crossed a rotation. Recheck after the SFU round trip.
        if !a.current(reg, g).await? {
            self.retire_private(hot, g, a.epoch, a.rev).await?;
            return Err(Outcome::NotFound);
        }
        let publish = match (a.mode, live.media) {
            (rpc::LISTEN, _) => Publish::Nothing,
            (_, Media::Video) => Publish::Everything,
            (_, Media::Audio) => Publish::Audio,
        };
        let t = self
            .calls
            .anonymous_ticket(&live.room, publish)
            .map_err(|_| Outcome::Unavailable)?;
        self.metrics.tickets.inc();
        Ok(Outcome::Json(
            serde_json::to_value(t).map_err(|_| Outcome::Unavailable)?,
        ))
    }

    pub(crate) async fn retire_private(
        &self,
        hot: &ValkeyConn,
        g: &[u8; 16],
        epoch: u64,
        rev: u64,
    ) -> Result<(), Outcome> {
        let branch = self.calls.keys.private_branch(g, epoch, rev);
        let records = self.calls.records(hot);
        let Some(live) = records
            .group(&branch)
            .await
            .map_err(|_| Outcome::Unavailable)?
        else {
            return Ok(());
        };
        match self.calls.rooms.delete_room(&live.room).await {
            Ok(()) | Err(songbird_calls::TwirpError::NotFound) => {}
            Err(_) => return Err(Outcome::Unavailable),
        }
        records
            .release_group_tag(&self.calls.keys.group_tag(&branch), &live.room)
            .await
            .map_err(|_| Outcome::Unavailable)?;
        records
            .forget(&live.room)
            .await
            .map_err(|_| Outcome::Unavailable)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "synthetic role keys")]
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};

    #[test]
    fn only_a_current_poster_with_authority_can_ring() {
        let p = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let a = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
        let post = p.public_key().as_ref().try_into().unwrap();
        let admin = a.public_key().as_ref().try_into().unwrap();
        let g = [1; 16];
        let sign = |k: &Ed25519KeyPair, m: &[u8]| k.sign(m).as_ref().try_into().unwrap();
        let input = rpc::call_input(&g, 2, 3, rpc::VIDEO, &[0; 16]);
        let mut req = Admission {
            epoch: 2,
            rev: 3,
            read: [4; 16],
            mode: rpc::VIDEO,
            room: [0; 16],
            proof: sign(&p, &input),
            authority: [0; 64],
        };
        assert!(!req.valid(&g, &post, &admin));
        req.authority = sign(&a, &input);
        assert!(req.valid(&g, &post, &admin));
        req.authority = sign(&a, &rpc::call_permit(&g, &post));
        let wire = rpc::encode(
            rpc::CALL,
            g,
            &[
                &req.epoch.to_be_bytes(),
                &req.rev.to_be_bytes(),
                &req.read,
                &[req.mode],
                &req.room,
                &req.proof,
                &req.authority,
            ],
        );
        assert_eq!(
            hex::encode(&wire),
            include_str!("../../../../docs/vectors/private-group-v3-call.hex").trim()
        );
        let parsed = Admission::parse(rpc::Frame::parse(&wire).unwrap().payload)
            .ok()
            .unwrap();
        assert!(parsed.valid(&g, &post, &admin));
        assert!(req.valid(&g, &post, &admin));
        assert!(!req.valid(&[9; 16], &post, &admin));
        assert!(!req.valid(&g, &post, &post));
        req.mode = rpc::AUDIO;
        assert!(!req.valid(&g, &post, &admin));
        req.proof = sign(&a, &rpc::call_input(&g, 2, 3, rpc::AUDIO, &[0; 16]));
        assert!(!req.valid(&g, &admin, &admin));
        req.mode = rpc::LISTEN;
        req.authority = [0; 64];
        req.proof = [0; 64];
        assert!(!req.valid(&g, &post, &admin));
        req.room = [5; 16];
        assert!(req.valid(&g, &post, &admin));
        req.mode = rpc::SPEAK;
        assert!(!req.valid(&g, &post, &admin));
        req.proof = sign(&p, &rpc::call_input(&g, 2, 3, rpc::SPEAK, &req.room));
        assert!(req.valid(&g, &post, &admin));
        req.room = [6; 16];
        assert!(!req.valid(&g, &post, &admin));
        req.room = [5; 16];
        req.rev += 1;
        assert!(!req.valid(&g, &post, &admin));
        assert!(Admission::parse(&[0; rpc::CALL_LEN - 1]).is_err());
        assert!(Admission::parse(&[0; rpc::CALL_LEN + 1]).is_err());
    }
}
