//! Groups on MLS: Songbird's OpenMLS provider for devices.
//!
//! - [`crypto`]: X-Wing, HPKE and the rest on aws-lc-rs.
//! - [`DeviceProvider`]: that crypto, aws-lc-rs randomness, and OpenMLS's in-memory storage,
//!   which the messenger persists into the `SQLCipher` store after every group operation
//!   ([`DeviceProvider::snapshot`], [`DeviceProvider::restore`]).

pub mod client;
pub mod crypto;
pub mod links;
mod receipts;

/// A member's role in a group (§6).
pub use songbird_groups::roles::{FLAG_APPROVAL, Policy, Role, Roles};

use openmls::prelude::tls_codec::VLBytes;
use openmls_memory_storage::MemoryStorage;
use openmls_traits::{OpenMlsProvider, types::HpkePrivateKey};

use crate::{Error, Result};

/// The label under which `openmls_memory_storage` has the keys of a group's tree.
const TREE_KEYS: &[u8] = b"EpochKeyPairs";

/// The OpenMLS provider of this device.
#[derive(Debug, Default)]
pub struct DeviceProvider {
    crypto: crypto::DeviceCrypto,
    rand: crypto::DeviceRand,
    storage: MemoryStorage,
}

impl OpenMlsProvider for DeviceProvider {
    type CryptoProvider = crypto::DeviceCrypto;
    type RandProvider = crypto::DeviceRand;
    type StorageProvider = MemoryStorage;

    fn storage(&self) -> &Self::StorageProvider {
        &self.storage
    }

    fn crypto(&self) -> &Self::CryptoProvider {
        &self.crypto
    }

    fn rand(&self) -> &Self::RandProvider {
        &self.rand
    }
}

impl DeviceProvider {
    /// The private half of a key that this device has in a group's tree now. `OpenMLS` keeps it
    /// and has no way to ask for it.
    pub(crate) fn tree_key(&self, public: &[u8]) -> Result<HpkePrivateKey> {
        let half = |pair: &mut serde_json::Value, name: &str| {
            pair.pointer_mut(name)
                .map(serde_json::Value::take)
                .ok_or(Error::Storage)
        };
        let values = self.storage.values.read().map_err(|_| Error::Storage)?;
        for (_, pairs) in values.iter().filter(|(k, _)| k.starts_with(TREE_KEYS)) {
            let pairs: Vec<serde_json::Value> =
                serde_json::from_slice(pairs).map_err(|_| Error::Storage)?;
            for mut pair in pairs {
                let key: VLBytes = serde_json::from_value(half(&mut pair, "/public_key/key")?)
                    .map_err(|_| Error::Storage)?;
                if key.as_slice() == public {
                    return serde_json::from_value(half(&mut pair, "/private_key/key")?)
                        .map_err(|_| Error::Storage);
                }
            }
        }
        Err(Error::Storage)
    }

    /// Every key and value OpenMLS stored (group state, own leaf keys, KeyPackages' private
    /// halves), for the encrypted store.
    pub fn snapshot(&self) -> Result<zeroize::Zeroizing<Vec<u8>>> {
        let values = self.storage.values.read().map_err(|_| Error::Storage)?;
        let mut out = zeroize::Zeroizing::new(Vec::new());
        out.push(1);
        out.extend_from_slice(
            &u32::try_from(values.len())
                .map_err(|_| Error::Storage)?
                .to_be_bytes(),
        );
        for (k, v) in values.iter() {
            crate::crypto::put_bytes32(&mut out, k)?;
            crate::crypto::put_bytes32(&mut out, v)?;
        }
        Ok(out)
    }

    /// The provider with what [`Self::snapshot`] saved.
    pub fn restore(bytes: &[u8]) -> Result<Self> {
        let mut r = crate::crypto::Reader::new(bytes);
        if r.u8()? != 1 {
            return Err(Error::Storage);
        }
        let n = r.u32()?;
        let mut map = std::collections::HashMap::new();
        for _ in 0..n {
            let k = r.bytes32(1 << 20)?.to_vec();
            let v = r.bytes32(16 << 20)?.to_vec();
            map.insert(k, v);
        }
        r.finish()?;
        let storage = MemoryStorage::default();
        *storage.values.write().map_err(|_| Error::Storage)? = map;
        Ok(Self {
            storage,
            ..Self::default()
        })
    }
}

#[cfg(feature = "benchmark-adds")]
pub mod opportunistic;

pub mod private;
