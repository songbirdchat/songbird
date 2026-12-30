//! A separate unsigned endpoint. No device ID in a log access,
//! no group ID in a Welcome. Rate limits have disjoint domains.
use super::{
    App, Body, Incoming, Refusal, Request, Response, StatusCode, bounded_body, device_outcome,
    devices, empty, groups, registration, retry_after,
};
use aws_lc_rs::hmac;
use songbird_accounts::RegistryError;
use songbird_proto::private_group::rpc::{self, Frame};
use songbird_types::DeviceId;

/// Addresses registered for one group per second, and at once. Its own budget: up to 1,024
/// phones register within the half minute after a change, and that must never hold up a message.
const WAKE_BUDGET: (u32, u32) = (50, 256);

/// Requests to the admins of one group per hour, and at once. Everyone in the group can write
/// them, so they have a small budget of their own, and never hold up a message.
const ASK_BUDGET: (u32, u32) = (720, 64);

fn budget(key: &hmac::Key, domain: &[u8], subject: &[u8]) -> String {
    let mut ctx = hmac::Context::with_key(key);
    ctx.update(b"private log v1\0");
    ctx.update(domain);
    ctx.update(&[0]);
    ctx.update(subject);
    format!("pg1:{}", hex::encode(ctx.sign().as_ref()))
}
fn unavailable() -> Refusal {
    Refusal::Status(StatusCode::SERVICE_UNAVAILABLE)
}
fn malformed() -> Refusal {
    Refusal::Status(StatusCode::BAD_REQUEST)
}

fn take<const N: usize>(s: &mut &[u8]) -> Result<[u8; N], Refusal> {
    let (a, b) = s.split_first_chunk().ok_or_else(malformed)?;
    *s = b;
    Ok(*a)
}
fn welcome(mut s: &[u8]) -> Result<(groups::AddProofs, &[u8]), Refusal> {
    let [access, approval] = take(&mut s)?;
    if access > 1 || approval > 1 {
        return Err(malformed());
    }
    let add_key = (access == 1).then(|| take(&mut s)).transpose()?;
    let approval = if approval == 1 {
        Some((u64::from_be_bytes(take(&mut s)?), take(&mut s)?))
    } else {
        None
    };
    if s.is_empty() || s.len() > songbird_proto::private_group::MAX_SEALED {
        return Err(malformed());
    }
    Ok((groups::AddProofs { add_key, approval }, s))
}

impl App {
    async fn private_budget(&self, frame: &Frame<'_>, range: &[u8]) -> Result<u64, Refusal> {
        let m = self.messages.as_ref().ok_or_else(unavailable)?;
        if frame.kind == rpc::CREATE {
            registration::Registration::gcra(
                &self.hot,
                &budget(&m.rate_key, b"create", range),
                30,
                4,
                false,
            )
            .await
        } else if frame.kind == rpc::ASK {
            registration::Registration::gcra(
                &self.hot,
                &budget(&m.rate_key, b"ask", &frame.target),
                ASK_BUDGET.0,
                ASK_BUDGET.1,
                false,
            )
            .await
        } else {
            let read = matches!(frame.kind, rpc::HEAD | rpc::RECORD | rpc::REQUESTS);
            let domain: &[u8] = if frame.kind == rpc::JOIN {
                b"invite"
            } else if read {
                b"read"
            } else if frame.kind == rpc::WAKE {
                b"wake"
            } else {
                b"write"
            };
            let (rate, burst) = if read {
                (
                    m.sends_per_sec.saturating_mul(1024),
                    m.send_burst.saturating_mul(1024),
                )
            } else if frame.kind == rpc::WAKE {
                WAKE_BUDGET
            } else {
                (m.group_sends_per_sec, m.group_send_burst)
            };
            self.gcra(&budget(&m.rate_key, domain, &frame.target), rate, burst)
                .await
        }
        .map_err(|()| unavailable())
    }

    pub(super) async fn private_log(
        &self,
        req: Request<Incoming>,
    ) -> Result<Response<Body>, Refusal> {
        if req.uri().query().is_some()
            || ["authorization", "cookie", "unidentified-access-key"]
                .iter()
                .any(|name| req.headers().contains_key(*name))
        {
            return Err(malformed());
        }
        let m = self.messages.as_ref().ok_or_else(unavailable)?;
        let groups = m.groups.as_ref().ok_or_else(unavailable)?;
        let peer = crate::routes::peer(&req)?;
        let range = registration::range_of(peer, 24, 48);
        let bucket = budget(&m.rate_key, b"range", &range);
        let pause = self
            .gcra(&bucket, m.sends_per_sec, m.send_burst)
            .await
            .map_err(|()| unavailable())?;
        if pause > 0 {
            return Ok(retry_after(pause));
        }
        let body = bounded_body(req, rpc::MAX_WIRE).await?;
        let frame = Frame::parse(&body).ok_or_else(malformed)?;
        if frame.kind == rpc::WELCOME {
            let (proofs, sealed) = welcome(frame.payload)?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| unavailable())?
                .as_secs();
            let outcome = groups
                .private_welcome(
                    m.path.as_ref(),
                    DeviceId::from_bytes(frame.target),
                    sealed,
                    &proofs,
                    now,
                )
                .await;
            return Ok(device_outcome(outcome));
        }
        let pause = self.private_budget(&frame, &range).await?;
        if pause > 0 {
            return Ok(retry_after(pause));
        }
        if frame.kind == rpc::CALL {
            let api = self.calls.as_ref().ok_or_else(unavailable)?;
            let result = api
                .private_admit(&self.hot, &self.registry, &frame.target, frame.payload)
                .await;
            let mut response = device_outcome(result.unwrap_or_else(|e| e));
            response.headers_mut().insert(
                "cache-control",
                hyper::header::HeaderValue::from_static("no-store"),
            );
            return Ok(response);
        }
        let mut response = match self
            .registry
            .private_rpc(&body, |c| m.path.private_stamp(c))
            .await
        {
            Ok(Some(bytes)) => {
                // Also when the entry was stored by an earlier try whose answer was lost.
                if frame.notifies() {
                    groups.new_entry(frame.target);
                }
                if matches!(frame.kind, rpc::ADD | rpc::MEMBERS | rpc::ADMIT)
                    && let Some(api) = self.calls.as_ref()
                {
                    let (epoch, rest) = frame.payload.split_first_chunk().ok_or_else(malformed)?;
                    let rev = rest.first_chunk().ok_or_else(malformed)?;
                    if api
                        .retire_private(
                            &self.hot,
                            &frame.target,
                            u64::from_be_bytes(*epoch),
                            u64::from_be_bytes(*rev),
                        )
                        .await
                        .is_err()
                    {
                        tracing::warn!("private call room retirement unavailable");
                    }
                }
                device_outcome(devices::Outcome::Blob(bytes.into()))
            }
            Ok(None) => empty(StatusCode::NO_CONTENT),
            Err(RegistryError::Busy | RegistryError::Db(_)) => return Err(unavailable()),
            Err(RegistryError::StaleEpoch | RegistryError::Exists) => empty(StatusCode::CONFLICT),
            Err(_) => empty(StatusCode::FORBIDDEN),
        };
        response.headers_mut().insert(
            "cache-control",
            hyper::header::HeaderValue::from_static("no-store"),
        );
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_welcome_variants() {
        let fixtures = include_str!("../../../docs/vectors/private-group-v1.txt");
        let mut count = 0;
        for line in fixtures.lines().filter(|l| l.starts_with("welcome")) {
            let (name, data) = line.split_once(' ').unwrap();
            let wire = hex::decode(data.replace(' ', "")).unwrap();
            let payload = Frame::parse(&wire).unwrap().payload;
            let with_access = matches!(name, "welcome-access" | "welcome-both");
            let with_approval = matches!(name, "welcome-approval" | "welcome-both");
            let header = 2 + 16 * usize::from(with_access) + 72 * usize::from(with_approval);
            for n in 0..=header {
                assert!(welcome(&payload[..n]).is_err());
            }
            let (proof, body) = welcome(payload).ok().unwrap();
            assert_eq!(proof.add_key, with_access.then_some([0xaa; 16]));
            assert_eq!(
                proof.approval,
                with_approval.then_some((0x7fff_ffff, [0xcc; 64]))
            );
            assert_eq!(body, [6, 255]);
            let mut max = payload[..header].to_vec();
            max.resize(header + songbird_proto::private_group::MAX_SEALED, 7);
            assert!(welcome(&max).is_ok());
            max.push(7);
            assert!(welcome(&max).is_err());
            count += 1;
        }
        assert_eq!(count, 4);
    }

    #[test]
    fn separate_budgets_and_strict_welcome_fields() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[1; 32]);
        assert_ne!(
            budget(&key, b"range", &[1; 16]),
            budget(&key, b"read", &[1; 16])
        );
        assert_ne!(
            budget(&key, b"read", &[1; 16]),
            budget(&key, b"write", &[1; 16])
        );
        assert!(!budget(&key, b"read", &[1; 16]).contains(&hex::encode([1; 16])));
        assert!(welcome(&[1, 0, 1]).is_err());
        assert!(welcome(&[0, 2, 1]).is_err());
        assert!(welcome(&[0, 0]).is_err());
        assert!(welcome(&[0, 0, 7]).is_ok());
    }
}
