//! A mailbox with the devices that use it: each gives its key before its first message, as at
//! registration, and opens what it fetches.
#![allow(dead_code, reason = "each test file uses its own part")]

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ops::Deref;
use std::sync::Arc;

use bytes::Bytes;
use songbird_mailbox::{Mailbox as _, MailboxError, StoreOutcome, StoreRequest, Stored};
use songbird_trial_fdb_mailbox::lock::Phone;
use songbird_trial_fdb_mailbox::xwing::Secret;
use songbird_trial_fdb_mailbox::{FdbConfig, FdbMailbox, KeyError};
use songbird_types::DeviceId;
use tokio::sync::Mutex;

pub type Phones = Arc<Mutex<HashMap<DeviceId, Phone>>>;

pub struct WithPhones {
    pub mailbox: FdbMailbox,
    pub phones: Phones,
}

impl Deref for WithPhones {
    type Target = FdbMailbox;

    fn deref(&self) -> &FdbMailbox {
        &self.mailbox
    }
}

impl WithPhones {
    pub fn connect(cfg: FdbConfig) -> Self {
        Self::node(cfg, Arc::default())
    }

    /// Another node for the same devices.
    pub fn node(cfg: FdbConfig, phones: Phones) -> Self {
        let mailbox = FdbMailbox::connect(cfg).unwrap();
        Self { mailbox, phones }
    }

    pub async fn store(&self, req: StoreRequest) -> Result<StoreOutcome, MailboxError> {
        {
            let mut phones = self.phones.lock().await;
            for d in req.payload.devices() {
                if let Entry::Vacant(e) = phones.entry(*d) {
                    let phone = Phone::new().unwrap();
                    self.mailbox
                        .set_key(d, &phone.public().unwrap())
                        .await
                        .unwrap();
                    e.insert(phone);
                }
            }
        }
        self.mailbox.store(req).await
    }

    pub async fn fetch_after(
        &self,
        device: &DeviceId,
        after: u64,
        limit: usize,
    ) -> Result<Vec<Stored>, MailboxError> {
        let locked = self.mailbox.fetch_after(device, after, limit).await?;
        if locked.is_empty() {
            return Ok(locked);
        }
        let starts = self.mailbox.chains(device).await?;
        let mut phones = self.phones.lock().await;
        let phone = phones.get_mut(device).unwrap();
        Ok(locked
            .into_iter()
            .map(|m| Stored {
                seq: m.seq,
                envelope: Bytes::from(phone.open(m.seq, &m.envelope, &starts).unwrap()),
            })
            .collect())
    }

    /// The device replaces its key.
    pub async fn rotate(&self, device: &DeviceId) -> Result<u64, KeyError> {
        let next = Secret::generate().unwrap();
        let since = self
            .mailbox
            .set_key(device, &next.public().unwrap())
            .await?;
        let mut phones = self.phones.lock().await;
        phones.get_mut(device).unwrap().rotated(next, since);
        Ok(since)
    }
}
