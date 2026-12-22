//! Fresh groups. Save the exact first Add before either network write.
//! Only the original signed slot releases its Welcome.
use super::{
    AccountId, Capabilities, Checkpoint, Class, DeviceSigner, Error, Local, Reader, Result, Roster,
    Zeroizing,
    delivery::Transport,
    transport::{Exchange, Log},
};
use crate::{
    crypto::{put_bytes32, sha256},
    mls::DeviceProvider,
    store::Store,
};
use openmls::prelude::{
    BasicCredential, CredentialWithKey, GroupId, KeyPackage, MlsGroup, OpenMlsProvider as _,
    tls_codec::Serialize as _,
};
use rusqlite::params;
use songbird_groups::roles::{Policy, Roles};
use songbird_proto::private_group::{ADD_RECORD, MAX_ENTRY, VERSION, rpc, statement};
type Id = [u8; 16];

pub(super) fn name(g: Id) -> String {
    format!("pg1-start-{:032x}", u128::from_be_bytes(g))
}
pub(super) fn access(p: &DeviceProvider, group: &MlsGroup) -> Result<Zeroizing<Id>> {
    let key = Zeroizing::new(
        group
            .export_secret(
                p.crypto(),
                "songbird private group read v1",
                group.group_id().as_slice(),
                16,
            )
            .map_err(|_| Error::Verify)?,
    );
    Ok(Zeroizing::new(
        key.as_slice().try_into().map_err(|_| Error::Verify)?,
    ))
}
pub struct Start {
    group: Id,
    material: Zeroizing<Vec<u8>>,
    confirmed: bool,
}
impl std::fmt::Debug for Start {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Start(..)")
    }
}
impl Start {
    /// Resolve against independently verified device and MLS keys, including our own.
    pub fn prepare(
        store: &Store,
        g: Id,
        local: &Local,
        signer: &DeviceSigner,
        packages: &[KeyPackage],
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
    ) -> Result<()> {
        Self::prepare_with(store, g, local, signer, packages, resolve, Policy::GROUP)
    }

    pub(super) fn prepare_with(
        store: &Store,
        g: Id,
        local: &Local,
        signer: &DeviceSigner,
        packages: &[KeyPackage],
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
        policy: Policy,
    ) -> Result<()> {
        if g == [0; 16]
            || (!policy.is_space() && packages.is_empty() != policy.is_channel())
            || packages.len() >= 1024
            || store.secret(&name(g))?.is_some()
            || store.secret(&Checkpoint::store_key(g))?.is_some()
        {
            return Err(Error::Verify);
        }
        let owner = AccountId::from_bytes(local.account);
        let provider = DeviceProvider::default();
        let credential = CredentialWithKey {
            credential: BasicCredential::new(local.device.to_vec()).into(),
            signature_key: signer.public().into(),
        };
        let mut group = MlsGroup::new_with_group_id(
            &provider,
            signer,
            &super::config(&Roles::new(owner, policy))?,
            GroupId::from_slice(&g),
            credential,
        )
        .map_err(|_| Error::Verify)?;
        let keys = Capabilities::generate()?;
        let initial = access(&provider, &group)?;
        let (commit, welcome) = if packages.is_empty() {
            // A channel or Space can start with just its owner. Its first invitee
            // uses the ordinary authenticated Add path.
            (Vec::new(), Vec::new())
        } else {
            group.set_aad(vec![VERSION, Class::Add.code()]);
            let (commit, welcome, _) = group
                .add_members(&provider, signer, packages)
                .map_err(|_| Error::Verify)?;
            let commit = commit
                .tls_serialize_detached()
                .map_err(|_| Error::Malformed)?;
            let welcome = welcome
                .tls_serialize_detached()
                .map_err(|_| Error::Malformed)?;
            if commit.len() > MAX_ENTRY || welcome.len() > MAX_ENTRY {
                return Err(Error::Malformed);
            }
            group
                .merge_pending_commit(&provider)
                .map_err(|_| Error::Verify)?;
            (commit, welcome)
        };
        let view = Roster::verify(&group, resolve)?;
        view.issuer(local)?;
        if group.members().count() != packages.len() + 1 {
            return Err(Error::Verify);
        }
        let read_hash = sha256(&[access(&provider, &group)?.as_slice()]);
        let cp = Checkpoint {
            group: g,
            epoch: group.epoch().as_u64(),
            rev: group.epoch().as_u64(),
            seq: group.epoch().as_u64(),
            read_hash,
            public: keys.public(),
        };
        let mut material = Zeroizing::new(initial.to_vec());
        put_bytes32(&mut material, &commit)?;
        put_bytes32(&mut material, &welcome)?;
        put_bytes32(
            &mut material,
            &keys.encode(&view.grant(local.device, cp.public)?)?,
        )?;
        material.extend_from_slice(&cp.encode(&provider)?);
        store
            .db_ref()
            .execute(
                "INSERT INTO meta(key,value) VALUES (?1,?2)",
                params![format!("s.{}", name(g)), material.as_slice()],
            )
            .map_err(|_| Error::Storage)?;
        Ok(())
    }

    pub fn load(store: &Store, group: Id) -> Result<Self> {
        Ok(Self {
            group,
            material: store.secret(&name(group))?.ok_or(Error::Storage)?,
            confirmed: false,
        })
    }

    pub async fn publish(
        &mut self,
        net: &Log<'_, impl Exchange>,
        local: &Local,
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
    ) -> Result<Zeroizing<Vec<u8>>> {
        let mut r = Reader::new(&self.material);
        let initial = Zeroizing::new(r.array::<16>()?);
        let commit = r.bytes32(MAX_ENTRY)?;
        let welcome = r.bytes32(MAX_ENTRY)?;
        let packet = r.bytes32(1024)?;
        let state = Checkpoint::decode(self.group, r.rest())?;
        let cp = &state.checkpoint;
        let view = Roster::verify(&state.group, resolve)?;
        view.issuer(local)?;
        let keys = Capabilities::decode(&view.grant(local.device, cp.public)?, packet)?;
        if cp.epoch == 0 {
            if (!view.roles.policy.is_channel() && !view.roles.policy.is_space())
                || !commit.is_empty()
                || !welcome.is_empty()
            {
                return Err(Error::Verify);
            }
            let request = || rpc::encode(rpc::HEAD, self.group, &[initial.as_slice()]);
            if net.request(request()).await?.is_none() {
                net.create(self.group, cp.read_hash, &keys).await?;
            }
            let bytes = net.request(request()).await?.ok_or(Error::Network)?;
            let mut h = Reader::new(&bytes);
            if h.u64()? != 0 || h.u64()? != 0 {
                return Err(Error::Verify);
            }
            h.take(32)?;
            if h.array()? != cp.read_hash || h.rest() != cp.public.as_flattened() {
                return Err(Error::Verify);
            }
            self.confirmed = true;
            return Ok(Zeroizing::new(Vec::new()));
        }
        let mut input = statement(&self.group, 0, 0, 1, Class::Add, commit);
        input.extend(cp.read_hash);
        input.extend(cp.public.as_flattened());
        let sig = keys.sign(Class::Add, &input)?;
        let zero = 0_u64.to_be_bytes();
        let expected = sha256(&[ADD_RECORD, &zero, &cp.read_hash, &sig, commit]);
        if net.record(self.group, 0, 1, &initial).await?.is_none() {
            if net
                .request(rpc::encode(rpc::HEAD, self.group, &[initial.as_slice()]))
                .await?
                .is_none()
            {
                net.create(self.group, sha256(&[initial.as_slice()]), &keys)
                    .await?;
            }
            net.write(rpc::encode(
                rpc::ADD,
                self.group,
                &[
                    &zero,
                    &zero,
                    &zero,
                    &sig,
                    &cp.read_hash,
                    cp.public.as_flattened(),
                    commit,
                ],
            ))
            .await?;
        }
        let stored = net
            .record(self.group, 0, 1, &initial)
            .await?
            .ok_or(Error::Network)?;
        if sha256(&[&stored]) != expected {
            return Err(Error::Verify);
        }
        let key = access(&state.provider, &state.group)?;
        let head = net
            .request(rpc::encode(rpc::HEAD, self.group, &[key.as_slice()]))
            .await?
            .ok_or(Error::Verify)?;
        let mut h = Reader::new(&head);
        if h.u64()? != 1 || h.u64()? != 1 {
            return Err(Error::Verify);
        }
        h.take(32)?;
        if h.array()? != cp.read_hash || h.rest() != cp.public.as_flattened() {
            return Err(Error::Verify);
        }
        self.confirmed = true;
        Ok(Zeroizing::new(welcome.to_vec()))
    }

    /// Finalize after staging per-recipient encrypted invitations. A failure
    /// leaves the original material available for exactly the same retry.
    pub fn activate(
        self,
        store: &Store,
        local: &Local,
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
    ) -> Result<()> {
        self.activate_with(store, local, resolve, || Ok(()))
    }

    pub(super) fn activate_with(
        self,
        store: &Store,
        local: &Local,
        resolve: impl Fn(&Id, &[u8]) -> Option<AccountId>,
        stage: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if !self.confirmed {
            return Err(Error::Verify);
        }
        let mut r = Reader::new(&self.material);
        r.take(16)?;
        r.bytes32(MAX_ENTRY)?;
        r.bytes32(MAX_ENTRY)?;
        let grant = r.bytes32(1024)?;
        let active = Checkpoint::decode(self.group, r.rest())?;
        let view = Roster::verify(&active.group, resolve)?;
        view.issuer(local)?;
        let keys =
            Capabilities::decode(&view.grant(local.device, active.checkpoint.public)?, grant)?;
        let tx = store
            .db_ref()
            .unchecked_transaction()
            .map_err(|_| Error::Storage)?;
        if tx
            .execute(
                "DELETE FROM meta WHERE key=?1 AND value=?2",
                params![format!("s.{}", name(self.group)), self.material.as_slice()],
            )
            .map_err(|_| Error::Storage)?
            != 1
            || store.secret(&Checkpoint::store_key(self.group))?.is_some()
        {
            return Err(Error::Verify);
        }
        active.checkpoint.save(&active.provider, store)?;
        view.save_grant(local, &keys, store)?;
        super::enroll::insert_chat(store, self.group, local)?;
        stage()?;
        tx.commit().map_err(|_| Error::Storage)
    }
}
