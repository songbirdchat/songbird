//! Dispatch bounded, anonymous binary requests. Each operation checks its
//! capability in the registry. HTTP admission and rate limiting run first.
use super::{
    Change, Class, Keys, Position, Registry, RegistryError, Result,
    joins::{Admission, Link},
    verify,
};
use songbird_proto::private_group::rpc as wire;

fn field<const N: usize>(input: &mut &[u8]) -> Result<[u8; N]> {
    let (a, b) = input.split_first_chunk().ok_or(RegistryError::Shape)?;
    *input = b;
    Ok(*a)
}
fn number(input: &mut &[u8]) -> Result<u64> {
    let n = u64::from_be_bytes(field(input)?);
    if i64::try_from(n).is_err() {
        return Err(RegistryError::Shape);
    }
    Ok(n)
}
fn flag(input: &mut &[u8]) -> Result<bool> {
    match field(input)? {
        [0] => Ok(false),
        [1] => Ok(true),
        _ => Err(RegistryError::Shape),
    }
}
fn keys(s: &mut &[u8]) -> Result<Keys> {
    Ok(Keys {
        read: field(s)?,
        post: field(s)?,
        edit: field(s)?,
        add: field(s)?,
        members: field(s)?,
        ask: field(s)?,
        admin: field(s)?,
    })
}
fn admission(s: &mut &[u8], required: bool) -> Result<Admission> {
    Ok(Admission {
        handle: field(s)?,
        request: field(s)?,
        approval: if required || flag(s)? {
            Some(field(s)?)
        } else {
            None
        },
    })
}

impl Registry {
    /// Handle one request after admission. An absent slot and a wrong key
    /// return the same empty result. Never return the roster or a raw read key.
    /// # Errors
    /// Bad framing, signatures, stale writes and database failures.
    pub async fn private_rpc(
        &self,
        bytes: &[u8],
        stamp: impl FnOnce(&[u8; 32]) -> Option<songbird_proto::envelope::Stamp>,
    ) -> Result<Option<Vec<u8>>> {
        let frame = wire::Frame::parse(bytes).ok_or(RegistryError::Shape)?;
        let g = &frame.target;
        let mut s = frame.payload;
        match frame.kind {
            wire::HEAD => {
                return Ok(self.private_head(g, &field(&mut s)?).await?.map(|h| {
                    let mut out = h.position.epoch.to_be_bytes().to_vec();
                    out.extend(h.position.rev.to_be_bytes());
                    out.extend(h.winner);
                    out.extend(h.keys.read);
                    out.extend(h.keys.roles());
                    out
                }));
            }
            wire::RECORD => {
                let record = self
                    .private_record(g, number(&mut s)?, number(&mut s)?, &field(&mut s)?)
                    .await?;
                return Ok(record.map(|r| r.to_vec()));
            }
            wire::CREATE => {
                let k = keys(&mut s)?;
                let proof = field(&mut s)?;
                let msg = [wire::CREATE_PREFIX, g, &k.read, &k.roles()].concat();
                verify(&k.admin, &msg, &proof)?;
                self.new_private_group(g, &k).await?;
            }
            wire::WAKE => {
                self.private_wake(g, number(&mut s)?, &field(&mut s)?, s)
                    .await?;
            }
            wire::VOID | wire::REPAIR => {
                let (epoch, seq, key) = (number(&mut s)?, number(&mut s)?, field(&mut s)?);
                if frame.kind == wire::VOID {
                    let v = self
                        .private_void_target(g, epoch, seq, &key)
                        .await?
                        .ok_or(RegistryError::NotFound)?;
                    self.private_void(g, v, &field(&mut s)?).await?;
                } else {
                    let v = self
                        .private_repair_target(g, epoch, seq, &key)
                        .await?
                        .ok_or(RegistryError::NotFound)?;
                    let (next, members, admin) = (keys(&mut s)?, field(&mut s)?, field(&mut s)?);
                    self.private_repair(
                        g,
                        v,
                        &Change {
                            class: Class::Members,
                            next,
                            body: s,
                        },
                        &members,
                        &admin,
                    )
                    .await?;
                }
            }
            wire::LINK => {
                let rev = number(&mut s)?;
                let link = Link {
                    handle: field(&mut s)?,
                    sha: field(&mut s)?,
                    expires: number(&mut s)?,
                    max: u32::from_be_bytes(field(&mut s)?),
                    approval: flag(&mut s)?,
                };
                self.private_link(g, rev, &link, &field(&mut s)?).await?;
            }
            wire::JOIN => self.private_request(g, &field(&mut s)?, s).await?,
            wire::REQUESTS => {
                let requests = self
                    .private_requests(g, number(&mut s)?, &field(&mut s)?, &field(&mut s)?)
                    .await?;
                let mut out = Vec::new();
                for r in requests {
                    out.extend(
                        u16::try_from(r.len())
                            .map_err(|_| RegistryError::Shape)?
                            .to_be_bytes(),
                    );
                    out.extend_from_slice(&r);
                }
                return Ok(Some(out));
            }
            wire::DECLINE => {
                self.private_decline(g, number(&mut s)?, &admission(&mut s, true)?)
                    .await?;
            }
            wire::POST | wire::EDIT | wire::ASK | wire::ADD | wire::MEMBERS | wire::ADMIT => {
                self.submit_rpc(g, frame.kind, s, stamp).await?;
            }
            _ => return Err(RegistryError::Shape),
        }
        Ok(Some(Vec::new()))
    }

    async fn submit_rpc(
        &self,
        g: &[u8; 16],
        kind: u8,
        mut s: &[u8],
        stamp: impl FnOnce(&[u8; 32]) -> Option<songbird_proto::envelope::Stamp>,
    ) -> Result<()> {
        let pos = Position {
            epoch: number(&mut s)?,
            rev: number(&mut s)?,
            seq: number(&mut s)?,
        };
        if matches!(kind, wire::POST | wire::EDIT) {
            // Whether the entry wakes anyone is the wake dispatcher's business: never stored.
            flag(&mut s)?;
        }
        let sig = field(&mut s)?;
        match kind {
            wire::POST => {
                let commitment = songbird_proto::private_group::post_commitment(s)
                    .ok_or(RegistryError::Shape)?;
                let proof = stamp(commitment)
                    .filter(|v| &v.commitment == commitment)
                    .ok_or(RegistryError::Busy)?;
                self.private_write(g, pos, Class::Post, s, &sig, Some(proof))
                    .await?
            }
            wire::EDIT => self.private_edit(g, pos, s, &sig).await?,
            wire::ASK => self.private_ask(g, pos, s, &sig).await?,
            wire::ADD | wire::MEMBERS | wire::ADMIT => {
                let next = keys(&mut s)?;
                let admin = (kind == wire::MEMBERS).then(|| field(&mut s)).transpose()?;
                if kind == wire::ADMIT {
                    let a = admission(&mut s, false)?;
                    let member = field(&mut s)?;
                    self.private_admit(
                        g,
                        pos,
                        &Change {
                            class: Class::Add,
                            next,
                            body: s,
                        },
                        &sig,
                        &a,
                        &member,
                    )
                    .await?
                } else {
                    let class = if admin.is_some() {
                        Class::Members
                    } else {
                        Class::Add
                    };
                    self.private_commit(
                        g,
                        pos,
                        &Change {
                            class,
                            next,
                            body: s,
                        },
                        &sig,
                        admin.as_ref(),
                    )
                    .await?
                }
            }
            _ => return Err(RegistryError::Shape),
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_admission_and_key_order() {
        let fixtures = include_str!("../../../../docs/vectors/private-group-v1.txt");
        let mut count = 0;
        for line in fixtures.lines().filter(|l| l.starts_with("admit")) {
            let (name, data) = line.split_once(' ').unwrap();
            let wire = hex::decode(data.replace(' ', "")).unwrap();
            let mut s = wire::Frame::parse(&wire).unwrap().payload;
            assert_eq!(number(&mut s).unwrap(), 7);
            assert_eq!(number(&mut s).unwrap(), 8);
            assert_eq!(number(&mut s).unwrap(), 9);
            assert_eq!(field(&mut s).unwrap(), [0xbb; 64]);
            let k = keys(&mut s).unwrap();
            assert_eq!(k.read, [0x10; 32]);
            assert_eq!(k.post, [0x11; 32]);
            assert_eq!(k.edit, [0x12; 32]);
            assert_eq!(k.add, [0x13; 32]);
            assert_eq!(k.members, [0x14; 32]);
            assert_eq!(k.admin, [0x15; 32]);
            let approved = name == "admit-approved";
            let header = if approved { 113 } else { 49 };
            for n in 0..header {
                assert!(admission(&mut &s[..n], false).is_err());
            }
            let a = admission(&mut s, false).unwrap();
            assert_eq!(a.handle, [0x22; 16]);
            assert_eq!(a.request, [0x33; 32]);
            assert_eq!(a.approval, approved.then_some([0xcc; 64]));
            assert_eq!(field(&mut s).unwrap(), [0xdd; 64]);
            assert_eq!(s, [4, 255]);
            count += 1;
        }
        assert_eq!(count, 2);
    }

    #[test]
    fn reject_invalid_flags_and_out_of_range_counters() {
        for tag in 2..=u8::MAX {
            assert!(flag(&mut [tag].as_slice()).is_err());
        }
        assert_eq!(
            number(&mut i64::MAX.to_be_bytes().as_slice()).unwrap(),
            i64::MAX.unsigned_abs()
        );
        assert!(number(&mut (1u64 << 63).to_be_bytes().as_slice()).is_err());
        assert!(number(&mut [0u8; 7].as_slice()).is_err());
    }
}
