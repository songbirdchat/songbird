//! A map in copy-on-write parts: cloning it copies pointers, and changing a clone copies only the
//! parts it touches. That is what makes the next directory snapshot cost what changed, not what
//! exists, while readers keep the snapshot they hold.

use std::collections::HashMap;
use std::sync::Arc;

use songbird_types::{AccountId, DeviceId};

/// Parts per map. At a million entries a change copies about a thousand of them; a clone copies
/// this many pointers.
const SHARDS: usize = 1024;

/// A random 16-byte identifier: its first bytes spread entries evenly over the shards.
pub(crate) trait Id: Copy + Eq + std::hash::Hash {
    fn bytes(&self) -> &[u8; 16];
}

impl Id for DeviceId {
    fn bytes(&self) -> &[u8; 16] {
        self.as_bytes()
    }
}

impl Id for AccountId {
    fn bytes(&self) -> &[u8; 16] {
        self.as_bytes()
    }
}

/// See the module.
#[derive(Clone)]
pub(crate) struct Shards<K, V> {
    parts: Box<[Arc<HashMap<K, V>>]>,
}

impl<K: Id, V: Clone> Default for Shards<K, V> {
    fn default() -> Self {
        Self {
            parts: (0..SHARDS).map(|_| Arc::default()).collect(),
        }
    }
}

impl<K: Id, V: Clone> Shards<K, V> {
    fn index(key: &K) -> usize {
        let [a, b, ..] = *key.bytes();
        usize::from(u16::from_be_bytes([a, b])) % SHARDS
    }

    /// The part holding `key`, copied first if another snapshot shares it.
    fn part_mut(&mut self, key: &K) -> Option<&mut HashMap<K, V>> {
        self.parts.get_mut(Self::index(key)).map(Arc::make_mut)
    }

    pub(crate) fn get(&self, key: &K) -> Option<&V> {
        self.parts.get(Self::index(key))?.get(key)
    }

    pub(crate) fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.part_mut(&key)?.insert(key, value)
    }

    pub(crate) fn remove(&mut self, key: &K) -> Option<V> {
        // An absent key copies nothing.
        self.get(key)?;
        self.part_mut(key)?.remove(key)
    }

    /// The value under `key`, the default one if there is none yet.
    pub(crate) fn entry(&mut self, key: K) -> Option<&mut V>
    where
        V: Default,
    {
        Some(self.part_mut(&key)?.entry(key).or_default())
    }

    pub(crate) fn len(&self) -> usize {
        self.parts.iter().map(|p| p.len()).sum()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.parts.iter().all(|p| p.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(n: u16) -> DeviceId {
        let mut b = [0; 16];
        b[..2].copy_from_slice(&n.to_be_bytes());
        DeviceId::from_bytes(b)
    }

    #[test]
    fn a_changed_clone_leaves_the_original_and_copies_one_part() {
        let mut a: Shards<DeviceId, u32> = Shards::default();
        for n in 0..2_048 {
            a.insert(dev(n), u32::from(n));
        }
        let mut b = a.clone();
        assert_eq!(b.insert(dev(5), 99), Some(5));
        assert_eq!(b.remove(&dev(5 + 1_024)), Some(1_029), "same part");
        assert_eq!((a.get(&dev(5)), b.get(&dev(5))), (Some(&5), Some(&99)));
        assert_eq!((a.len(), b.len()), (2_048, 2_047));
        let copied = a
            .parts
            .iter()
            .zip(&b.parts)
            .filter(|(x, y)| !Arc::ptr_eq(x, y))
            .count();
        assert_eq!(copied, 1);
    }

    #[test]
    fn removing_an_absent_key_copies_nothing() {
        let a: Shards<DeviceId, u32> = Shards::default();
        let mut b = a.clone();
        assert_eq!(b.remove(&dev(1)), None);
        assert!(a.parts.iter().zip(&b.parts).all(|(x, y)| Arc::ptr_eq(x, y)));
        assert!(b.is_empty());
    }
}
