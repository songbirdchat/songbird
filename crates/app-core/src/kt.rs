//! Key transparency and security notices on the device (PROTOCOL §4.9, D-0168).
//!
//! - **Trust anchors** come from the `TestFlight` manifest (D-0357) or a pair of release
//!   variables. Only an unconfigured debug build can pin the first pair from the API.
//! - **Signed heads** are checked (Ed25519 by the log key over `"songbird.v1/kt-head\0" ‖ …`)
//!   and must only move forward: the same epoch with another root, or an older epoch than one
//!   already seen, is evidence the server shows different logs to different people.
//! - **Lookups**: whenever this device accepts a newer signed device list (a contact's or its
//!   own), it checks that the log publishes exactly that list: akd's `lookup_verify` against a
//!   checked head, and the value `HMAC(salt, "songbird.v1/kt-value\0" ‖ 2 ‖ SHA-256(list))`.
//!   A list the log hasn't published yet is checked again with the next one.
//! - **Notices**: new devices on a known account, a list the log contradicts, and a fork are
//!   queued here for the app to show ([`Messenger::take_notices`]).
//!
//! - **Audits** (D-0171): when the newest head moves forward, the device checks akd's
//!   append-only proof from the head it kept to the new one, with every epoch's root in between
//!   (`POST /v1/kt/roots`), whose two ends must be the signed heads' roots. A proof that fails is
//!   a fork.

use akd::proto::specs::types as pb;
use protobuf::Message as _;

use crate::compact::ReadBody;
use crate::messenger::{Messenger, Net, hex, json, unhex};
use crate::{Error, Result};
use songbird_proto::compact::{Lookup, MAX_AUDIT, MAX_LOOKUP, Read};

struct Keys {
    log: [u8; 32],
    vrf: [u8; 32],
}

impl Keys {
    fn new(log: [u8; 32], vrf: [u8; 32]) -> Result<Self> {
        // Both log signatures and akd's ECVRF use Ed25519 public keys.
        if log == vrf
            || !songbird_keys::ed25519_public_key_ok(&log)
            || !songbird_keys::ed25519_public_key_ok(&vrf)
        {
            return Err(Error::Verify);
        }
        Ok(Self { log, vrf })
    }

    fn parse(log: &str, vrf: &str) -> Result<Self> {
        Self::new(unhex(log)?, unhex(vrf)?)
    }

    fn from_json(v: &serde_json::Value) -> Result<Self> {
        Self::parse(
            v.get("log")
                .and_then(serde_json::Value::as_str)
                .ok_or(Error::Malformed)?,
            v.get("vrf")
                .and_then(serde_json::Value::as_str)
                .ok_or(Error::Malformed)?,
        )
    }
}

#[cfg(any(test, feature = "testflight-kt"))]
fn testflight_keys() -> Result<Keys> {
    let pins = json(include_bytes!("../../../config/testflight/kt.json"))?;
    if pins.get("server").and_then(serde_json::Value::as_str) != Some("api.songbird.chat") {
        return Err(Error::Verify);
    }
    Keys::from_json(&pins)
}

#[cfg(any(test, not(feature = "testflight-kt")))]
fn configured_keys(log: Option<&str>, vrf: Option<&str>, debug: bool) -> Result<Option<Keys>> {
    match (log, vrf) {
        (Some(log), Some(vrf)) => Keys::parse(log, vrf).map(Some),
        (None, None) if debug => Ok(None),
        _ => Err(Error::Verify),
    }
}

#[cfg(feature = "testflight-kt")]
fn build_keys() -> Result<Option<Keys>> {
    testflight_keys().map(Some)
}

#[cfg(not(feature = "testflight-kt"))]
fn build_keys() -> Result<Option<Keys>> {
    configured_keys(
        option_env!("SONGBIRD_KT_LOG_KEY"),
        option_env!("SONGBIRD_KT_VRF_KEY"),
        cfg!(debug_assertions),
    )
}

fn decode_proof(s: &str, max_bytes: usize) -> Result<Vec<u8>> {
    if s.is_empty() {
        return Err(Error::Malformed);
    }
    crate::messenger::unhex_bounded(s, max_bytes)
}

fn lookup_body(body: ReadBody) -> Result<Lookup> {
    match body {
        ReadBody::Binary(b) => Lookup::parse(b.into()).ok_or(Error::Malformed),
        ReadBody::Json(b) => {
            let v = json(&b)?;
            let s = |k: &str| {
                v.get(k)
                    .and_then(serde_json::Value::as_str)
                    .ok_or(Error::Malformed)
            };
            Ok(Lookup {
                salt: unhex::<32>(s("salt")?)?.to_vec().into(),
                head: unhex::<113>(s("head")?)?.to_vec().into(),
                proof: decode_proof(s("proof")?, MAX_LOOKUP)?.into(),
            })
        }
    }
}

fn roots_body(body: ReadBody, count: u64) -> Result<Vec<[u8; 32]>> {
    let n = usize::try_from(count).map_err(|_| Error::Malformed)?;
    if !(2..=1001).contains(&n) {
        return Err(Error::Malformed);
    }
    match body {
        ReadBody::Binary(b) => {
            if b.len() != n * 32 {
                return Err(Error::Verify);
            }
            Ok(b.as_chunks::<32>().0.to_vec())
        }
        ReadBody::Json(b) => {
            let v = json(&b)?;
            let list = v
                .get("roots")
                .and_then(serde_json::Value::as_array)
                .ok_or(Error::Malformed)?;
            if list.len() != n {
                return Err(Error::Verify);
            }
            list.iter()
                .map(|r| unhex::<32>(r.as_str().unwrap_or_default()))
                .collect()
        }
    }
}

fn audit_body(body: ReadBody) -> Result<Vec<u8>> {
    match body {
        ReadBody::Binary(b) if (1..=MAX_AUDIT).contains(&b.len()) => Ok(b),
        ReadBody::Binary(_) => Err(Error::Malformed),
        ReadBody::Json(b) => decode_proof(
            json(&b)?
                .get("proof")
                .and_then(serde_json::Value::as_str)
                .ok_or(Error::Malformed)?,
            MAX_AUDIT,
        ),
    }
}

/// The most epochs one audit request spans (the server's limit).
const AUDIT_SPAN: u64 = 1_000;

/// The directory's kind code for device lists.
const DEVICE_LIST: u8 = 2;
const NOTICES: &str = "security_notices";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Verified,
    Pending,
    Noticed,
}

/// Scheduling outcome of one deferred log check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProofProgress {
    /// No more work.
    Idle,
    /// Another account is ready.
    More,
    /// Allow the directory time to publish a new list.
    Pending,
}

/// Something the user should know about the people they talk to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// `account` (this device's own, or a contact's) has `count` new devices.
    NewDevices { account: [u8; 16], count: u32 },
    /// The log doesn't vouch for `account`'s device list as the server served it.
    ListNotInLog { account: [u8; 16] },
    /// Two signed heads that can't both be true: the server shows different logs.
    Fork,
}

impl Notice {
    fn encode(self) -> [u8; 21] {
        let mut b = [0u8; 21];
        match self {
            Self::NewDevices { account, count } => {
                b[0] = 1;
                b[1..17].copy_from_slice(&account);
                b[17..].copy_from_slice(&count.to_be_bytes());
            }
            Self::ListNotInLog { account } => {
                b[0] = 2;
                b[1..17].copy_from_slice(&account);
            }
            Self::Fork => b[0] = 3,
        }
        b
    }

    fn decode(b: &[u8; 21]) -> Option<Self> {
        let account: [u8; 16] = b[1..17].try_into().ok()?;
        let count = u32::from_be_bytes(b[17..].try_into().ok()?);
        match b[0] {
            1 => Some(Self::NewDevices { account, count }),
            2 => Some(Self::ListNotInLog { account }),
            3 => Some(Self::Fork),
            _ => None,
        }
    }
}

/// A signed head: `version u8 (1) | epoch u64 | root [32] | time_ms u64 | signature [64]`.
fn open_head(b: &[u8], log: &[u8; 32]) -> Result<(u64, [u8; 32])> {
    if b.len() != 1 + 8 + 32 + 8 + 64 || b.first() != Some(&1) {
        return Err(Error::Malformed);
    }
    let (signed, sig) = b.split_at(1 + 8 + 32 + 8);
    let sig: [u8; 64] = sig.try_into().map_err(|_| Error::Malformed)?;
    let mut msg = b"songbird.v1/kt-head\0".to_vec();
    msg.extend_from_slice(signed);
    if !songbird_keys::ed25519_verify(log, &msg, &sig) {
        return Err(Error::Verify);
    }
    let epoch = u64::from_be_bytes(
        signed
            .get(1..9)
            .and_then(|x| x.try_into().ok())
            .ok_or(Error::Malformed)?,
    );
    let root: [u8; 32] = signed
        .get(9..41)
        .and_then(|x| x.try_into().ok())
        .ok_or(Error::Malformed)?;
    Ok((epoch, root))
}

fn value(salt: &[u8; 32], kind: u8, raw: &[u8; 32]) -> Vec<u8> {
    use aws_lc_rs::hmac;
    let k = hmac::Key::new(hmac::HMAC_SHA256, salt);
    let mut ctx = hmac::Context::with_key(&k);
    ctx.update(b"songbird.v1/kt-value\0");
    ctx.update(&[kind]);
    ctx.update(raw);
    ctx.sign().as_ref().to_vec()
}

pub(crate) fn list_digest(list: &[u8]) -> Result<[u8; 32]> {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, list)
        .as_ref()
        .try_into()
        .map_err(|_| Error::Malformed)
}

impl<N: Net> Messenger<N> {
    /// Queues a notice for the app.
    pub(crate) fn notice(&self, n: Notice) -> Result<()> {
        let mut all = self
            .store
            .secret(NOTICES)?
            .map(|v| v.to_vec())
            .unwrap_or_default();
        // A bounded queue: the newest 256.
        if all.len() >= 21 * 256 {
            all.drain(..21);
        }
        all.extend_from_slice(&n.encode());
        self.store.put_secret(NOTICES, &all)
    }

    /// The notices queued since the last call, oldest first.
    pub fn take_notices(&self) -> Result<Vec<Notice>> {
        let all = self.store.secret(NOTICES)?;
        self.store.put_secret(NOTICES, &[])?;
        Ok(all
            .map(|v| {
                v.as_chunks::<21>()
                    .0
                    .iter()
                    .filter_map(Notice::decode)
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn kt_keys(&mut self) -> Result<Keys> {
        if let Some(keys) = build_keys()? {
            return Ok(keys);
        }
        if let Some(k) = self.store.secret("kt_keys")? {
            if k.len() != 64 {
                return Err(Error::Malformed);
            }
            let (log, vrf) = k.split_at(32);
            return Keys::new(
                log.try_into().map_err(|_| Error::Malformed)?,
                vrf.try_into().map_err(|_| Error::Malformed)?,
            );
        }
        let (status, b) = self.net.api("GET", "/v1/kt/keys", Vec::new()).await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        let keys = Keys::from_json(&json(&b)?)?;
        let mut keep = keys.log.to_vec();
        keep.extend_from_slice(&keys.vrf);
        self.store.put_secret("kt_keys", &keep)?;
        Ok(keys)
    }

    /// Checks a head and keeps the newest: an older epoch, or the same epoch with another
    /// root, is a fork; a newer one must follow from the kept one by an audit proof.
    async fn accept_head(&mut self, epoch: u64, root: [u8; 32]) -> Result<()> {
        if let Some(h) = self.store.secret("kt_head")?
            && h.len() == 40
        {
            let seen = u64::from_be_bytes(
                h.get(..8)
                    .and_then(|x| x.try_into().ok())
                    .ok_or(Error::Malformed)?,
            );
            let seen_root: [u8; 32] = h
                .get(8..)
                .and_then(|x| x.try_into().ok())
                .ok_or(Error::Malformed)?;
            if epoch < seen || (epoch == seen && root != seen_root) {
                self.notice(Notice::Fork)?;
                return Err(Error::Verify);
            }
            if epoch == seen {
                return Ok(());
            }
            match self.audit(seen, seen_root, epoch, root).await {
                Ok(()) => {}
                Err(Error::Verify) => {
                    self.notice(Notice::Fork)?;
                    return Err(Error::Verify);
                }
                // Not checkable now (offline, throttled): the old head stays, checked next time.
                Err(e) => return Err(e),
            }
        }
        let mut b = epoch.to_be_bytes().to_vec();
        b.extend_from_slice(&root);
        self.store.put_secret("kt_head", &b)
    }

    /// Checks that epoch `to` (root `to_root`) extends epoch `from` (root `from_root`): akd's
    /// append-only proofs over every epoch's root, a span at a time.
    async fn audit(
        &mut self,
        from: u64,
        from_root: [u8; 32],
        to: u64,
        to_root: [u8; 32],
    ) -> Result<()> {
        let mut start = from;
        let mut start_root = from_root;
        while start < to {
            let end = to.min(start.saturating_add(AUDIT_SPAN));
            let body = serde_json::json!({ "from": start, "to": end })
                .to_string()
                .into_bytes();
            let (status, b) = self.net.compact_read(Read::Roots, body.clone()).await?;
            if status != 200 {
                return Err(Error::Server(status));
            }
            let roots = roots_body(b, end - start + 1)?;
            let want_end = if end == to { Some(to_root) } else { None };
            if roots.first() != Some(&start_root)
                || want_end.is_some_and(|r| roots.last() != Some(&r))
            {
                return Err(Error::Verify);
            }
            let (status, b) = self.net.compact_read(Read::Audit, body).await?;
            if status != 200 {
                return Err(Error::Server(status));
            }
            let proof = audit_body(b)?;
            let proof =
                pb::AppendOnlyProof::parse_from_bytes(&proof).map_err(|_| Error::Malformed)?;
            let proof = akd::AppendOnlyProof::try_from(&proof).map_err(|_| Error::Malformed)?;
            akd::auditor::audit_verify::<akd::WhatsAppV1Configuration>(roots.clone(), proof)
                .await
                .map_err(|_| Error::Verify)?;
            start_root = *roots.last().ok_or(Error::Malformed)?;
            start = end;
        }
        Ok(())
    }

    /// Checks that the log publishes exactly `list` (its signed bytes) as `account`'s device
    /// list. `Ok(false)`: not in the log yet (an epoch away); a contradiction is noticed.
    pub async fn kt_check_list(&mut self, account: &[u8; 16], list: &[u8]) -> Result<bool> {
        Ok(self.check_digest(account, list_digest(list)?).await? == Check::Verified)
    }

    /// Check one queued list. Leave unpublished and unavailable proofs for a later pass.
    /// Returns whether more work remains. The host backs off on errors or publication lag.
    pub async fn check_next_proof(&mut self) -> Result<ProofProgress> {
        let Some((account, hash)) = self.store.next_proof()? else {
            return Ok(ProofProgress::Idle);
        };
        let checked = self.check_digest(&account, hash).await;
        self.store.finish_proof(
            &account,
            !matches!(checked, Ok(Check::Verified | Check::Noticed)),
        )?;
        if checked? == Check::Pending {
            return Ok(ProofProgress::Pending);
        }
        Ok(if self.store.next_proof()?.is_some() {
            ProofProgress::More
        } else {
            ProofProgress::Idle
        })
    }

    async fn check_digest(&mut self, account: &[u8; 16], raw: [u8; 32]) -> Result<Check> {
        let Keys { vrf, log } = self.kt_keys().await?;
        let body = serde_json::json!({ "account": hex(account), "kind": "device_list" })
            .to_string()
            .into_bytes();
        let (status, b) = self.net.compact_read(Read::Lookup, body).await?;
        if status == 404 {
            return Ok(Check::Pending);
        }
        if status != 200 {
            return Err(Error::Server(status));
        }
        let Lookup { salt, head, proof } = lookup_body(b)?;
        let salt: [u8; 32] = salt.as_ref().try_into().map_err(|_| Error::Malformed)?;
        let (epoch, root) = open_head(&head, &log)?;
        // A signed fork is evidence even if the accompanying lookup proof is invalid.
        self.accept_head(epoch, root).await?;
        let proof = pb::LookupProof::parse_from_bytes(&proof).map_err(|_| Error::Malformed)?;
        let proof = akd::LookupProof::try_from(&proof).map_err(|_| Error::Malformed)?;
        let mut label = vec![DEVICE_LIST];
        label.extend_from_slice(account);
        let r = akd::client::lookup_verify::<akd::WhatsAppV1Configuration>(
            &vrf,
            root,
            epoch,
            akd::AkdLabel(label),
            proof,
        )
        .map_err(|_| Error::Verify)?;
        if r.value.0 == value(&salt, DEVICE_LIST, &raw) {
            return Ok(Check::Verified);
        }
        // The log holds another list: either this one is newer than the log's epoch (checked
        // again next time), or the server served a list the log doesn't vouch for.
        let pending = self
            .store
            .secret(&format!("kt_pending.{}", hex(account)))?
            .is_some_and(|p| p.as_slice() == raw);
        if pending {
            self.notice(Notice::ListNotInLog { account: *account })?;
            return Ok(Check::Noticed);
        }

        self.store
            .put_secret(&format!("kt_pending.{}", hex(account)), &raw)?;
        Ok(Check::Pending)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
    use super::*;

    #[test]
    fn legacy_and_compact_proof_fields_agree() {
        let v = serde_json::json!({"salt":"01".repeat(32),"head":"02".repeat(113),"proof":"03".repeat(1024)});
        let expected = lookup_body(ReadBody::Json(v.to_string().into_bytes())).unwrap();
        assert_eq!(
            lookup_body(ReadBody::Binary(expected.encode_body().to_vec())).unwrap(),
            expected
        );
        assert!(lookup_body(ReadBody::Binary(v.to_string().into_bytes())).is_err());
        assert_eq!(
            audit_body(ReadBody::Binary(vec![1, 255])).unwrap(),
            vec![1, 255]
        );
        assert!(audit_body(ReadBody::Binary(vec![])).is_err());
        let roots = vec![[1u8; 32], [2; 32]];
        assert_eq!(
            roots_body(ReadBody::Binary(roots.concat()), 2).unwrap(),
            roots
        );
        assert!(roots_body(ReadBody::Binary(vec![0; 63]), 2).is_err());
        assert!(roots_body(ReadBody::Binary(vec![0; 96]), 2).is_err());
    }

    #[test]
    fn transparency_proofs_have_their_own_decode_limits() {
        let bytes = vec![0xab; 4097];
        let encoded = hex(&bytes);
        assert_eq!(decode_proof(&encoded, bytes.len()).unwrap(), bytes);
        assert_eq!(
            decode_proof(&encoded, bytes.len() - 1),
            Err(Error::Malformed)
        );
        for bad in ["", "+1", "f", "gg", "00é"] {
            assert_eq!(decode_proof(bad, 16), Err(Error::Malformed));
        }
        assert!(crate::messenger::unhex_vec(&encoded).is_err());
    }

    #[test]
    fn testflight_pins_match_the_deployment_in_role_order() {
        let keys = testflight_keys().unwrap();
        let mut pair = keys.log.to_vec();
        pair.extend_from_slice(&keys.vrf);
        assert_eq!(
            hex(&list_digest(&pair).unwrap()),
            "80dc2668075f0332dee8fb16623eb7f67808f94dfa24aa903a3f95f4cd9139d6"
        );
        assert!(akd::ecvrf::VRFPublicKey::try_from(keys.vrf.as_slice()).is_ok());
        assert!(Keys::new(keys.log, keys.log).is_err());
        assert!(Keys::new([0; 32], keys.vrf).is_err());
        assert!(Keys::new(keys.log, [0; 32]).is_err());
        #[cfg(feature = "testflight-kt")]
        assert!(matches!(build_keys(), Ok(Some(k)) if k.log == keys.log && k.vrf == keys.vrf));
    }

    #[test]
    fn only_a_debug_build_without_any_pins_may_use_first_contact() {
        let keys = testflight_keys().unwrap();
        let log = hex(&keys.log);
        let vrf = hex(&keys.vrf);
        assert!(configured_keys(None, None, true).unwrap().is_none());
        assert!(configured_keys(None, None, false).is_err());
        for debug in [true, false] {
            assert!(configured_keys(Some(&log), None, debug).is_err());
            assert!(configured_keys(None, Some(&vrf), debug).is_err());
            assert!(configured_keys(Some(&log), Some("00"), debug).is_err());
            assert!(
                configured_keys(Some(&log), Some(&vrf), debug)
                    .unwrap()
                    .is_some()
            );
        }
    }

    #[test]
    fn notices_round_trip_and_heads_are_checked() {
        for n in [
            Notice::NewDevices {
                account: [7; 16],
                count: 2,
            },
            Notice::ListNotInLog { account: [8; 16] },
            Notice::Fork,
        ] {
            assert_eq!(Notice::decode(&n.encode()), Some(n));
        }
        let key = aws_lc_rs::signature::Ed25519KeyPair::generate().unwrap();
        let log: [u8; 32] = aws_lc_rs::signature::KeyPair::public_key(&key)
            .as_ref()
            .try_into()
            .unwrap();
        let mut head = vec![1];
        head.extend_from_slice(&5u64.to_be_bytes());
        head.extend_from_slice(&[9; 32]);
        head.extend_from_slice(&1u64.to_be_bytes());
        let mut msg = b"songbird.v1/kt-head\0".to_vec();
        msg.extend_from_slice(&head);
        head.extend_from_slice(key.sign(&msg).as_ref());
        assert_eq!(open_head(&head, &log).unwrap(), (5, [9; 32]));
        let mut bad = head.clone();
        bad[9] ^= 1;
        assert_eq!(open_head(&bad, &log), Err(Error::Verify));
    }
}
