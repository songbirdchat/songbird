//! Device logout precedes group rotation. Retain the old binding only
//! for reading an existing checkpoint until a verified commit excludes it.
use super::super::delivery::Delivery;
use super::{
    AccountId, Advance, Change, Directory, Error, Id, Invitation, Kind, Log, Messenger, Net,
    Result, Role, Roster, Store, ask, db, hex, now_ms, params, rpc, sha256,
};
use crate::messenger::{DeviceList, unhex};
use openmls::prelude::LeafNodeIndex;
use rusqlite::OptionalExtension as _;

// Acknowledgement from the relay does not confirm the owner rotated the
// group. Allow one early reminder while the same removal is still pending.
// Preserve the original timestamp + digest format for steady-state retries.
const RETRY_SECS: u8 = 5;
const REMINDER_SECS: u8 = 15;

fn notice_stamp(previous: Option<&[u8]>, key: &[u8; 32], now: u64, accepted: bool) -> Vec<u8> {
    let mut stamp = now.to_be_bytes().to_vec();
    stamp.extend(key);
    if !accepted {
        stamp.push(RETRY_SECS);
    } else if previous.is_none_or(|old| {
        old.get(8..40) != Some(key.as_slice()) || old.get(40) == Some(&RETRY_SECS)
    }) {
        stamp.push(REMINDER_SECS);
    }
    stamp
}

fn throttled(previous: &[u8], key: &[u8; 32], now: u64) -> bool {
    let Some((time, rest)) = previous.split_first_chunk::<8>() else {
        return false;
    };
    let Some((digest, delay)) = rest.split_first_chunk::<32>() else {
        return false;
    };
    let wait = match delay {
        [RETRY_SECS] => u64::from(RETRY_SECS),
        [REMINDER_SECS] => u64::from(REMINDER_SECS),
        _ => 60,
    };
    digest == key
        && now
            .checked_sub(u64::from_be_bytes(*time))
            .is_some_and(|age| age < wait)
}

impl Store {
    pub(crate) fn retain_private_bindings(&self, account: &Id, removed: &[Id]) -> Result<()> {
        let conn = self.db_ref();
        let owner = self.account_key(account)?.ok_or(Error::Verify)?;
        let old = self.devices(account)?;
        let mut stmt =
            db(conn.prepare("SELECT key,value FROM meta WHERE key GLOB 's.pg1-directory-*'"))?;
        let mut rows = db(stmt.query([]))?;
        while let Some(row) = db(rows.next())? {
            let key: String = db(row.get(0))?;
            let g: Id = unhex(key.strip_prefix("s.pg1-directory-").ok_or(Error::Storage)?)?;
            let bytes: Vec<u8> = db(row.get(1))?;
            let (entries, rest) = bytes.as_chunks::<{ super::super::directory::ROW }>();
            if !rest.is_empty() {
                return Err(Error::Storage);
            }
            for entry in entries {
                let (device, rest) = entry.split_first_chunk::<16>().ok_or(Error::Storage)?;
                if rest.starts_with(account) && removed.contains(device) {
                    let (_, identity) =
                        old.iter().find(|(d, _)| d == device).ok_or(Error::Verify)?;
                    db(conn.execute("INSERT OR IGNORE INTO pg1_retired(g,account,device,identity,owner) VALUES(?1,?2,?3,?4,?5)",params![g,account,device,identity,owner]))?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn retired_binding(&self, g: Id, a: Id, d: Id) -> Result<Option<[u8; 32]>> {
        db(self.db_ref().query_row("SELECT identity FROM pg1_retired r JOIN accounts a ON a.account=r.account AND a.identity_key=r.owner WHERE g=?1 AND r.account=?2 AND device=?3", params![g,a,d],|r|r.get(0)).optional())
    }

    fn retired(&self, g: Id) -> Result<Vec<(Id, Id)>> {
        let mut st = db(self
            .db_ref()
            .prepare("SELECT account,device FROM pg1_retired WHERE g=?1"))?;
        db(db(st.query_map([g], |r| Ok((r.get(0)?, r.get(1)?))))?.collect())
    }

    pub(super) fn save_verified_directory(&self, g: Id, dir: &Directory) -> Result<()> {
        self.put_secret(&super::enroll::name(g), &dir.encode())?;
        for (a, d) in self.retired(g)? {
            if !dir.addresses().any(|pair| pair == (a, d)) {
                db(self.db_ref().execute(
                    "DELETE FROM pg1_retired WHERE g=?1 AND account=?2 AND device=?3",
                    params![g, a, d],
                ))?;
            }
        }
        Ok(())
    }

    fn list_version(&self, a: Id) -> Result<u64> {
        db(self.db_ref().query_row(
            "SELECT list_version FROM accounts WHERE account=?1",
            [a],
            |r| r.get(0),
        ))
    }
}

pub(super) fn indices(view: &Roster<'_>, targets: &[(Id, Id)]) -> Result<Vec<LeafNodeIndex>> {
    targets
        .iter()
        .map(|(a, d)| {
            let mut same = view
                .leaves
                .iter()
                .filter(|(_, (_, owner))| owner.as_bytes() == a);
            if !same
                .clone()
                .any(|(_, (other, _))| !targets.contains(&(*a, *other)))
            {
                return Err(Error::Verify);
            }
            same.find_map(|(index, (device, _))| (device == d).then_some(*index))
                .ok_or(Error::Verify)
        })
        .collect()
}

// A request can only exclude siblings of the authenticated primary. It
// never enrolls keys, changes a pin or initiates a device-list lookup.
fn exclusions(store: &Store, dir: &Directory, sender: (Id, Id), proof: &[u8]) -> Result<Vec<Id>> {
    let (a, d) = sender;
    if !dir.addresses().any(|pair| pair == sender) || store.is_blocked(&a)? {
        return Ok(vec![]);
    }
    let Some(owner) = store.account_key(&a)? else {
        return Ok(vec![]);
    };
    let Ok(list) = DeviceList::verify(proof, &a, &owner) else {
        return Ok(vec![]);
    };
    let known = store.devices(&a)?;
    if list.version <= store.list_version(a)?
        || !list
            .devices
            .iter()
            .any(|(id, _, ik, primary)| *primary && *id == d && known.contains(&(d, *ik)))
    {
        return Ok(vec![]);
    }
    Ok(known
        .iter()
        .filter_map(|(device, _)| {
            (!list.devices.iter().any(|(id, ..)| id == device)
                && dir.addresses().any(|pair| pair == (a, *device)))
            .then_some(*device)
        })
        .collect())
}

impl<N: Net> Messenger<N> {
    /// Groups still using a locally unlinked leaf. A logout schedules
    /// these immediately, before the next round-robin foreground pass.
    pub fn private_retirements(&self) -> Result<Vec<Id>> {
        let mut st = db(self
            .store
            .db_ref()
            .prepare("SELECT DISTINCT g FROM pg1_retired WHERE account=?1"))?;
        db(db(st.query_map([self.local.account], |r| r.get(0)))?.collect())
    }

    /// At least one logged-out device could still have this epoch's keys.
    pub fn private_removal_pending(&self, g: Id) -> Result<bool> {
        db(self.store.db_ref().query_row(
            "SELECT EXISTS(SELECT 1 FROM pg1_retired WHERE g=?1)",
            [g],
            |r| r.get(0),
        ))
    }

    pub(super) async fn process_retirements(&mut self, state: &Advance) -> Result<Option<bool>> {
        let cp = &state.checkpoint;
        let g = cp.group;
        let echo = Kind::Retire.name(cp);
        let conn = self.store.db_ref();
        let incoming=db(conn.query_row("SELECT account,device,body FROM pg1_control WHERE g=?1 AND echo=?2 ORDER BY rowid LIMIT 1",params![g,echo],|r|Ok((r.get::<_,Id>(0)?,r.get::<_,Id>(1)?,r.get::<_,Vec<u8>>(2)?))).optional())?;
        if incoming.is_none() && !self.private_removal_pending(g)? {
            return Ok(None);
        }
        let dir = self.private_directory(g)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let role = |a: Id| view.roles.role(&AccountId::from_bytes(a));
        let me = self.local.account;
        let mine = role(me);
        if let Some((a, d, body)) = incoming {
            let tx = db(conn.unchecked_transaction())?;
            if mine >= Role::Admin && (mine > role(a) || a == me) {
                let removed = exclusions(&self.store, &dir, (a, d), &body)?;
                if !removed.is_empty() {
                    // A notice is bound to this group. Unlike a local
                    // list refresh it cannot change another group.
                    for device in removed {
                        db(tx.execute("INSERT OR IGNORE INTO pg1_retired(g,account,device,identity,owner)
                            SELECT ?1,d.account,d.device,d.identity_key,a.identity_key FROM devices d
                            JOIN accounts a ON a.account=d.account WHERE d.account=?2 AND d.device=?3",
                            params![g,a,device]))?;
                    }
                }
            }
            db(tx.execute(
                "DELETE FROM pg1_control WHERE g=?1 AND echo=?2 AND device=?3",
                params![g, echo, d],
            ))?;
            db(tx.commit())?;
        }
        let retired = self.store.retired(g)?;
        if retired.is_empty() {
            return Ok(None);
        }
        if mine >= Role::Admin && retired.iter().all(|(a, _)| *a == me || mine > role(*a)) {
            self.change_private(g, Change::Retire(&retired)).await?;
            return Ok(Some(true));
        }
        if retired.iter().any(|(a, _)| *a == me) {
            let admins = dir
                .addresses()
                .filter(|&(a, d)| {
                    role(a) >= Role::Admin && role(a) > mine && !retired.contains(&(a, d))
                })
                .collect::<Vec<_>>();
            self.request_retirement(state, &admins).await?;
        }
        Ok(Some(false))
    }

    async fn send_notice(&mut self, addr: (Id, Id), body: &[u8]) -> Result<()> {
        let invite = Invitation::prepare(&self.net, body).await?.encode()?;
        let mut sessions = self.sessions.clone();
        let sealed = sessions.encrypt(&self.local, &addr, &invite)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        Store::write_sessions(&tx, &sessions, &addr)?;
        db(tx.commit())?;
        self.sessions = sessions;
        let access = self.welcome_access(addr.0)?;
        Log(&self.net)
            .request(rpc::encode(rpc::WELCOME, addr.1, &[&access, &sealed]))
            .await?;
        Ok(())
    }

    /// The signed list of this account's devices, if this is the device that may show it.
    fn own_list(&self) -> Result<Option<Vec<u8>>> {
        let me = self.local.account;
        let Some(proof) = self.store.secret("pg1-own-list")? else {
            return Ok(None);
        };
        let owner = self.store.account_key(&me)?.ok_or(Error::Verify)?;
        let list = DeviceList::verify(&proof, &me, &owner)?;
        let mine = list.version == self.store.list_version(me)?
            && list.devices.iter().any(|(d, _, ik, primary)| {
                *primary && *d == self.local.device && *ik == self.local.identity.public()
            });
        Ok(mine.then(|| proof.to_vec()))
    }

    /// Asks the admins to remove a lost device of this account.
    async fn request_retirement(&mut self, state: &Advance, admins: &[(Id, Id)]) -> Result<()> {
        let g = state.checkpoint.group;
        let echo = Kind::Retire.name(&state.checkpoint);
        let dir = self.private_directory(g)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        if !ask::may_write(&view, &self.local) {
            return self.notify_retirement(g, echo, admins).await;
        }
        let Some(proof) = self.own_list()? else {
            return Ok(());
        };
        let (name, key) = (format!("pg1-retire-{}", hex(&g)), sha256(&[&echo, &proof]));
        let previous = self.store.secret(&name)?;
        if previous.as_deref().and_then(|p| p.get(8..40)) == Some(key.as_slice()) {
            return Ok(()); // It is in the group's log, or goes there next.
        }
        let mut to = Vec::new();
        for (a, d) in admins {
            if !self.store.is_blocked(a)? {
                to.push(*d);
            }
        }
        if to.is_empty() {
            return Ok(());
        }
        let sealed = ask::seal(state, &to, Kind::Retire, &proof)?;
        let delivery = Delivery::native(g, &self.store, self.local.account)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        delivery.ask(&tx, &self.local, state, &view, &sealed)?;
        let stamp = notice_stamp(None, &key, now_ms() / 1000, true);
        self.store.put_secret(&name, &stamp)?;
        db(tx.commit())?;
        self.left_waiting(crate::messenger::NETWORK_RETRY_MS);
        self.read_group(g).await.map(|_| ())
    }

    /// The same, one by one: this account has no key to write in the group.
    async fn notify_retirement(
        &mut self,
        g: Id,
        echo: [u8; 32],
        admins: &[(Id, Id)],
    ) -> Result<()> {
        let Some(proof) = self.own_list()? else {
            return Ok(());
        };
        let name = format!("pg1-retire-{}", hex(&g));
        let key = sha256(&[&echo, &proof]);
        let previous = self.store.secret(&name)?;
        if let Some(old) = previous.as_deref()
            && throttled(old, &key, now_ms() / 1000)
        {
            return Ok(());
        }
        let mut body = b"PG1U".to_vec();
        body.extend(g);
        body.extend(echo);
        body.extend_from_slice(&proof);
        // Stopping the phone can cancel either await. Leave an unsent
        // request eligible immediately when the phone starts again.
        let mut accepted = false;
        for &(a, d) in admins {
            if self.store.is_blocked(&a)? {
                continue;
            }
            let Some(ik) = self.store.devices(&a)?.into_iter().find(|(id, _)| *id == d) else {
                continue;
            };
            if self.ensure_sessions(&a, &[ik]).await.is_ok()
                && self.send_notice((a, d), &body).await.is_ok()
            {
                accepted = true;
            }
        }
        let stamp = notice_stamp(
            previous.as_deref().map(Vec::as_slice),
            &key,
            now_ms() / 1000,
            accepted,
        );
        self.store.put_secret(&name, &stamp)
    }
}

#[test]
#[allow(clippy::unwrap_used, reason = "synthetic account fixtures")]
fn only_a_new_signed_list_from_the_pinned_primary_can_retire_siblings() {
    use crate::{crypto::X25519Pair, mls::crypto::DeviceSigner, session::Local};
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
    let owner = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let key = owner.public_key().as_ref().try_into().unwrap();
    let a = [1; 16];
    let primary = Local {
        account: a,
        device: [2; 16],
        identity: X25519Pair::generate().unwrap(),
    };
    let sibling = Local {
        account: a,
        device: [3; 16],
        identity: X25519Pair::generate().unwrap(),
    };
    let g = [4; 16];
    let db = Store::memory(&[9; 32]).unwrap();
    db.pin_account(&a, &key).unwrap();
    let devices = [
        (primary.device, primary.identity.public()),
        (sibling.device, sibling.identity.public()),
    ];
    db.set_devices(&a, 2, &devices).unwrap();
    let mut bytes = Vec::new();
    for local in [&primary, &sibling] {
        bytes.extend_from_slice(
            &Directory::own(local, &DeviceSigner::generate().unwrap())
                .unwrap()
                .encode(),
        );
    }
    let dir = Directory::decode(&bytes, |_, d| {
        devices.iter().find(|(id, _)| id == d).map(|(_, k)| *k)
    })
    .unwrap();
    db.save_verified_directory(g, &dir).unwrap();
    let list = |version| {
        DeviceList {
            version,
            devices: vec![(primary.device, [8; 32], primary.identity.public(), true)],
        }
        .sign(&a, &owner)
        .unwrap()
    };
    let check = |d, proof: &[u8]| exclusions(&db, &dir, (a, d), proof).unwrap();
    assert_eq!(check(primary.device, &list(1)), Vec::<Id>::new());
    assert_eq!(check(primary.device, &list(2)), Vec::<Id>::new());
    let mut proof = list(3);
    assert_eq!(check(sibling.device, &proof), Vec::<Id>::new());
    assert_eq!(check(primary.device, &proof), vec![sibling.device]);
    *proof.last_mut().unwrap() ^= 1;
    assert_eq!(check(primary.device, &proof), Vec::<Id>::new());
    db.set_devices(&a, 3, &[(primary.device, primary.identity.public())])
        .unwrap();
    assert_eq!(
        db.retired_binding(g, a, sibling.device).unwrap(),
        Some(sibling.identity.public())
    );
    assert_eq!(
        db.retired_binding([0; 16], a, sibling.device).unwrap(),
        None
    );
    db.save_verified_directory(g, &dir).unwrap();
    assert_eq!(db.retired(g).unwrap(), vec![(a, sibling.device)]);
    db.save_verified_directory(
        g,
        &Directory::own(&primary, &DeviceSigner::generate().unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(db.retired(g).unwrap(), Vec::<(Id, Id)>::new());
}

#[test]
#[allow(clippy::unwrap_used, reason = "synthetic directory fixture")]
fn cancelled_retirement_does_not_consume_the_admin_retry() {
    use crate::{crypto::X25519Pair, session::Local};
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
    use songbird_proto::frame::{SendHints, SendStatus};
    use std::{
        cell::Cell,
        future::Future,
        pin::pin,
        task::{Context, Waker},
    };

    // The first admin session still needs a bundle. Suspend at that exact
    // request so dropping the future is deterministic and needs no clock.
    struct Paused(Cell<u32>);
    impl Net for Paused {
        async fn api(&self, _: &str, path: &str, _: Vec<u8>) -> Result<(u16, Vec<u8>)> {
            assert_eq!(path, "/v1/keys/fetch");
            self.0.set(self.0.get() + 1);
            if self.0.get() == 1 {
                std::future::pending::<()>().await;
            }
            Err(Error::Network)
        }
        fn upload(
            &self,
            _: &str,
            _: &str,
            _: Vec<u8>,
        ) -> impl Future<Output = Result<(u16, Vec<u8>)>> {
            std::future::ready(Err(Error::Network))
        }
        fn fetch(&self, _: &str) -> impl Future<Output = Result<(u16, Vec<u8>, Option<String>)>> {
            std::future::ready(Err(Error::Network))
        }
        fn fetch_post(&self, _: &str) -> impl Future<Output = Result<u16>> {
            std::future::ready(Err(Error::Network))
        }
        fn ephemeral(&self, _: Id, _: Vec<u8>) -> impl Future<Output = Result<()>> {
            std::future::ready(Err(Error::Network))
        }
        fn attention(&self, _: Id, _: Vec<u8>) -> impl Future<Output = Result<()>> {
            std::future::ready(Err(Error::Network))
        }
        fn send(
            &self,
            _: Id,
            _: SendHints,
            _: Vec<(Id, Vec<u8>)>,
        ) -> impl Future<Output = Result<SendStatus>> {
            std::future::ready(Err(Error::Network))
        }
    }

    let owner = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let primary = Local {
        account: [1; 16],
        device: [2; 16],
        identity: X25519Pair::generate().unwrap(),
    };
    let admin = ([3; 16], [4; 16]);
    let db = Store::memory(&[9; 32]).unwrap();
    db.pin_account(
        &primary.account,
        &owner.public_key().as_ref().try_into().unwrap(),
    )
    .unwrap();
    let ik = primary.identity.public();
    db.set_devices(&primary.account, 2, &[(primary.device, ik)])
        .unwrap();
    let proof = DeviceList {
        version: 2,
        devices: vec![(primary.device, [8; 32], ik, true)],
    }
    .sign(&primary.account, &owner)
    .unwrap();
    db.put_secret("pg1-own-list", &proof).unwrap();
    db.pin_account(&admin.0, &[5; 32]).unwrap();
    db.set_devices(&admin.0, 1, &[(admin.1, [6; 32])]).unwrap();
    let mut m = Messenger::create(db, Paused(Cell::new(0)), primary, None).unwrap();
    let mut cx = Context::from_waker(Waker::noop());
    let admins = [admin];
    let mut attempt = || pin!(m.notify_retirement([7; 16], [8; 32], &admins)).poll(&mut cx);
    assert!(attempt().is_pending());
    assert!(matches!(attempt(), std::task::Poll::Ready(Ok(()))));
    assert!(matches!(attempt(), std::task::Poll::Ready(Ok(()))));
    assert_eq!(
        m.net().0.get(),
        2,
        "retry cancellation once, then back off a network failure"
    );
}

#[test]
fn retirement_throttles_are_short_on_failure_and_bound_to_one_notice() {
    let mut stamp = 100_u64.to_be_bytes().to_vec();
    stamp.extend([1; 32]);
    assert!(throttled(&stamp, &[1; 32], 159));
    assert!(!throttled(&stamp, &[1; 32], 160));
    assert!(!throttled(&stamp, &[1; 32], 99));
    assert!(!throttled(&stamp, &[2; 32], 100));
    stamp.push(RETRY_SECS);
    assert!(throttled(&stamp, &[1; 32], 104));
    assert!(!throttled(&stamp, &[1; 32], 105));
    assert!(!throttled(&stamp, &[2; 32], 100));
}

#[test]
fn an_unconfirmed_handoff_gets_one_early_reminder_then_minute_spacing() {
    let key = [1; 32];
    let first = notice_stamp(None, &key, 100, true);
    assert!(throttled(&first, &key, 114));
    assert!(!throttled(&first, &key, 115));
    let second = notice_stamp(Some(&first), &key, 115, true);
    assert!(throttled(&second, &key, 174));
    assert!(!throttled(&second, &key, 175));
    let third = notice_stamp(Some(&second), &key, 175, true);
    assert!(throttled(&third, &key, 234));
    let changed = notice_stamp(Some(&third), &[2; 32], 180, true);
    assert!(!throttled(&changed, &[2; 32], 195));
    let failed = notice_stamp(None, &key, 100, false);
    assert!(!throttled(&failed, &key, 105));
    let recovered = notice_stamp(Some(&failed), &key, 105, true);
    assert!(!throttled(&recovered, &key, 120));
}
