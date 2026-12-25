//! Bridge the existing device directory to libsignal. Each operation works on a
//! private in-memory store. Only authenticated changes reach Songbird's store.

use std::time::SystemTime;

use futures_util::FutureExt;
use libsignal_protocol::{
    self as signal, Aci, CiphertextMessage, DeviceId, GenericSignedPreKey, IdentityKey,
    IdentityKeyStore, InMemSignalProtocolStore, KeyPair, KyberPreKeyRecord, KyberPreKeyStore,
    PreKeyBundle, PreKeyRecord, PreKeySignalMessage, PreKeyStore, ProtocolAddress, PublicKey,
    SessionRecord, SessionStore, SessionUsabilityRequirements as Requirements, SignalMessage,
    SignalProtocolError, SignedPreKeyRecord, SignedPreKeyStore, Timestamp, kem,
};
use zeroize::Zeroizing;

use super::{Address, Bundle, Decrypted, Inner, Kind, Local, Prekeys, Session, Sessions};
use crate::crypto::{X25519Pair, parse_x25519, serialize_x25519};
use crate::{Error, Result};

// Songbird assigns a full UUID to each device. Give each its own Signal
// address, with one registration and one slot. Account ownership is checked
// separately against the signed device list.
const REGISTRATION: u32 = 1;

fn address(device: [u8; 16]) -> Result<ProtocolAddress> {
    let slot = DeviceId::new(1).map_err(|_| Error::Malformed)?;
    Ok(ProtocolAddress::new(
        Aci::from_uuid_bytes(device).service_id_string(),
        slot,
    ))
}

fn public(raw: &[u8; 32]) -> Result<PublicKey> {
    PublicKey::deserialize(&serialize_x25519(raw)).map_err(|_| Error::Malformed)
}

fn pair(key: &X25519Pair) -> Result<KeyPair> {
    KeyPair::from_public_and_private(&serialize_x25519(&key.public()), key.secret())
        .map_err(|_| Error::Malformed)
}

fn failure(error: &SignalProtocolError) -> Error {
    match error {
        SignalProtocolError::DuplicatedMessage(..) => Error::Duplicate,
        SignalProtocolError::SessionNotFound(_) => Error::NoSession,
        SignalProtocolError::InvalidSignedPreKeyId
        | SignalProtocolError::InvalidKyberPreKeyId
        | SignalProtocolError::InvalidPreKeyId => Error::UnknownPrekey,
        _ => Error::Verify,
    }
}

// libsignal's in-memory stores have no I/O or suspension points. Never
// block a caller's executor if that contract changes.
fn ready<T>(
    operation: impl Future<Output = std::result::Result<T, SignalProtocolError>>,
) -> Result<T> {
    operation
        .now_or_never()
        .ok_or(Error::Storage)?
        .map_err(|e| failure(&e))
}

#[derive(Clone)]
pub(super) struct Record(Zeroizing<Vec<u8>>);

impl std::fmt::Debug for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Signal session")
    }
}

impl Record {
    pub(super) fn bytes(&self) -> &[u8] {
        &self.0
    }

    fn load(&self) -> Result<SessionRecord> {
        SessionRecord::deserialize(&self.0).map_err(|_| Error::Malformed)
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Session> {
        let record = Self(Zeroizing::new(bytes.to_vec()));
        let state = record.load()?;
        let key = state
            .remote_identity_key_bytes()
            .map_err(|e| failure(&e))?
            .ok_or(Error::Malformed)?;
        let remote_identity = parse_x25519(&key)?;
        check_suite(&state)?;
        Ok(Session {
            remote_identity,
            state: record,
        })
    }

    pub(super) fn can_send(&self) -> bool {
        self.load()
            .and_then(|state| {
                state
                    .has_usable_sender_chain(
                        SystemTime::now(),
                        Requirements::NotStale
                            | Requirements::EstablishedWithPqxdh
                            | Requirements::Spqr,
                    )
                    .map_err(|e| failure(&e))
            })
            .unwrap_or(false)
    }
}

fn check_suite(state: &SessionRecord) -> Result<()> {
    if !state
        .has_usable_sender_chain(
            SystemTime::now(),
            Requirements::EstablishedWithPqxdh | Requirements::Spqr,
        )
        .map_err(|e| failure(&e))?
    {
        return Err(Error::Verify);
    }
    Ok(())
}

struct Exchange {
    local: ProtocolAddress,
    remote: ProtocolAddress,
    store: InMemSignalProtocolStore,
}

impl Exchange {
    fn new(
        local: &Local,
        device: [u8; 16],
        peer: &[u8; 32],
        record: Option<&Record>,
    ) -> Result<Self> {
        let remote = address(device)?;
        let mut store = InMemSignalProtocolStore::new(pair(&local.identity)?.into(), REGISTRATION)
            .map_err(|e| failure(&e))?;
        ready(
            store
                .identity_store
                .save_identity(&remote, &IdentityKey::new(public(peer)?)),
        )?;
        if let Some(record) = record {
            let state = record.load()?;
            if state.local_identity_key_bytes().map_err(|e| failure(&e))?
                != serialize_x25519(&local.identity.public())
            {
                return Err(Error::Verify);
            }
            ready(store.session_store.store_session(&remote, &state))?;
        }
        Ok(Self {
            local: address(local.device)?,
            remote,
            store,
        })
    }

    fn finish(&self) -> Result<Record> {
        let state =
            ready(self.store.session_store.load_session(&self.remote))?.ok_or(Error::NoSession)?;
        check_suite(&state)?;
        Ok(Record(Zeroizing::new(
            state.serialize().map_err(|e| failure(&e))?,
        )))
    }

    fn supply(&mut self, keys: &Prekeys, message: &PreKeySignalMessage) -> Result<()> {
        // Only the private keys are read on receipt. Upload signatures and
        // timestamps are not stored locally.
        let epoch = Timestamp::from_epoch_millis(0);
        let id = message.signed_pre_key_id();
        let signed = keys.signed(id.into()).ok_or(Error::UnknownPrekey)?;
        ready(
            self.store
                .signed_pre_key_store
                .save_signed_pre_key(id, &SignedPreKeyRecord::new(id, epoch, &pair(signed)?, &[])),
        )?;
        let id = message.kyber_pre_key_id().ok_or(Error::Malformed)?;
        let key = keys.kem(id.into()).ok_or(Error::UnknownPrekey)?;
        let mut secret = Zeroizing::new(vec![songbird_keys::kem::TYPE_ML_KEM_1024]);
        secret.extend_from_slice(key.secret());
        let kem_pair = kem::KeyPair::from_public_and_private(&super::kem_serialized(key), &secret)
            .map_err(|e| failure(&e))?;
        ready(
            self.store
                .kyber_pre_key_store
                .save_kyber_pre_key(id, &KyberPreKeyRecord::new(id, epoch, &kem_pair, &[])),
        )?;
        if let Some(id) = message.pre_key_id() {
            let key = keys.one_time.get(&id.into()).ok_or(Error::UnknownPrekey)?;
            ready(
                self.store
                    .pre_key_store
                    .save_pre_key(id, &PreKeyRecord::new(id, &pair(key)?)),
            )?;
        }
        Ok(())
    }

    fn receive(&mut self, message: &CiphertextMessage) -> Result<Zeroizing<Vec<u8>>> {
        let s = &mut self.store;
        ready(signal::message_decrypt(
            message,
            &self.remote,
            &self.local,
            &mut s.session_store,
            &mut s.identity_store,
            &mut s.pre_key_store,
            &s.signed_pre_key_store,
            &mut s.kyber_pre_key_store,
            &mut rand::rng(),
        ))
        .map(Zeroizing::new)
    }
}

pub(super) fn start(local: &Local, bundle: &Bundle, prior: Option<&Record>) -> Result<Record> {
    bundle.verify()?;
    let mut op = Exchange::new(local, bundle.device, &bundle.identity, prior)?;
    let one_time = bundle
        .one_time
        .map(|(id, key)| public(&key).map(|p| (id.into(), p)))
        .transpose()?;
    let prekeys = PreKeyBundle::new(
        REGISTRATION,
        op.remote.device_id(),
        one_time,
        bundle.signed_id.into(),
        public(&bundle.signed)?,
        bundle.signed_sig.to_vec(),
        bundle.kem_id.into(),
        kem::PublicKey::deserialize(&bundle.kem).map_err(|e| failure(&e))?,
        bundle.kem_sig.to_vec(),
        IdentityKey::new(public(&bundle.identity)?),
    )
    .map_err(|e| failure(&e))?;
    ready(signal::initiate_session(
        &op.remote,
        &op.local,
        &mut op.store.session_store,
        &mut op.store.identity_store,
        &prekeys,
        SystemTime::now(),
        &mut rand::rng(),
    ))?;
    op.finish()
}

pub(super) fn encrypt(
    local: &Local,
    to: &Address,
    peer: &[u8; 32],
    record: &Record,
    text: &[u8],
) -> Result<(Record, Kind, Vec<u8>)> {
    let mut op = Exchange::new(local, to.1, peer, Some(record))?;
    let message = ready(signal::message_encrypt(
        text,
        &op.remote,
        &op.local,
        &mut op.store.session_store,
        &mut op.store.identity_store,
        SystemTime::now(),
        &mut rand::rng(),
    ))?;
    let kind = match message {
        CiphertextMessage::PreKeySignalMessage(_) => Kind::Prekey,
        CiphertextMessage::SignalMessage(_) => Kind::Message,
        _ => return Err(Error::Malformed),
    };
    Ok((op.finish()?, kind, message.serialize().to_vec()))
}

impl Sessions {
    pub(super) fn receive_signal(
        &mut self,
        local: &Local,
        keys: &mut Prekeys,
        inner: &Inner,
        sender: Option<[u8; 32]>,
    ) -> Result<Decrypted> {
        let addr = (inner.account, inner.device);
        let (message, claimed) = match inner.kind {
            Kind::Prekey => {
                let m = PreKeySignalMessage::try_from(inner.body.as_slice())
                    .map_err(|e| failure(&e))?;
                let key = parse_x25519(&m.identity_key().serialize())?;
                (CiphertextMessage::PreKeySignalMessage(m), Some(key))
            }
            Kind::Message => (
                CiphertextMessage::SignalMessage(
                    SignalMessage::try_from(inner.body.as_slice()).map_err(|e| failure(&e))?,
                ),
                None,
            ),
        };
        let existing = self.get(&addr);
        let remote_identity = sender
            .or_else(|| existing.map(|s| s.remote_identity))
            .ok_or(if claimed.is_some() {
                Error::Verify
            } else {
                Error::NoSession
            })?;
        if claimed.is_some_and(|id| id != remote_identity) {
            return Err(Error::Verify);
        }
        let prior = existing
            .filter(|s| s.remote_identity == remote_identity)
            .map(|s| &s.state);
        let mut op = Exchange::new(local, inner.device, &remote_identity, prior)?;
        // First allow libsignal to match a repeated initiation against its
        // active or archived session without consuming any fresh prekeys.
        let result = if prior.is_some() {
            op.receive(&message)
        } else if claimed.is_some() {
            Err(Error::UnknownPrekey)
        } else {
            return Err(Error::NoSession);
        };
        let (plaintext, state, new_session) = match result {
            Err(Error::UnknownPrekey) => {
                let CiphertextMessage::PreKeySignalMessage(ref init) = message else {
                    return Err(Error::Malformed);
                };
                sender.ok_or(Error::Verify)?;
                let kem = u32::from(init.kyber_pre_key_id().ok_or(Error::Malformed)?);
                let marker = (
                    kem,
                    init.signed_pre_key_id().into(),
                    parse_x25519(&init.base_key().serialize())?,
                );
                if keys.seen.contains(&marker) {
                    return Err(Error::Duplicate);
                }
                op.supply(keys, init)?;
                let text = op.receive(&message)?;
                let state = op.finish()?;
                if let Some(id) = init.pre_key_id() {
                    keys.one_time.remove(&id.into());
                }
                if keys.one_time_kem.remove(&kem).is_none() {
                    keys.seen.insert(marker);
                }
                (text, state, true)
            }
            other => (other?, op.finish()?, false),
        };
        self.put(
            addr,
            Session {
                remote_identity,
                state,
            },
        );
        Ok(Decrypted {
            account: inner.account,
            device: inner.device,
            plaintext,
            new_session,
        })
    }
}
