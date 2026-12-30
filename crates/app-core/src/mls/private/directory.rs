//! Signed MLS keys for fresh groups. Only the signature is public on a
//! KeyPackage. The roster travels inside the sealed invitation.
use super::{
    AccountId, BTreeMap, DeviceSigner, Error, GROUP_CIPHERSUITE, Local, Reader, Result, Zeroizing,
    device,
};
use openmls::prelude::{Extension, Extensions, KeyPackage, UnknownExtension};
use songbird_groups::roles::MAX_ENTRIES;
type Id = [u8; 16];
pub(crate) const BINDING: u16 = 0xF5B1;
pub(super) const ROW: usize = 128;
fn statement(account: &Id, device: &Id, key: &[u8]) -> Vec<u8> {
    [
        b"songbird private signing key v1\0".as_slice(),
        account,
        device,
        key,
    ]
    .concat()
}
pub fn extensions(local: &Local, signer: &DeviceSigner) -> Result<Extensions<KeyPackage>> {
    let sig = local
        .identity
        .sign(&statement(&local.account, &local.device, signer.public()))?;
    Extensions::single(Extension::Unknown(BINDING, UnknownExtension(sig.to_vec())))
        .map_err(|_| Error::Malformed)
}
struct Pin {
    account: Id,
    key: [u8; 32],
    proof: [u8; 64],
}
impl Pin {
    fn write(&self, d: &Id, out: &mut Vec<u8>) {
        out.extend(d);
        out.extend(self.account);
        out.extend(self.key);
        out.extend(self.proof);
    }
}
#[derive(Default)]
pub struct Directory(BTreeMap<Id, Pin>);
impl std::fmt::Debug for Directory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Directory(..)")
    }
}
impl Directory {
    pub(super) fn addresses(&self) -> impl Iterator<Item = (Id, Id)> + '_ {
        self.0.iter().map(|(device, pin)| (pin.account, *device))
    }
    /// The rows of the devices that `pick` takes.
    pub(super) fn rows(&self, pick: impl Fn(&Id) -> bool) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::new());
        for (d, p) in self.0.iter().filter(|(d, _)| pick(d)) {
            p.write(d, &mut out);
        }
        out
    }
    /// This directory with more `rows`, encoded. They aren't verified, and name no device that
    /// it has.
    pub(super) fn with_rows(&self, rows: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let (rows, []) = rows.as_chunks::<ROW>() else {
            return Err(Error::Malformed);
        };
        if rows.is_empty() || self.0.len() + rows.len() > MAX_ENTRIES {
            return Err(Error::Verify);
        }
        let own = self.encode();
        let mut all = BTreeMap::new();
        for row in own.as_chunks::<ROW>().0.iter().chain(rows) {
            let d: Id = Reader::new(row).array()?;
            if all.insert(d, row).is_some() {
                return Err(Error::Verify);
            }
        }
        let mut out = Zeroizing::new(Vec::with_capacity(all.len() * ROW));
        for row in all.values() {
            out.extend(row.as_slice());
        }
        Ok(out)
    }
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }
    pub fn own(local: &Local, signer: &DeviceSigner) -> Result<Self> {
        let mut dir = Self::default();
        let sig =
            local
                .identity
                .sign(&statement(&local.account, &local.device, signer.public()))?;
        dir.insert(
            local.device,
            &local.identity.public(),
            Pin {
                account: local.account,
                key: signer.public().try_into().map_err(|_| Error::Verify)?,
                proof: sig,
            },
        )?;
        Ok(dir)
    }
    fn insert(&mut self, d: Id, identity: &[u8; 32], pin: Pin) -> Result<()> {
        if self.0.len() >= MAX_ENTRIES
            || self.0.contains_key(&d)
            || !songbird_keys::ed25519_public_key_ok(&pin.key)
            || !songbird_keys::xeddsa::verify(
                identity,
                &statement(&pin.account, &d, &pin.key),
                &pin.proof,
            )
        {
            return Err(Error::Verify);
        }
        self.0.insert(d, pin);
        Ok(())
    }
    /// Pass a validated package and its identity from the account-signed device list.
    pub fn add(&mut self, account: &Id, identity: &[u8; 32], kp: &KeyPackage) -> Result<()> {
        if kp.ciphersuite() != GROUP_CIPHERSUITE {
            return Err(Error::Verify);
        }
        let d = device(kp.leaf_node().credential())?;
        let key = kp
            .leaf_node()
            .signature_key()
            .as_slice()
            .try_into()
            .map_err(|_| Error::Verify)?;
        let proof = kp
            .extensions()
            .unknown(BINDING)
            .ok_or(Error::Verify)?
            .0
            .as_slice()
            .try_into()
            .map_err(|_| Error::Verify)?;
        self.insert(
            d,
            identity,
            Pin {
                account: *account,
                key,
                proof,
            },
        )
    }
    #[must_use]
    pub fn resolve(&self, d: &Id, key: &[u8]) -> Option<AccountId> {
        let pin = self.0.get(d)?;
        (key == pin.key).then_some(AccountId::from_bytes(pin.account))
    }
    #[must_use]
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        self.rows(|_| true)
    }
    /// No network discovery from untrusted bytes. The identity lookup must
    /// return only keys from already verified device lists or the local device.
    pub fn decode(data: &[u8], lookup: impl Fn(&Id, &Id) -> Option<[u8; 32]>) -> Result<Self> {
        if data.is_empty() || data.len() > MAX_ENTRIES * ROW || !data.len().is_multiple_of(ROW) {
            return Err(Error::Malformed);
        }
        let mut dir = Self::default();
        for row in data.as_chunks::<ROW>().0 {
            let mut r = Reader::new(row);
            let d = r.array()?;
            if dir.0.last_key_value().is_some_and(|(prev, _)| *prev >= d) {
                return Err(Error::Verify);
            }
            let account = r.array()?;
            let identity = lookup(&account, &d).ok_or(Error::Verify)?;
            dir.insert(
                d,
                &identity,
                Pin {
                    account,
                    key: r.array()?,
                    proof: r.array()?,
                },
            )?;
        }
        Ok(dir)
    }
}

impl Directory {
    pub(super) fn retain_group(&mut self, group: &openmls::prelude::MlsGroup) -> Result<()> {
        let devices = group
            .members()
            .map(|m| device(&m.credential))
            .collect::<Result<std::collections::BTreeSet<_>>>()?;
        self.0.retain(|d, _| devices.contains(d));
        if self.len() != devices.len() {
            return Err(Error::Verify);
        }
        Ok(())
    }
}

impl Directory {
    /// Local inspection only. Validate every available binding, including
    /// the authenticated sender and recipient, before offering any lookups.
    pub(super) fn missing(
        body: &[u8],
        local: &Local,
        sender: (Id, Id),
        store: &crate::store::Store,
    ) -> Result<Vec<Id>> {
        if body.is_empty() || body.len() > MAX_ENTRIES * ROW || !body.len().is_multiple_of(ROW) {
            return Err(Error::Malformed);
        }
        let mut known = Self::default();
        let mut missing = std::collections::BTreeSet::new();
        let mut previous = None;
        for row in body.as_chunks::<ROW>().0 {
            let mut r = Reader::new(row);
            let d: Id = r.array()?;
            let account: Id = r.array()?;
            if previous >= Some(d) || d == [0; 16] || account == [0; 16] {
                return Err(Error::Verify);
            }
            previous = Some(d);
            let key = r.array()?;
            let proof = r.array()?;
            let identity = if d == local.device {
                (account == local.account).then(|| local.identity.public())
            } else {
                store
                    .devices(&account)?
                    .into_iter()
                    .find(|(id, _)| *id == d)
                    .map(|(_, k)| k)
            };
            if let Some(identity) = identity {
                known.insert(
                    d,
                    &identity,
                    Pin {
                        account,
                        key,
                        proof,
                    },
                )?;
            } else {
                if account == local.account
                    || store.is_blocked(&account)?
                    || !songbird_keys::ed25519_public_key_ok(&key)
                {
                    return Err(Error::Verify);
                }
                missing.insert(account);
            }
        }
        if !known.addresses().any(|a| a == sender) || !known.0.contains_key(&local.device) {
            return Err(Error::Verify);
        }
        Ok(missing.into_iter().take(8).collect())
    }
}
