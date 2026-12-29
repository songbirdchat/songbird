//! Initial and later admission. A reserved, authenticated session carries
//! the Welcome, the signed directory and exactly this recipient's grant.
use super::{
    AccountId, Advance, Capabilities, Checkpoint, Decrypted, DeviceSigner, Error, Exclusions,
    Local, Reader, Result, Roster, Zeroizing, device, directory::Directory,
};
use crate::{
    crypto::{put_bytes32, sha256},
    messenger::hex,
    mls::DeviceProvider,
    store::Store,
};
use openmls::prelude::{
    KeyPackageBundle, MlsGroupJoinConfig, MlsMessageBodyIn, MlsMessageIn, OpenMlsProvider as _,
    PURE_CIPHERTEXT_WIRE_FORMAT_POLICY, StagedWelcome, tls_codec::Deserialize as _,
};
use openmls_traits::storage::StorageProvider as _;
use songbird_groups::roles::{MAX_ENTRIES, Policy, Roles};
use songbird_proto::private_group::MAX_ENTRY;
type Id = [u8; 16];
const PREFIX: &[u8] = b"PG1I";
const TITLE: usize = 1024;
pub(super) fn name(g: Id) -> String {
    format!("pg1-directory-{}", hex(&g))
}
pub fn load(
    store: &Store,
    g: Id,
    lookup: impl Fn(&Id, &Id) -> Option<[u8; 32]>,
) -> Result<Directory> {
    Directory::decode(&store.secret(&name(g))?.ok_or(Error::Storage)?, lookup)
}
pub(super) fn save(store: &Store, g: Id, dir: &Directory, title: &str) -> Result<()> {
    store.put_secret(&name(g), &dir.encode())?;
    store.put_secret(&format!("group_title.{}", hex(&g)), title.as_bytes())
}

pub(crate) const ANNOUNCEMENT: Policy = Policy {
    flags: songbird_groups::roles::FLAG_SPACE,
    send: songbird_groups::roles::Role::Admin,
    edit_info: songbird_groups::roles::Role::Admin,
    ..Policy::GROUP
};

fn initial_roles(roles: &Roles, owner: AccountId) -> bool {
    *roles == Roles::new(owner, Policy::GROUP) || *roles == Roles::new(owner, ANNOUNCEMENT)
}

/// Pass the result through `Invitation::prepare`, then the recipient's sealed session.
pub fn packet(
    active: &Advance,
    store: &Store,
    local: &Local,
    dir: &Directory,
    to: Id,
    welcome: &[u8],
    title: &str,
) -> Result<Zeroizing<Vec<u8>>> {
    let cp = &active.checkpoint;
    if (cp.epoch, cp.rev, cp.seq) != (1, 1, 1)
        || title.len() > TITLE
        || welcome.is_empty()
        || welcome.len() > MAX_ENTRY
        || to == local.device
    {
        return Err(Error::Verify);
    }
    let view = Roster::verify(&active.group, |d, k| dir.resolve(d, k))?;
    view.issuer(local)?;
    if view.leaves.len() != dir.len()
        || !initial_roles(&view.roles, AccountId::from_bytes(local.account))
    {
        return Err(Error::Verify);
    }
    let keys = view.load_grant(local, cp.public, store)?;
    let mut out = Zeroizing::new(PREFIX.to_vec());
    out.extend(cp.group);
    out.extend(to);
    out.extend(cp.public.as_flattened());
    put_bytes32(&mut out, title.as_bytes())?;
    put_bytes32(&mut out, &dir.encode())?;
    put_bytes32(&mut out, welcome)?;
    out.extend_from_slice(&keys.encode(&view.grant(to, cp.public)?)?);
    if out.len() > MAX_ENTRY {
        return Err(Error::Malformed);
    }
    Ok(out)
}

/// A later Add carries the exact winning slot and the current group grants.
pub(super) fn later(
    active: &Advance,
    keys: (&Capabilities, Option<&super::admission::Offer>),
    local: &Local,
    dir: &Directory,
    to: Id,
    welcome: &[u8],
    title: &str,
) -> Result<Zeroizing<Vec<u8>>> {
    let cp = &active.checkpoint;
    let view = Roster::verify(&active.group, |d, k| dir.resolve(d, k))?;
    view.issuer(local)?;
    let mut out = Zeroizing::new(b"PG1J".to_vec());
    out.extend(cp.group);
    out.extend(to);
    out.extend(cp.epoch.to_be_bytes());
    out.extend(cp.rev.to_be_bytes());
    out.extend(cp.seq.to_be_bytes());
    out.extend(cp.public.as_flattened());
    put_bytes32(&mut out, title.as_bytes())?;
    put_bytes32(&mut out, &dir.encode())?;
    put_bytes32(&mut out, welcome)?;
    out.extend_from_slice(&super::admission::wrap(
        keys.0,
        &view.grant(to, cp.public)?,
        keys.1,
    )?);
    Ok(out)
}

/// Only the matching private KeyPackage goes into the new provider. Leave
/// the live pool intact until authentication and durable storage succeed.
pub fn accept(
    store: &Store,
    pool: &mut DeviceProvider,
    local: &Local,
    signer: &DeviceSigner,
    message: &Decrypted,
    lookup: impl Fn(&Id, &Id) -> Option<[u8; 32]>,
) -> Result<Id> {
    accept_with(
        store,
        pool,
        local,
        signer,
        message,
        lookup,
        |_, _| Ok(()),
        |_| Ok(()),
    )
}

struct Header<'a> {
    later: bool,
    g: Id,
    epoch: u64,
    rev: u64,
    seq: u64,
    public: super::Public,
    title: &'a str,
    /// The state this device last verified, when it missed entries since.
    replaces: Option<Checkpoint>,
}
fn verify_readmission(floor: &[u8], counters: [u64; 3]) -> Result<()> {
    let mut r = Reader::new(floor);
    for value in counters {
        if value <= r.u64()? {
            return Err(Error::Verify);
        }
    }
    if !r.rest().is_empty() {
        return Err(Error::Malformed);
    }
    Ok(())
}

#[test]
fn readmission_requires_fresh_epoch_revision_and_sequence() {
    let floor = [3_u64, 5, 10]
        .into_iter()
        .flat_map(u64::to_be_bytes)
        .collect::<Vec<_>>();
    for old in [[1, 1, 1], [3, 6, 11], [4, 5, 11], [4, 6, 10]] {
        assert!(verify_readmission(&floor, old).is_err());
    }
    assert!(verify_readmission(&[1], [4, 6, 11]).is_err());
    assert!(verify_readmission(&floor, [4, 6, 11]).is_ok());
}

fn header<'a>(r: &mut Reader<'a>, store: &Store, local: &Local) -> Result<Header<'a>> {
    let prefix = r.take(PREFIX.len())?;
    let later = prefix == b"PG1J";
    if !later && prefix != PREFIX {
        return Err(Error::Malformed);
    }
    let g = r.array()?;
    if g == [0; 16]
        || r.array()? != local.device
        || store.secret(&super::bootstrap::name(g))?.is_some()
    {
        return Err(Error::Verify);
    }
    let (epoch, rev, seq) = if later {
        let v = (r.u64()?, r.u64()?, r.u64()?);
        // An owner-only Space or channel starts at zero. Check the
        // authenticated kind and initial roster after opening its first Add.
        if v.0 == 0 || v.1 < v.0 || v.2 < v.1 || i64::try_from(v.2).is_err() {
            return Err(Error::Verify);
        }
        v
    } else {
        (1, 1, 1)
    };
    let replaces = if store.secret(&Checkpoint::store_key(g))?.is_some() {
        let cp = Checkpoint::load(g, store)?.checkpoint;
        // Never an older one, nor the one this device joined with.
        if !later || epoch <= cp.epoch || rev <= cp.rev || seq <= cp.seq {
            return Err(Error::Verify);
        }
        // The group's log says whether this device was removed, or missed that it was. Until
        // then the invitation waits.
        if super::gap::found(store, g)? != Some(super::gap::Gap::Certain) {
            return Err(Error::KeysPending);
        }
        Some(cp)
    } else {
        None
    };
    if let Some(floor) = store.secret(&format!("pg1-left-{}", hex(&g)))? {
        verify_readmission(&floor, [epoch, rev, seq])?;
    }
    let mut public = [[0; 32]; 5];
    for key in &mut public {
        *key = r.array()?;
    }
    let title = std::str::from_utf8(r.bytes32(TITLE)?).map_err(|_| Error::Malformed)?;
    if title.trim().is_empty() || title.chars().count() > 100 {
        return Err(Error::Verify);
    }
    Ok(Header {
        later,
        g,
        epoch,
        rev,
        seq,
        public,
        title,
        replaces,
    })
}

/// The encoded directory in an invitation. Nothing is verified.
pub(super) fn directory_in(body: &[u8]) -> Option<&[u8]> {
    let mut r = Reader::new(body);
    let counters = match r.take(4).ok()? {
        b"PG1J" => 24,
        prefix if prefix == PREFIX => 0,
        _ => return None,
    };
    r.take(32 + counters + 160).ok()?;
    r.bytes32(TITLE).ok()?;
    r.bytes32(MAX_ENTRIES * 128).ok()
}

pub(super) fn preview<'a>(
    body: &'a [u8],
    store: &Store,
    local: &Local,
) -> Result<(Id, &'a str, &'a [u8])> {
    let mut r = Reader::new(body);
    let h = match header(&mut r, store, local) {
        // It waits for the group's log, not for a person's review.
        Err(Error::KeysPending) => return Err(Error::Verify),
        other => other?,
    };
    let dir = r.bytes32(MAX_ENTRIES * 128)?;
    if r.bytes32(MAX_ENTRY)?.is_empty() || r.rest().is_empty() {
        return Err(Error::Malformed);
    }
    Ok((h.g, h.title, dir))
}

/// `made` gets the group as the invitation has it, and the key that reads it, before anything
/// is stored: an invitation to a group that exists comes before the change that adds this device.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one check after another; the store, the keys and what each step may do"
)]
pub(crate) fn accept_with(
    store: &Store,
    pool: &mut DeviceProvider,
    local: &Local,
    signer: &DeviceSigner,
    message: &Decrypted,
    lookup: impl Fn(&Id, &Id) -> Option<[u8; 32]>,
    made: impl FnOnce(&Checkpoint, Zeroizing<Id>) -> Result<()>,
    persist: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<()>,
) -> Result<Id> {
    if message.plaintext.len() > MAX_ENTRY || message.device == local.device {
        return Err(Error::Verify);
    }
    let mut r = Reader::new(&message.plaintext);
    let Header {
        later,
        g,
        epoch,
        rev,
        seq,
        public,
        title,
        replaces,
    } = header(&mut r, store, local)?;
    let dir = Directory::decode(r.bytes32(MAX_ENTRIES * 128)?, lookup)?;
    if dir.resolve(&local.device, signer.public()) != Some(AccountId::from_bytes(local.account)) {
        return Err(Error::Verify);
    }
    let msg =
        MlsMessageIn::tls_deserialize_exact(r.bytes32(MAX_ENTRY)?).map_err(|_| Error::Malformed)?;
    let MlsMessageBodyIn::Welcome(w) = msg.extract() else {
        return Err(Error::Malformed);
    };
    if w.secrets().is_empty()
        || w.secrets().len() >= dir.len()
        || (epoch == 1 && w.secrets().len() + 1 != dir.len())
    {
        return Err(Error::Verify);
    }
    let (provider, id, backup) = isolate_package(pool, &w)?;
    let cfg = MlsGroupJoinConfig::builder()
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .use_ratchet_tree_extension(true)
        .build();
    let staged =
        StagedWelcome::new_from_welcome(&provider, &cfg, w, None).map_err(|_| Error::Verify)?;
    let sender = staged.welcome_sender().map_err(|_| Error::Verify)?;
    let owner = AccountId::from_bytes(message.account);
    if device(sender.credential())? != message.device
        || dir.resolve(&message.device, sender.signature_key().as_slice()) != Some(owner)
    {
        return Err(Error::Verify);
    }
    let group = staged.into_group(&provider).map_err(|_| Error::Verify)?;
    provider
        .storage()
        .delete_key_package(&id)
        .map_err(|_| Error::Storage)?;
    if group.group_id().as_slice() != g || group.epoch().as_u64() != epoch {
        return Err(Error::Verify);
    }
    let view = Roster::verify(&group, |d, k| dir.resolve(d, k))?;
    view.issuer(local)?;
    if view.leaves.len() != dir.len()
        || view.roles.role(&owner) < view.roles.policy.add
        || (later
            && epoch == 1
            && !(view.roles.policy.is_space() || view.roles.policy.is_channel()))
        || (epoch == 1
            && (view.exclusions != Exclusions::default()
                || !(initial_roles(&view.roles, owner)
                    || (later && view.roles == Roles::new(owner, Policy::CHANNEL)))))
    {
        return Err(Error::Verify);
    }
    let grant = view.grant(local.device, public)?;
    let (keys, offer) = super::admission::unpack(&grant, r.rest())?;
    let key = super::bootstrap::access(&provider, &group)?;
    let cp = Checkpoint {
        group: g,
        epoch,
        rev,
        seq,
        public,
        read_hash: sha256(&[key.as_slice()]),
    };
    if later {
        made(&cp, key)?;
    }
    let next = DeviceProvider::restore(&pool.snapshot()?)?;
    if !backup {
        next.storage()
            .delete_key_package(&id)
            .map_err(|_| Error::Storage)?;
    }
    let tx = store
        .db_ref()
        .unchecked_transaction()
        .map_err(|_| Error::Storage)?;
    if let Some(old) = &replaces {
        super::admin::retire(store, &tx, old, local.account)?;
    }
    cp.save(&provider, store)?;
    view.save_grant(local, &keys, store)?;
    super::admission::save(store, &grant, offer.as_ref())?;
    save(store, g, &dir, title)?;
    store.put_secret("mls_state", &next.snapshot()?)?;
    attach_chat(store, g, local, later, message.account)?;
    persist(&tx)?;
    tx.commit().map_err(|_| Error::Storage)?;
    *pool = next;
    Ok(g)
}

fn isolate_package(
    pool: &DeviceProvider,
    w: &openmls::prelude::Welcome,
) -> Result<(DeviceProvider, openmls::prelude::KeyPackageRef, bool)> {
    let provider = DeviceProvider::default();
    let mut matched = None;
    for secret in w.secrets() {
        let id = secret.new_member();
        if let Some(kp) = pool
            .storage()
            .key_package::<_, KeyPackageBundle>(&id)
            .map_err(|_| Error::Storage)?
        {
            if matched.is_some()
                || kp
                    .key_package()
                    .hash_ref(pool.crypto())
                    .map_err(|_| Error::Verify)?
                    != id
            {
                return Err(Error::Verify);
            }
            provider
                .storage()
                .write_key_package(&id, &kp)
                .map_err(|_| Error::Storage)?;
            matched = Some((id, kp.key_package().last_resort()));
        }
    }
    let (id, backup) = matched.ok_or(Error::Verify)?;
    Ok((provider, id, backup))
}

// Keep existing group history on verified readmission or a later Add
// from this account's other device. Never reclassify a direct chat.
fn attach_chat(store: &Store, g: Id, local: &Local, later: bool, sender: Id) -> Result<()> {
    let key = format!("s.pg1-left-{}", hex(&g));
    let removed = store
        .db_ref()
        .execute("DELETE FROM meta WHERE key=?1", [key])
        .map_err(|_| Error::Storage)?
        != 0;
    if removed && !later {
        return Err(Error::Verify);
    }
    if !removed && (!later || sender != local.account) {
        return insert_chat(store, g, local);
    }
    if g == local.account || store.account_key(&g)?.is_some() {
        return Err(Error::Verify);
    }
    let n = store
        .db_ref()
        .execute(
            "INSERT INTO chats(id,is_group,last_ms,preview,unread) VALUES (?1,1,0,'',0)
         ON CONFLICT(id) DO UPDATE SET is_group=1 WHERE chats.is_group=1",
            [&g[..]],
        )
        .map_err(|_| Error::Storage)?;
    if n != 1 {
        return Err(Error::Verify);
    }
    Ok(())
}

pub(super) fn insert_chat(store: &Store, g: Id, local: &Local) -> Result<()> {
    if g==local.account || store.account_key(&g)?.is_some() || store.db_ref().execute(
        "INSERT INTO chats(id,is_group,last_ms,preview,unread) VALUES (?1,1,0,'',0) ON CONFLICT(id) DO NOTHING",
        [&g[..]]).map_err(|_|Error::Storage)?!=1 {
        return Err(Error::Verify);
    }
    Ok(())
}
