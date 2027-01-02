//! One atomic encrypted vault item per device. A pending seed survives either
//! side crashing between committing a key change and receiving `AuthOk`.
use crate::vault::Vault;
use songbird_client::{KeyError, MailboxKeys};
use songbird_mailbox_lock::xwing::Secret;
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;
const ITEM: &str = "mailbox_xwing_v1";
const ROTATE_AFTER: u64 = 86400;
pub(crate) struct Keys {
    pub(crate) vault: Arc<Vault>,
    pub(crate) device: [u8; 16],
}
fn now() -> Result<u64, KeyError> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| KeyError)?
        .as_secs())
}
impl Keys {
    fn save(&self, old: Option<&[u8]>, bytes: &[u8]) -> Result<(), KeyError> {
        self.vault
            .replace_device_item(&self.device, ITEM, old, bytes)
            .map_err(|_| KeyError)
    }
    fn record(&self, time: u64, seed: &[u8; 32]) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(88));
        out.extend_from_slice(&self.device);
        out.extend_from_slice(&time.to_be_bytes());
        out.extend_from_slice(seed);
        out
    }
    fn load_at(&self, time: u64) -> Result<(Secret, Option<Secret>), KeyError> {
        let Some(bytes) = self.vault.get(ITEM) else {
            let seed = Zeroizing::new(crate::wire::random());
            self.save(None, &self.record(time, &seed))?;
            return Ok((Secret::from_seed(&seed), None));
        };
        let (device, rest) = bytes.split_first_chunk::<16>().ok_or(KeyError)?;
        if device != &self.device {
            return Err(KeyError);
        }
        let (created, rest) = rest.split_first_chunk::<8>().ok_or(KeyError)?;
        let (current, pending) = rest.split_first_chunk::<32>().ok_or(KeyError)?;
        let next = if !pending.is_empty() {
            Some(Secret::from_seed(pending.try_into().map_err(|_| KeyError)?))
        } else if time.saturating_sub(u64::from_be_bytes(*created)) >= ROTATE_AFTER {
            let seed = Zeroizing::new(crate::wire::random::<32>());
            let mut updated = Zeroizing::new(Vec::with_capacity(88));
            updated.extend_from_slice(&bytes);
            updated.extend_from_slice(seed.as_ref());
            self.save(Some(&bytes), &updated)?;
            Some(Secret::from_seed(&seed))
        } else {
            None
        };
        Ok((Secret::from_seed(current), next))
    }
}
impl MailboxKeys for Keys {
    fn load(&self) -> Result<(Secret, Option<Secret>), KeyError> {
        self.load_at(now()?)
    }
    fn promote(&self, public: &[u8]) -> Result<(), KeyError> {
        let bytes = self.vault.get(ITEM).ok_or(KeyError)?;
        if !bytes.starts_with(&self.device) {
            return Err(KeyError);
        }
        let seed = bytes
            .get(56..)
            .ok_or(KeyError)?
            .try_into()
            .map_err(|_| KeyError)?;
        if Secret::from_seed(seed).public().map_err(|_| KeyError)? != public {
            return Err(KeyError);
        }
        self.save(Some(&bytes), &self.record(now()?, seed))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_during_rotation_and_erase() {
        let dir = tempfile::tempdir().unwrap();
        let device = [3; 16];
        let open = || Keys {
            device,
            vault: Arc::new(
                Vault::open(dir.path(), &crate::platform::VaultKey::new([2; 32])).unwrap(),
            ),
        };
        let keys = open();
        keys.vault.put(crate::core::item::DEVICE, &device).unwrap();
        let first = keys.load_at(1).unwrap().0.public().unwrap();
        let next = keys
            .load_at(ROTATE_AFTER + 1)
            .unwrap()
            .1
            .unwrap()
            .public()
            .unwrap();
        drop(keys);
        let keys = open();
        let (active, pending) = keys.load().unwrap();
        assert_eq!(first, active.public().unwrap());
        assert_eq!(next, pending.unwrap().public().unwrap());
        assert!(keys.promote(&first).is_err());
        keys.promote(&next).unwrap();
        drop(keys);
        let keys = open();
        assert_eq!(keys.load().unwrap().0.public().unwrap(), next);
        keys.vault.clear().unwrap();
        assert!(keys.load().is_err());
        assert!(keys.vault.get(ITEM).is_none());
    }
}
