//! A change of members, made so that this phone may die at any moment.
//!
//! Everyone else gets what they need for the change first, over their one-to-one sessions, and
//! only then is it written in the group's log. Dying before that leaves the group as it was;
//! dying after it, everyone already has their keys. What is planned is in the store with every
//! sealed packet, so a restart goes on where this stopped, with the same bytes.
//!
//! The change must take the very next place in the log, and someone may write there meanwhile:
//!
//! - A message: a change that hands out new keys is signed again for the next place, and its
//!   packets stay good, because what is in them is checked against the change and not against
//!   its place. An invitation names the exact place, so an Add is made again and only the people
//!   being added get a new packet. Its keys are new too: no invitation for a place that was lost
//!   can ever open the group.
//! - Another change of members: this one is dropped, and its packets are worthless.
//!
//! A device that can't take its packet doesn't hold up the others. It gets it later, and reads
//! on then.
use super::{
    Applicant, Checkpoint, Empty, Error, Id, Invitation, Log, MAX_ENTRY, Messenger, Net, Offer,
    Reader, Result, Roster, Store, Transport as _, Trial, Zeroizing, access, admission, clear, db,
    enroll, hex, now_ms, params, rpc, sha256,
};
use crate::crypto::put_bytes32;
use openmls::prelude::{
    KeyPackage, KeyPackageIn, OpenMlsProvider as _, ProtocolVersion,
    tls_codec::{Deserialize as _, Serialize as _},
};
use rusqlite::OptionalExtension as _;

/// Packets on their way at the same time.
const AT_ONCE: usize = 8;
/// How often a change is made ready for another place before it waits for the outbox's next turn.
const PLACES: usize = 8;
/// The person being added looks for the change for about this long after their packet came. If
/// it is written later than that, they are told again.
const FRESH: u64 = 20_000;
/// While no device at all could take a packet, the service may be down: wait this long for it.
pub(in crate::mls::private) const PATIENCE: u64 = 600_000;
/// Between two tries of a packet that couldn't be taken: this, doubling up to [`LATE_MOST`].
const LATE: u64 = 5_000;
const LATE_MOST: u64 = 3_600_000;
/// The outbox itself tries this often; later ones go along when something else is sent or read.
const LATE_SOON: u32 = 6;

pub(super) const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS pg1_plan(g BLOB PRIMARY KEY,request BLOB,echo BLOB,
        epoch INTEGER,seq INTEGER,snapshot BLOB,directory BLOB,grant_data BLOB,
        recipe BLOB,welcome BLOB,made INTEGER NOT NULL,expires INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS pg1_packet(g BLOB,device BLOB,account BLOB,wire BLOB,
        newcomer INTEGER NOT NULL,sent INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(g,device));
    CREATE TABLE IF NOT EXISTS pg1_late(g BLOB,device BLOB,account BLOB,wire BLOB,
        tries INTEGER NOT NULL,next INTEGER NOT NULL,expires INTEGER NOT NULL);";

struct Plan {
    /// `None`: the change is made, or this only tells the admins something.
    request: Option<Vec<u8>>,
    epoch: u64,
    seq: u64,
    made: u64,
    expires: u64,
}

/// One sealed packet.
pub(super) struct Packet {
    pub account: Id,
    pub device: Id,
    pub newcomer: bool,
    pub invite: Zeroizing<Vec<u8>>,
}

/// What the server said to a packet.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::mls::private) enum Answer {
    Taken,
    /// Not this device, or not from this account.
    Refused,
    /// Not now: its mailbox is full, or the service has a problem.
    Unable,
}

/// What an Add was made of, to make it again for another place.
pub(super) enum Recipe {
    /// The body doesn't depend on the place.
    Same,
    Add(Vec<KeyPackage>),
    Admit(Applicant, Vec<KeyPackage>),
}

impl Recipe {
    pub(super) fn applicant(&self) -> Option<&Applicant> {
        match self {
            Self::Admit(a, _) => Some(a),
            Self::Same | Self::Add(_) => None,
        }
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let (mut out, packages) = match self {
            Self::Same => return Ok(Vec::new()),
            Self::Add(packages) => (vec![1], packages),
            Self::Admit(a, packages) => {
                let mut out = vec![2];
                out.extend(a.account);
                out.extend(a.device);
                out.extend(a.expires.to_be_bytes());
                put_bytes32(&mut out, &a.wire)?;
                (out, packages)
            }
        };
        for p in packages {
            let bytes = p.tls_serialize_detached().map_err(|_| Error::Malformed)?;
            put_bytes32(&mut out, &bytes)?;
        }
        Ok(out)
    }

    fn decode(data: &[u8], crypto: &impl openmls_traits::crypto::OpenMlsCrypto) -> Result<Self> {
        let mut r = Reader::new(data);
        if data.is_empty() {
            return Ok(Self::Same);
        }
        let applicant = match r.u8()? {
            1 => None,
            2 => {
                let (account, device, expires) = (r.array()?, r.array()?, r.u64()?);
                let wire = r.bytes32(MAX_ENTRY)?.to_vec();
                Some(Applicant {
                    account,
                    device,
                    digest: sha256(&[&wire]),
                    expires,
                    wire,
                })
            }
            _ => return Err(Error::Storage),
        };
        let mut packages = Vec::new();
        while r.finish().is_err() {
            let kp = KeyPackageIn::tls_deserialize_exact(r.bytes32(MAX_ENTRY)?)
                .map_err(|_| Error::Storage)?
                .validate(crypto, ProtocolVersion::Mls10)
                .map_err(|_| Error::Verify)?;
            packages.push(kp);
        }
        Ok(match applicant {
            Some(a) => Self::Admit(a, packages),
            None => Self::Add(packages),
        })
    }
}

/// The wait before try number `tries` of a packet that couldn't be taken.
fn late_wait(tries: u32) -> u64 {
    LATE.saturating_mul(1 << tries.min(16)).min(LATE_MOST)
}

/// Takes back an invitation that nobody has taken yet, with everything that was to follow it.
fn forget_invitation(tx: &rusqlite::Transaction<'_>, g: Id, device: Id) -> Result<()> {
    for sql in [
        "DELETE FROM pg1_late WHERE g=?1 AND device=?2",
        "DELETE FROM pg1_invites WHERE g=?1 AND device=?2",
    ] {
        db(tx.execute(sql, params![g, device]))?;
    }
    Ok(())
}

/// Whoever is no longer in `g`, as `dir` has it, and never took the invitation hears nothing.
pub(super) fn end_invitations(
    tx: &rusqlite::Transaction<'_>,
    g: Id,
    dir: &super::Directory,
) -> Result<()> {
    let open: Vec<Id> = {
        let mut stmt = db(tx.prepare("SELECT device FROM pg1_invites WHERE g=?1 AND wire=x''"))?;
        let rows = db(stmt.query_map([g], |r| r.get(0)))?;
        db(rows.collect())?
    };
    for device in open {
        if !dir.addresses().any(|(_, d)| d == device) {
            forget_invitation(tx, g, device)?;
        }
    }
    Ok(())
}

impl<N: Net> Messenger<N> {
    fn plan(&self, g: Id) -> Result<Option<Plan>> {
        db(self
            .store
            .db_ref()
            .query_row(
                "SELECT request,coalesce(epoch,0),coalesce(seq,0),made,expires
                 FROM pg1_plan WHERE g=?1",
                [g],
                |r| {
                    Ok(Plan {
                        request: r.get(0)?,
                        epoch: r.get(1)?,
                        seq: r.get(2)?,
                        made: r.get(3)?,
                        expires: r.get(4)?,
                    })
                },
            )
            .optional())
    }

    fn drop_plan(&self, g: Id) -> Result<()> {
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        clear(&self.store, g)?;
        db(tx.commit())
    }

    /// The planned change as it was made.
    fn planned(&self, g: Id) -> Result<Trial> {
        let (request, echo, snapshot, directory, grant, recipe, welcome) =
            db(self.store.db_ref().query_row(
                "SELECT request,echo,snapshot,directory,grant_data,recipe,welcome
                 FROM pg1_plan WHERE g=?1 AND request IS NOT NULL",
                [g],
                |r| {
                    Ok((
                        r.get::<_, Vec<u8>>(0)?,
                        r.get::<_, [u8; 32]>(1)?,
                        Zeroizing::new(r.get::<_, Vec<u8>>(2)?),
                        Zeroizing::new(r.get::<_, Vec<u8>>(3)?),
                        Zeroizing::new(r.get::<_, Vec<u8>>(4)?),
                        r.get::<_, Vec<u8>>(5)?,
                        r.get::<_, Option<Vec<u8>>>(6)?.map(Zeroizing::new),
                    ))
                },
            ))?;
        let state = Checkpoint::decode(g, &snapshot)?;
        let dir = self.decode_directory(g, &directory)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let target = view.grant(self.local.device, state.checkpoint.public)?;
        let (keys, offer) = admission::unpack(&target, &grant)?;
        drop(view);
        Ok(Trial {
            request,
            echo,
            recipe: Recipe::decode(&recipe, self.mls.crypto())?,
            state,
            keys,
            dir,
            welcome,
            offer,
        })
    }

    /// Everyone's packet, or only those of the people being added.
    async fn packets(&mut self, g: Id, t: &Trial, only_newcomers: bool) -> Result<Vec<Packet>> {
        let old = self.private_directory(g)?;
        let public = t.keys.public();
        let title = self.group_title(&g)?;
        let mut packets = Vec::new();
        let mut size = 0usize;
        for (a, d) in t
            .dir
            .addresses()
            .filter(|(_, d)| *d != self.local.device)
            .collect::<Vec<_>>()
        {
            let invited = t
                .welcome
                .as_ref()
                .filter(|_| !old.addresses().any(|(_, id)| id == d));
            if only_newcomers && invited.is_none() {
                continue;
            }
            let ik = self
                .store
                .devices(&a)?
                .into_iter()
                .find(|(id, _)| *id == d)
                .ok_or(Error::Verify)?;
            self.ensure_sessions(&a, &[ik]).await?;
            let packet = if let Some(w) = invited {
                let keys = (&t.keys, t.offer.as_ref());
                enroll::later(&t.state, keys, &self.local, &t.dir, d, w, &title)?
            } else {
                let mut data = Zeroizing::new(b"PG1U".to_vec());
                data.extend(g);
                data.extend(t.echo);
                if t.welcome.is_some() {
                    data.extend_from_slice(&t.dir.encode());
                } else {
                    let view = Roster::verify(&t.state.group, |d, k| t.dir.resolve(d, k))?;
                    let grant = view.grant(d, public)?;
                    data.extend_from_slice(&admission::wrap(&t.keys, &grant, t.offer.as_ref())?);
                }
                data
            };
            let invite = Invitation::prepare(&self.net, &packet).await?.encode()?;
            size += invite.len();
            if size > 64 * 1024 * 1024 {
                return Err(Error::TooFarAhead);
            }
            packets.push(Packet {
                account: a,
                device: d,
                newcomer: invited.is_some(),
                invite,
            });
        }
        Ok(packets)
    }

    /// Seals the packets and saves them together with what `also` writes: the sessions move on
    /// exactly when the packets are there to send.
    pub(super) fn seal_packets(
        &mut self,
        g: Id,
        packets: Vec<Packet>,
        also: impl FnOnce(&Store, &rusqlite::Transaction<'_>) -> Result<()>,
    ) -> Result<()> {
        let mut sessions = self.sessions.clone();
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        also(&self.store, &tx)?;
        for p in packets {
            let address = (p.account, p.device);
            let sealed = sessions.encrypt(&self.local, &address, &p.invite)?;
            Store::write_sessions(&tx, &sessions, &address)?;
            db(tx.execute(
                "INSERT INTO pg1_packet(g,device,account,wire,newcomer) VALUES(?1,?2,?3,?4,?5)",
                params![g, p.device, p.account, sealed, p.newcomer],
            ))?;
        }
        db(tx.commit())?;
        self.sessions = sessions;
        Ok(())
    }

    /// Saves a change with every packet, before anything leaves this phone.
    pub(super) async fn stage_trial(&mut self, g: Id, t: &Trial) -> Result<()> {
        let packets = self.packets(g, t, false).await?;
        let (cp, grant) = (&t.state.checkpoint, self.own_grant(t)?);
        let values = (
            cp.encode(&t.state.provider)?,
            t.dir.encode(),
            t.recipe.encode()?,
        );
        let before = cp.epoch.checked_sub(1).ok_or(Error::Verify)?;
        self.seal_packets(g, packets, |_, tx| {
            db(tx.execute(
                "INSERT INTO pg1_plan VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![
                    g,
                    t.request,
                    t.echo,
                    before,
                    cp.seq,
                    values.0.as_slice(),
                    values.1.as_slice(),
                    grant.as_slice(),
                    values.2,
                    t.welcome.as_ref().map(|w| w.as_slice()),
                    now_ms(),
                    now_ms() / 1000 + 30 * 86400
                ],
            ))?;
            Ok(())
        })
    }

    fn own_grant(&self, t: &Trial) -> Result<Zeroizing<Vec<u8>>> {
        let view = Roster::verify(&t.state.group, |d, k| t.dir.resolve(d, k))?;
        let grant = view.grant(self.local.device, t.keys.public())?;
        admission::wrap(&t.keys, &grant, t.offer.as_ref())
    }

    /// Someone wrote at the planned place. Makes the change ready for the next one.
    async fn move_plan(&mut self, g: Id) -> Result<()> {
        let mut t = self.planned(g)?;
        let mut state = Checkpoint::load(g, &self.store)?;
        let old = {
            let dir = self.private_directory(g)?;
            Roster::verify(&state.group, |d, k| dir.resolve(d, k))?.load_grant(
                &self.local,
                state.checkpoint.public,
                &self.store,
            )?
        };
        let (next, packets) = match std::mem::replace(&mut t.recipe, Recipe::Same) {
            Recipe::Same => {
                let body = {
                    let frame = rpc::Frame::parse(&t.request).ok_or(Error::Storage)?;
                    let mut r = Reader::new(frame.payload);
                    r.take(24 + 64 + 32 + 160 + 64)?;
                    r.rest().to_vec()
                };
                t.sign_again(&state.checkpoint, &old, &body)?;
                (t, Vec::new())
            }
            Recipe::Add(packages) => {
                let (body, welcome) = self.add_commit(&mut state, &packages)?;
                let t = self.finish_trial(
                    (state, t.dir),
                    old,
                    &body,
                    Some(welcome),
                    t.offer,
                    Recipe::Add(packages),
                )?;
                let packets = self.packets(g, &t, true).await?;
                (t, packets)
            }
            Recipe::Admit(a, companions) => {
                let o = t.offer.take().ok_or(Error::Verify)?;
                let join = admission::stage_packages(
                    &mut state,
                    &self.mls_signer,
                    &t.dir,
                    &o,
                    &a,
                    &companions,
                )?;
                let t = self.finish_trial(
                    (state, t.dir),
                    old,
                    &join.commit,
                    Some(join.welcome),
                    Some(o),
                    Recipe::Admit(a, companions),
                )?;
                let packets = self.packets(g, &t, true).await?;
                (t, packets)
            }
        };
        let snapshot = next.state.checkpoint.encode(&next.state.provider)?;
        let grant = self.own_grant(&next)?;
        let again = !packets.is_empty();
        self.seal_packets(g, packets, |_, tx| {
            if again {
                db(tx.execute("DELETE FROM pg1_packet WHERE g=?1 AND newcomer", [g]))?;
            }
            db(tx.execute(
                "UPDATE pg1_plan SET request=?2,echo=?3,seq=?4,snapshot=?5,grant_data=?6,
                 welcome=?7 WHERE g=?1",
                params![
                    g,
                    next.request,
                    next.echo,
                    next.state.checkpoint.seq,
                    snapshot.as_slice(),
                    grant.as_slice(),
                    next.welcome.as_ref().map(|w| w.as_slice()),
                ],
            ))?;
            Ok(())
        })
    }
}

impl<N: Net> Messenger<N> {
    pub(in crate::mls::private) async fn hand_to(
        &self,
        account: Id,
        device: Id,
        sealed: &[u8],
    ) -> Result<Answer> {
        let access = self.welcome_access(account)?;
        let wire = rpc::encode(rpc::WELCOME, device, &[&access, sealed]);
        Ok(match self.net.private_log(wire).await?.0 {
            204 => Answer::Taken,
            400 | 403 | 404 => Answer::Refused,
            _ => Answer::Unable,
        })
    }

    /// Leaves a packet for later: its device waits, and nobody else does.
    fn hand_later(&self, g: Id, device: Id) -> Result<()> {
        let conn = self.store.db_ref();
        let tx = db(conn.unchecked_transaction())?;
        db(tx.execute(
            "INSERT INTO pg1_late SELECT g,device,account,wire,0,?3,?4 FROM pg1_packet
             WHERE g=?1 AND device=?2",
            params![g, device, now_ms() + LATE, now_ms() / 1000 + 30 * 86400],
        ))?;
        db(tx.execute(
            "DELETE FROM pg1_packet WHERE g=?1 AND device=?2",
            params![g, device],
        ))?;
        db(tx.commit())
    }

    /// Leaves an invitation to a new group for later. Its row in `pg1_invites` stays, empty, until
    /// it is taken: the group's info says so.
    pub(in crate::mls::private) fn invite_later(
        &self,
        g: Id,
        (account, device): (Id, Id),
        sealed: &[u8],
        expires: u64,
    ) -> Result<()> {
        super::tables(&self.store)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        db(tx.execute(
            "INSERT INTO pg1_late VALUES(?1,?2,?3,?4,0,?5,?6)",
            params![g, device, account, sealed, now_ms() + LATE, expires],
        ))?;
        db(tx.execute(
            "UPDATE pg1_invites SET wire=x'' WHERE g=?1 AND device=?2",
            params![g, device],
        ))?;
        db(tx.commit())
    }

    /// Hands out the packets that no server has yet: those of the members, or those of the
    /// people being added. Done, every device has its packet or gets it later.
    async fn hand_out(&self, g: Id, newcomers: bool, made: u64) -> Result<()> {
        let conn = self.store.db_ref();
        let mut unable: Vec<Id> = Vec::new();
        for _ in 0..2 {
            unable.clear();
            let waiting: Vec<(Id, Id)> = {
                let mut stmt = db(conn.prepare(
                    "SELECT account,device FROM pg1_packet
                     WHERE g=?1 AND newcomer=?2 AND sent=0 ORDER BY rowid",
                ))?;
                let rows =
                    db(stmt.query_map(params![g, newcomers], |r| Ok((r.get(0)?, r.get(1)?))))?;
                db(rows.collect())?
            };
            for some in waiting.chunks(AT_ONCE) {
                let sending = some.iter().map(|&(account, device)| async move {
                    if self.store.retired_binding(g, account, device)?.is_some() {
                        return Ok(None);
                    }
                    let sealed: Vec<u8> = db(self.store.db_ref().query_row(
                        "SELECT wire FROM pg1_packet WHERE g=?1 AND device=?2",
                        params![g, device],
                        |r| r.get(0),
                    ))?;
                    self.hand_to(account, device, &sealed).await.map(Some)
                });
                let answers = futures_util::future::join_all(sending).await;
                // One that didn't get through says nothing about the others that did.
                let mut failure = None;
                for (&(_, device), answer) in some.iter().zip(answers) {
                    match answer {
                        Ok(Some(Answer::Taken)) => {
                            db(conn.execute(
                                "UPDATE pg1_packet SET sent=?3 WHERE g=?1 AND device=?2",
                                params![g, device, now_ms()],
                            ))?;
                            // Room again: what it couldn't take before goes now.
                            db(conn.execute(
                                "UPDATE pg1_late SET next=0,tries=0 WHERE device=?1",
                                [device],
                            ))?;
                        }
                        Ok(Some(Answer::Refused)) => self.hand_later(g, device)?,
                        Ok(Some(Answer::Unable)) => unable.push(device),
                        Ok(None) => {
                            db(conn.execute(
                                "DELETE FROM pg1_packet WHERE g=?1 AND device=?2",
                                params![g, device],
                            ))?;
                        }
                        Err(e) => failure = Some(e),
                    }
                }
                if let Some(e) = failure {
                    return Err(e);
                }
            }
            if unable.is_empty() {
                return Ok(());
            }
        }
        // The service works, and these devices can't take anything now.
        let works: bool = db(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pg1_packet WHERE g=?1 AND sent>0)",
            [g],
            |r| r.get(0),
        ))?;
        if !works && now_ms().saturating_sub(made) < PATIENCE {
            return Err(Error::Network);
        }
        for device in unable {
            self.hand_later(g, device)?;
        }
        Ok(())
    }

    /// Tries the packets again that couldn't be taken, those of one device in their order.
    pub(in crate::mls::private) async fn hand_out_late(&self) -> Result<()> {
        super::tables(&self.store)?;
        let conn = self.store.db_ref();
        for sql in [
            "DELETE FROM pg1_late WHERE expires<=?1",
            "DELETE FROM pg1_invites WHERE wire=x'' AND expires<=?1",
        ] {
            db(conn.execute(sql, [now_ms() / 1000]))?;
        }
        for _ in 0..16 {
            let Some((row, g, account, device, sealed, tries, invited)) = db(conn
                .query_row(
                    "SELECT rowid,g,account,device,wire,tries,EXISTS(SELECT 1 FROM pg1_invites i
                        WHERE i.g=l.g AND i.device=l.device AND i.wire=x'')
                     FROM pg1_late l WHERE next<=?1 AND NOT EXISTS(SELECT 1 FROM pg1_late o
                        WHERE o.g=l.g AND o.device=l.device AND o.rowid<l.rowid)
                     ORDER BY rowid LIMIT 1",
                    [now_ms()],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, Id>(1)?,
                            r.get::<_, Id>(2)?,
                            r.get::<_, Id>(3)?,
                            r.get::<_, Vec<u8>>(4)?,
                            r.get::<_, u32>(5)?,
                            r.get::<_, bool>(6)?,
                        ))
                    },
                )
                .optional())?
            else {
                break;
            };
            if invited && !self.has_private_group(g)? {
                // This phone is out of the group itself, and invites nobody.
                let tx = db(conn.unchecked_transaction())?;
                forget_invitation(&tx, g, device)?;
                db(tx.commit())?;
                continue;
            }
            let answer = if invited && self.store.is_blocked(&account)? {
                Answer::Refused
            } else {
                self.hand_to(account, device, &sealed).await?
            };
            if answer == Answer::Taken {
                let tx = db(conn.unchecked_transaction())?;
                db(tx.execute("DELETE FROM pg1_late WHERE rowid=?1", [row]))?;
                db(tx.execute(
                    "UPDATE pg1_late SET next=0,tries=0 WHERE device=?1",
                    [device],
                ))?;
                db(tx.execute(
                    "DELETE FROM pg1_invites WHERE g=?1 AND device=?2 AND wire=x''",
                    params![g, device],
                ))?;
                db(tx.commit())?;
                if invited {
                    self.private_event(crate::messenger::Received::GroupUpdated {
                        group: g,
                        title: String::new(),
                    });
                }
            } else {
                let tries = tries.saturating_add(1);
                db(conn.execute(
                    "UPDATE pg1_late SET tries=?2,next=?3 WHERE rowid=?1",
                    params![row, tries, now_ms() + late_wait(tries)],
                ))?;
            }
        }
        Ok(())
    }

    /// `account` may take what it couldn't before: it has accepted this one. Answers whether
    /// anything waits for it.
    pub(crate) fn late_due(&self, account: &Id) -> Result<bool> {
        super::tables(&self.store)?;
        db(self.store.db_ref().execute(
            "UPDATE pg1_late SET next=0,tries=0 WHERE account=?1",
            [account],
        ))
        .map(|n| n > 0)
    }

    /// Whether a packet that couldn't be taken goes again soon.
    pub(crate) fn late_soon(&self) -> Result<bool> {
        super::tables(&self.store)?;
        db(self.store.db_ref().query_row(
            "SELECT EXISTS(SELECT 1 FROM pg1_late WHERE tries<?1)",
            [LATE_SOON],
            |r| r.get(0),
        ))
    }

    /// If `record` is the change this phone planned, it is made: go on with what was saved.
    pub(super) fn own_change(&self, g: Id, record: &[u8]) -> Result<bool> {
        let planned: Option<[u8; 32]> = db(self
            .store
            .db_ref()
            .query_row(
                "SELECT echo FROM pg1_plan WHERE g=?1 AND request IS NOT NULL",
                [g],
                |r| r.get(0),
            )
            .optional())?;
        if planned != Some(sha256(&[record])) {
            return Ok(false);
        }
        let t = self.planned(g)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        let old = Checkpoint::load(g, &self.store)?;
        old.checkpoint.verify_echo(record)?;
        let view = Roster::verify(&t.state.group, |d, k| t.dir.resolve(d, k))?;
        let target = view.grant(self.local.device, t.state.checkpoint.public)?;
        // Save the registration with the winning checkpoint. Only the
        // originator registers a new handle, never a receiver or a rekey.
        if let Some(o) = &t.offer
            && Offer::load(&self.store, g)?.is_none_or(|prior| prior.link.handle != o.link.handle)
        {
            let mut registration = o.expires.to_be_bytes().to_vec();
            registration.extend(o.registration(g, t.state.checkpoint.rev, &t.keys)?);
            self.store
                .put_secret(&format!("pg1-register-{}", hex(&g)), &registration)?;
        }
        self.log_private_transition(&old, &view, self.local.account)?;
        admission::save(&self.store, &target, t.offer.as_ref())?;
        view.save_grant(&self.local, &t.keys, &self.store)?;
        t.state.checkpoint.save(&t.state.provider, &self.store)?;
        self.store.save_verified_directory(g, &t.dir)?;
        self.settle_group(&g)?;
        super::drop_dead(&tx, g, t.state.checkpoint.epoch)?;
        end_invitations(&tx, g, &t.dir)?;
        db(tx.execute("DELETE FROM pg1_packet WHERE g=?1", [g]))?;
        db(tx.execute(
            "UPDATE pg1_plan SET request=NULL,snapshot=NULL,directory=NULL,grant_data=NULL,
             recipe=NULL,welcome=NULL WHERE g=?1",
            [g],
        ))?;
        db(tx.commit())?;
        self.private_event(crate::messenger::Received::GroupUpdated {
            group: g,
            title: String::new(),
        });
        Ok(true)
    }

    /// The people being added were told a while ago, and may have stopped looking: tell them
    /// again, with the same invitation.
    async fn tell_newcomers_again(&mut self, g: Id) -> Result<()> {
        let told: Option<u64> = db(self.store.db_ref().query_row(
            "SELECT min(sent) FROM pg1_packet WHERE g=?1 AND newcomer AND sent>0",
            [g],
            |r| r.get(0),
        ))?;
        if told.is_none_or(|at| now_ms().saturating_sub(at) < FRESH) {
            return Ok(());
        }
        let t = self.planned(g)?;
        let packets = self.packets(g, &t, true).await?;
        self.seal_packets(g, packets, |_, tx| {
            db(tx.execute("DELETE FROM pg1_packet WHERE g=?1 AND newcomer", [g]))?;
            Ok(())
        })
    }

    /// Goes on with what is planned in `g`: hand out, then change. Whatever happens on the way,
    /// calling it again goes on from there.
    pub(super) async fn carry_out(&mut self, g: Id) -> Result<()> {
        for _ in 0..2 * PLACES {
            // A lost place takes two turns: reading what came first, and making ready again.
            let Some(plan) = self.plan(g)? else {
                return Ok(());
            };
            if plan.expires <= now_ms() / 1000 {
                self.drop_plan(g)?;
                return Err(Error::Verify);
            }
            let Some(request) = plan.request else {
                self.hand_out(g, false, plan.made).await?;
                return self.finish_plan(g).await;
            };
            let state = Checkpoint::load(g, &self.store)?;
            let cp = &state.checkpoint;
            if cp.epoch != plan.epoch {
                // Someone else changed the members first.
                self.drop_plan(g)?;
                return Err(Error::Server(409));
            }
            let next = cp.seq.checked_add(1).ok_or(Error::Verify)?;
            if next != plan.seq {
                match self.move_plan(g).await {
                    // It can't be made any more: a request that expired, or a link that ended.
                    Err(e @ (Error::Verify | Error::Malformed)) => {
                        self.drop_plan(g)?;
                        return Err(e);
                    }
                    other => other?,
                }
                continue;
            }
            self.hand_out(g, false, plan.made).await?;
            let key = access(&state.provider, &state.group)?;
            let adds: bool = db(self.store.db_ref().query_row(
                "SELECT EXISTS(SELECT 1 FROM pg1_packet WHERE g=?1 AND newcomer)",
                [g],
                |r| r.get(0),
            ))?;
            if adds {
                // Their packet is good for this place only, so look first.
                if self.place_taken(cp, next, &key).await? {
                    self.read_place(g, next).await?;
                    continue;
                }
                self.tell_newcomers_again(g).await?;
                self.hand_out(g, true, plan.made).await?;
            }
            let sent = Log(&self.net).offer(request).await;
            if self.place_taken(cp, next, &key).await? {
                self.read_place(g, next).await?;
                continue;
            }
            // Refused, although nothing can be read there: the group has moved on.
            if !sent? && self.empty_place(cp, &key, true, false).await? == Empty::Missed {
                self.drop_plan(g)?;
                return Err(Error::Verify);
            }
            return Err(Error::Network);
        }
        // The group is very busy. The outbox goes on.
        Err(Error::Network)
    }

    async fn place_taken(&self, cp: &Checkpoint, seq: u64, key: &Id) -> Result<bool> {
        let record = Log(&self.net).record(cp.group, cp.epoch, seq, key).await?;
        Ok(record.is_some())
    }

    /// Reads on from `place`, where something is: this phone's own change, or what came first.
    async fn read_place(&self, g: Id, place: u64) -> Result<()> {
        self.read_group(g).await?;
        if !self.has_private_group(g)? {
            return Err(Error::Verify); // removed meanwhile, and the plan went with the group
        }
        if Checkpoint::load(g, &self.store)?.checkpoint.seq < place {
            // A change of members by someone else that this phone can't follow yet.
            self.drop_plan(g)?;
            return Err(Error::Server(409));
        }
        Ok(())
    }

    /// The change is made, or the packets of a request are out: what is left, then forget it.
    async fn finish_plan(&self, g: Id) -> Result<()> {
        let marker = format!("pg1-register-{}", hex(&g));
        if let Some(wire) = self.store.secret(&marker)? {
            let mut r = Reader::new(&wire);
            if r.u64()? > now_ms() / 1000 {
                Log(&self.net).write(r.rest().to_vec()).await?;
            }
        }
        self.drop_plan(g)
    }
}
