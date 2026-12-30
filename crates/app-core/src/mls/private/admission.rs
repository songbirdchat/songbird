//! Anonymous link admission. Keep link material and applicant previews
//! inside the encrypted device store. A directory lookup is a separate
//! user action from approving the resulting MLS Add.
use super::{
    AccountId, Advance, Capabilities, Error, Grant, Reader, Result, Role, Roster, Zeroizing,
    admin::Change, bootstrap::access, directory::Directory, joins, transport::Log,
};
use crate::{
    crypto::{random, sha256},
    messenger::{Messenger, Net, hex, now_ms},
    store::Store,
};
use openmls::prelude::{
    KeyPackage, KeyPackageIn, OpenMlsProvider as _, ProtocolVersion, tls_codec::Deserialize as _,
};
use songbird_proto::{group_link::GroupLink, private_group::rpc};

type Id = [u8; 16];
/// The length of an encoded [`Offer`].
pub(super) const OFFER: usize = 4 + 16 + 32 + 1 + 8 + 4;
const YEAR: u64 = 365 * 86400;
fn now() -> u64 {
    now_ms() / 1000
}
fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

#[derive(Clone)]
pub(crate) struct Offer {
    pub link: GroupLink,
    pub approval: bool,
    pub(super) expires: u64,
    max: u32,
}
impl Drop for Offer {
    fn drop(&mut self) {
        use zeroize::Zeroize as _;
        self.link.secret.zeroize();
    }
}
impl Offer {
    pub(super) fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut b = Zeroizing::new(b"PG1L".to_vec());
        b.extend(self.link.handle);
        b.extend(self.link.secret);
        b.push(u8::from(self.approval));
        b.extend(self.expires.to_be_bytes());
        b.extend(self.max.to_be_bytes());
        b
    }
    fn parse(r: &mut Reader<'_>) -> Result<Self> {
        if r.take(4)? != b"PG1L" {
            return Err(Error::Malformed);
        }
        let link = GroupLink {
            handle: r.array()?,
            secret: r.array()?,
        };
        let approval = match r.u8()? {
            0 => false,
            1 => true,
            _ => return Err(Error::Malformed),
        };
        let expires = r.u64()?;
        let max = r.u32()?;
        if max == 0 || expires > now().saturating_add(YEAR + 86400) {
            return Err(Error::Malformed);
        }
        Ok(Self {
            link,
            approval,
            expires,
            max,
        })
    }
    pub(super) fn load(store: &Store, g: Id) -> Result<Option<Self>> {
        let Some(data) = store.secret(&format!("pg1-link-{}", hex(&g)))? else {
            return Ok(None);
        };
        let mut r = Reader::new(&data);
        let offer = Self::parse(&mut r)?;
        r.finish()?;
        Ok(Some(offer))
    }
    /// A link that `grant` may have.
    pub(super) fn decode(data: &[u8], grant: &Grant<'_>) -> Result<Self> {
        let mut r = Reader::new(data);
        let offer = Self::parse(&mut r)?;
        r.finish()?;
        if !offer.eligible(grant)? {
            return Err(Error::Verify);
        }
        Ok(offer)
    }
    pub(super) fn eligible(&self, grant: &Grant<'_>) -> Result<bool> {
        let role = grant.roles.role(&grant.account);
        Ok(grant.roles.links.get(&self.link.handle)
            == Some(&joins::proof(&self.link, self.approval)?)
            && (role >= Role::Admin || (!self.approval && role >= grant.roles.policy.add)))
    }
    pub(super) fn registration(&self, g: Id, rev: u64, keys: &Capabilities) -> Result<Vec<u8>> {
        let hash = sha256(&[joins::auth(&self.link)?.as_ref()]);
        let fields = [
            self.link.handle.as_slice(),
            &hash,
            &self.expires.to_be_bytes(),
            &self.max.to_be_bytes(),
            &[u8::from(self.approval)],
        ]
        .concat();
        let rev = rev.to_be_bytes();
        let sig =
            keys.countersign(&[b"pg1 register link\0".as_slice(), &g, &rev, &fields].concat())?;
        Ok(rpc::encode(rpc::LINK, g, &[&rev, &fields, &sig]))
    }
}

pub(super) fn wrap(
    keys: &Capabilities,
    grant: &Grant<'_>,
    offer: Option<&Offer>,
) -> Result<Zeroizing<Vec<u8>>> {
    let b = keys.encode(grant)?;
    if let Some(o) = offer
        && o.eligible(grant)?
    {
        let mut out = o.encode();
        out.extend_from_slice(&b);
        return Ok(out);
    }
    Ok(b)
}
pub(super) fn unpack(grant: &Grant<'_>, data: &[u8]) -> Result<(Capabilities, Option<Offer>)> {
    let offer = if data.starts_with(b"PG1L") {
        Some(Offer::decode(
            data.get(..OFFER).ok_or(Error::Malformed)?,
            grant,
        )?)
    } else {
        None
    };
    let rest = data.get(if offer.is_some() { OFFER } else { 0 }..);
    Ok((
        Capabilities::decode(grant, rest.ok_or(Error::Malformed)?)?,
        offer,
    ))
}

pub(super) fn save(store: &Store, grant: &Grant<'_>, offer: Option<&Offer>) -> Result<()> {
    let g = grant.group;
    for name in [
        "pg1-link-",
        "group_link.",
        "group_link_opts.",
        "pg1-applicants-",
        "pg1-shown-",
    ] {
        db(store.db_ref().execute(
            "DELETE FROM meta WHERE key=?1",
            [format!("s.{name}{}", hex(&g))],
        ))?;
    }
    if let Some(o) = offer {
        store.put_secret(&format!("pg1-link-{}", hex(&g)), &o.encode())?;
        if grant.roles.may_manage_links(&grant.account)
            && grant.roles.role(&grant.account) >= Role::Admin
        {
            store.put_secret(
                &format!("group_link.{}", hex(&g)),
                o.link.to_link().as_bytes(),
            )?;
            let mut opts = o.expires.saturating_mul(1000).to_be_bytes().to_vec();
            opts.extend(o.max.to_be_bytes());
            opts.push(u8::from(o.approval));
            store.put_secret(&format!("group_link_opts.{}", hex(&g)), &opts)?;
        }
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct Applicant {
    pub account: Id,
    pub device: Id,
    pub digest: [u8; 32],
    pub expires: u64,
    pub wire: Vec<u8>,
}
pub(super) fn decision(g: Id, rev: u64, offer: &Offer, a: &Applicant, change: &[u8]) -> Vec<u8> {
    [
        b"pg1 decide request\0".as_slice(),
        &g,
        &rev.to_be_bytes(),
        &offer.link.handle,
        &a.digest,
        &sha256(&[change]),
    ]
    .concat()
}
pub(super) fn admission(
    g: Id,
    rev: u64,
    keys: &Capabilities,
    o: &Offer,
    a: &Applicant,
    input: &[u8],
) -> Result<Vec<u8>> {
    let msg = decision(g, rev, o, a, input);
    let mut b = o.link.handle.to_vec();
    b.extend(a.digest);
    b.push(u8::from(o.approval));
    if o.approval {
        b.extend(keys.countersign(&msg)?);
    }
    b.extend(keys.sign(super::Class::Add, &msg)?);
    Ok(b)
}

impl<N: Net> Messenger<N> {
    pub(crate) async fn private_link(
        &mut self,
        g: Id,
        approval: bool,
        ttl: u64,
        max: u32,
    ) -> Result<String> {
        if ttl > YEAR {
            return Err(Error::Malformed);
        }
        let offer = Offer {
            link: GroupLink {
                handle: *random()?,
                secret: *random()?,
            },
            approval,
            expires: now() + if ttl == 0 { YEAR } else { ttl },
            max: if max == 0 { u32::MAX } else { max },
        };
        self.change_private(g, Change::Link(Some(&offer))).await?;
        Ok(offer.link.to_link())
    }

    pub(crate) async fn private_join(&mut self, link: &GroupLink) -> Result<()> {
        let bytes = self.key_package(false)?;
        let kp = KeyPackageIn::tls_deserialize_exact(&bytes)
            .map_err(|_| Error::Malformed)?
            .validate(self.mls.crypto(), ProtocolVersion::Mls10)
            .map_err(|_| Error::Verify)?;
        let req = joins::seal_request(
            link,
            self.local.account,
            &kp,
            &self.mls_signer,
            now() + 7 * 86400,
        )?;
        self.save_mls()?;
        Log(&self.net)
            .write(rpc::encode(
                rpc::JOIN,
                link.handle,
                &[joins::auth(link)?.as_ref(), &req],
            ))
            .await
    }
}

/// The Add for one applicant and their other devices, on the copy in `state`.
pub(super) fn stage_packages(
    state: &mut Advance,
    signer: &super::DeviceSigner,
    dir: &Directory,
    o: &Offer,
    a: &Applicant,
    companions: &[KeyPackage],
) -> Result<joins::StagedJoin> {
    let staged = joins::stage_next(
        &mut state.group,
        &state.provider,
        signer,
        &o.link,
        &[&a.wire],
        now(),
        o.approval.then_some(a.digest),
        companions,
        |d, k| dir.resolve(d, k),
    )?
    .ok_or(Error::Verify)?;
    if staged.request != a.digest
        || staged.account.as_bytes() != &a.account
        || staged.device != a.device
    {
        return Err(Error::Verify);
    }
    Ok(staged)
}

impl<N: Net> Messenger<N> {
    fn applicant_key(&self, account: Id, device: Id) -> Result<Option<[u8; 32]>> {
        Ok(self
            .store
            .devices(&account)?
            .into_iter()
            .find(|(d, _)| *d == device)
            .map(|(_, k)| k))
    }

    pub(super) async fn stage_applicant(
        &mut self,
        state: &mut Advance,
        dir: &mut Directory,
        o: &Offer,
        a: &Applicant,
    ) -> Result<(joins::StagedJoin, Vec<KeyPackage>)> {
        if self.store.is_blocked(&a.account)? || self.store.profile_key(&a.account)?.is_none() {
            return Err(Error::KeysPending);
        }
        let (account, _, kp) = joins::inspect(&state.provider, &o.link, &a.wire, now())?;
        if a.account != account || o.expires <= now() || dir.addresses().any(|(b, _)| b == account)
        {
            return Err(Error::Verify);
        }
        // Preserve the exact signed package chosen in the request. Fetch only
        // after consent and use the fresh signed device list for every binding.
        let listed = self.devices_of(&account, true).await?;
        let identity = |d: &Id| {
            listed
                .iter()
                .find(|(id, _)| id == d)
                .map(|(_, key)| key)
                .ok_or(Error::Verify)
        };
        dir.add(&account, identity(&a.device)?, &kp)?;
        let mut companions = Vec::new();
        if listed.len() > 1 {
            for other in self.key_packages_of(&account).await? {
                let d = super::device(other.leaf_node().credential())?;
                if d != a.device {
                    dir.add(&account, identity(&d)?, &other)?;
                    companions.push(other);
                }
            }
        }
        let staged = stage_packages(state, &self.mls_signer, dir, o, a, &companions)?;
        Ok((staged, companions))
    }

    async fn applicants(&self, g: Id, offer: &Offer) -> Result<Vec<Applicant>> {
        let state = super::Checkpoint::load(g, &self.store)?;
        let dir = self.private_directory(g)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let cp = &state.checkpoint;
        let me = AccountId::from_bytes(self.local.account);
        if !offer.eligible(&view.grant(self.local.device, cp.public)?)?
            || view.roles.role(&me) < view.roles.policy.add
            || offer.expires <= now()
            || (!offer.approval && view.roles.policy.flags & crate::mls::FLAG_APPROVAL != 0)
        {
            return Ok(vec![]);
        }
        let keys = view.load_grant(&self.local, cp.public, &self.store)?;
        let key = access(&state.provider, &state.group)?;
        let rev = cp.rev.to_be_bytes();
        let sig = keys.sign(
            super::Class::Add,
            &[b"pg1 read requests\0".as_slice(), &g, &rev, &cp.read_hash].concat(),
        )?;
        let body = Log(&self.net)
            .request(rpc::encode(rpc::REQUESTS, g, &[&rev, key.as_slice(), &sig]))
            .await?
            .ok_or(Error::Verify)?;
        let mut r = Reader::new(&body);
        let mut pending = Vec::new();
        let mut cache = Zeroizing::new(now().to_be_bytes().to_vec());
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..256 {
            if r.finish().is_ok() {
                break;
            }
            let n = usize::from(r.u16()?);
            let wire = r.take(n)?;
            let Ok((account, expires, kp)) =
                joins::inspect(&state.provider, &offer.link, wire, now())
            else {
                continue;
            };
            let device = super::device(kp.leaf_node().credential())?;
            if self.store.is_blocked(&account)?
                || dir.addresses().any(|(a, d)| a == account || d == device)
                || view.exclusions.denies(
                    &g,
                    &offer.link.handle,
                    &device,
                    &AccountId::from_bytes(account),
                )
            {
                continue;
            }
            let digest = sha256(&[wire]);
            if let Some(key) = self.applicant_key(account, device)? {
                // Check the account-signed list binding before offering an
                // applicant to the admin, even for an automatic link.
                if Directory::default().add(&account, &key, &kp).is_ok() && seen.insert(account) {
                    pending.push(Applicant {
                        account,
                        device,
                        digest,
                        expires,
                        wire: wire.to_vec(),
                    });
                }
            } else {
                cache.extend(account);
                cache.extend(device);
                cache.extend(digest);
                cache.extend(expires.min(offer.expires).to_be_bytes());
            }
        }
        r.finish()?;
        self.store
            .put_secret(&format!("pg1-applicants-{}", hex(&g)), &cache)?;
        Ok(pending)
    }

    pub(super) async fn poll_applicants(&mut self, g: Id) -> Result<bool> {
        let Some(o) = Offer::load(&self.store, g)? else {
            return Ok(false);
        };
        if o.expires <= now() {
            return Ok(false);
        }
        if let Some(cache) = self.store.secret(&format!("pg1-applicants-{}", hex(&g)))? {
            let at = Reader::new(&cache).u64()?;
            if now().checked_sub(at).is_some_and(|age| age < 15) {
                return Ok(false);
            }
        }
        let list = self.applicants(g, &o).await?;
        if !o.approval {
            for a in list {
                if self.store.profile_key(&a.account)?.is_some() {
                    self.change_private(g, Change::Admit(&a)).await?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(crate) async fn private_requests(&self, g: Id) -> Result<Vec<(Id, u64)>> {
        let Some(o) = Offer::load(&self.store, g)? else {
            return Ok(vec![]);
        };
        if !o.approval {
            return Ok(vec![]);
        }
        let mut shown = Vec::new();
        let mut rows = Vec::new();
        for a in self.applicants(g, &o).await? {
            shown.extend(a.account);
            shown.extend(a.digest);
            rows.push((
                a.account,
                a.expires.saturating_sub(7 * 86400).saturating_mul(1000),
            ));
        }
        // The UI answers by account. Pin the ciphertext it actually showed.
        self.store
            .put_secret(&format!("pg1-shown-{}", hex(&g)), &shown)?;
        Ok(rows)
    }

    pub(crate) async fn answer_private(&mut self, g: Id, account: Id, yes: bool) -> Result<()> {
        let o = Offer::load(&self.store, g)?.ok_or(Error::Verify)?;
        if !o.approval {
            return Err(Error::Verify);
        }
        let a = self
            .applicants(g, &o)
            .await?
            .into_iter()
            .find(|a| a.account == account)
            .ok_or(Error::Verify)?;
        let shown = self
            .store
            .secret(&format!("pg1-shown-{}", hex(&g)))?
            .ok_or(Error::Verify)?;
        let expected = [account.as_slice(), &a.digest].concat();
        if !shown
            .as_chunks::<48>()
            .0
            .iter()
            .any(|entry| entry.as_slice() == expected)
        {
            return Err(Error::Verify);
        }
        if yes {
            return self.change_private(g, Change::Admit(&a)).await;
        }
        let state = super::Checkpoint::load(g, &self.store)?;
        let dir = self.private_directory(g)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let keys = view.load_grant(&self.local, state.checkpoint.public, &self.store)?;
        let rev = state.checkpoint.rev;
        let sig = keys.countersign(&decision(g, rev, &o, &a, &[]))?;
        Log(&self.net)
            .write(rpc::encode(
                rpc::DECLINE,
                g,
                &[&rev.to_be_bytes(), &o.link.handle, &a.digest, &sig],
            ))
            .await
    }
}

impl<N: Net> Messenger<N> {
    pub(super) fn link_reviews(&self, g: Id, output: &mut Vec<super::KeyReview>) -> Result<()> {
        let Some(cache) = self.store.secret(&format!("pg1-applicants-{}", hex(&g)))? else {
            return Ok(());
        };
        let Some(o) = Offer::load(&self.store, g)? else {
            return Ok(());
        };
        let mut r = Reader::new(&cache);
        r.u64()?;
        while r.finish().is_err() && output.len() < 256 {
            let account = r.array()?;
            let device = r.array()?;
            let digest: [u8; 32] = r.array()?;
            let expires = r.u64()?;
            if expires <= now()
                || self.store.is_blocked(&account)?
                || self.applicant_key(account, device)?.is_some()
            {
                continue;
            }
            let token = hex(&sha256(&[
                b"pg1 applicant review\0",
                &self.local.device,
                &g,
                &o.link.handle,
                &account,
                &device,
                &digest,
            ]));
            output.push(super::KeyReview {
                token,
                group: g,
                title: self.group_title(&g)?,
                sender: account,
                invitation: false,
                applicant: true,
                accounts: vec![account],
            });
        }
        Ok(())
    }

    pub(super) async fn confirm_applicant(&self, g: Id, token: &str) -> Result<()> {
        let o = Offer::load(&self.store, g)?.ok_or(Error::Verify)?;
        self.applicants(g, &o).await?;
        let mut pending = Vec::new();
        self.link_reviews(g, &mut pending)?;
        if pending.iter().any(|a| a.token == token) {
            Ok(())
        } else {
            Err(Error::Verify)
        }
    }
}
