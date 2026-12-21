//! Two independent benchmark clients. No network entry point in the shipping app.
use super::*;
#[cfg(all(target_os = "ios", feature = "log-meter"))]
mod reads;
mod study;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};
use songbird_app_core::mls::Role;
use std::sync::Arc;

type Trial<T> = Result<T, Box<dyn std::error::Error>>;
const NAME: &str = "groupbench.test";
const MAX: usize = 4 << 20;
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::from(io::ErrorKind::InvalidData))
    }
}
fn identity() -> Trial<rcgen::CertifiedKey<rcgen::KeyPair>> {
    Ok(rcgen::generate_simple_self_signed(vec![NAME.to_owned()])?)
}
fn roots(peer: Vec<u8>) -> Trial<RootCertStore> {
    let mut store = RootCertStore::empty();
    store.add(CertificateDer::from(peer))?;
    Ok(store)
}
fn configure(s: &TcpStream) -> io::Result<()> {
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    s.set_write_timeout(Some(Duration::from_secs(30)))
}
fn server_stream(
    s: TcpStream,
    local: &rcgen::CertifiedKey<rcgen::KeyPair>,
    peer: Vec<u8>,
) -> Trial<StreamOwned<ServerConnection, TcpStream>> {
    configure(&s)?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
        Arc::new(roots(peer)?),
        provider.clone(),
    )
    .build()?;
    let cfg = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![local.cert.der().clone()],
            PrivatePkcs8KeyDer::from(local.signing_key.serialize_der()).into(),
        )?;
    Ok(StreamOwned::new(ServerConnection::new(Arc::new(cfg))?, s))
}
fn client_stream(
    s: TcpStream,
    local: &rcgen::CertifiedKey<rcgen::KeyPair>,
    peer: Vec<u8>,
) -> Trial<StreamOwned<ClientConnection, TcpStream>> {
    configure(&s)?;
    let cfg = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_root_certificates(roots(peer)?)
    .with_client_auth_cert(
        vec![local.cert.der().clone()],
        PrivatePkcs8KeyDer::from(local.signing_key.serialize_der()).into(),
    )?;
    Ok(StreamOwned::new(
        ClientConnection::new(Arc::new(cfg), NAME.try_into()?)?,
        s,
    ))
}

fn read_frame(s: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut head = [0; 4];
    s.read_exact(&mut head)?;
    let len = u32::from_be_bytes(head) as usize;
    check((1..=MAX).contains(&len))?;
    let mut buf = vec![0; len];
    s.read_exact(&mut buf)?;
    Ok(buf)
}

struct Link<'a, T> {
    io: &'a mut T,
    sent: usize,
    received: usize,
}
impl<T: Read + Write> Link<'_, T> {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        check((1..=MAX).contains(&bytes.len()))?;
        self.io.write_all(&(bytes.len() as u32).to_be_bytes())?;
        self.io.write_all(bytes)?;
        self.io.flush()?;
        self.sent += bytes.len() + 4;
        Ok(())
    }
    fn recv(&mut self) -> io::Result<Vec<u8>> {
        let b = read_frame(self.io)?;
        self.received += b.len() + 4;
        Ok(b)
    }
}

fn unpack(c: &Client, bytes: &[u8], slot: usize) -> Trial<KeyPackage> {
    let kp = KeyPackageIn::tls_deserialize_exact(bytes)?
        .validate(c.provider.crypto(), ProtocolVersion::Mls10)?;
    check(
        kp.ciphersuite() == GROUP_CIPHERSUITE
            && kp.leaf_node().credential().serialized_content() == (slot as u128).to_be_bytes(),
    )?;
    Ok(kp)
}

fn welcome(bytes: &[u8]) -> Trial<MlsMessageOut> {
    let MlsMessageBodyIn::Welcome(w) = MlsMessageIn::tls_deserialize_exact(bytes)?.extract() else {
        return Err("expected welcome".into());
    };
    Ok(MlsMessageOut::from_welcome(w, ProtocolVersion::Mls10))
}

fn message(
    c: &Client,
    g: &mut MlsGroup,
    bytes: &[u8],
    sender: usize,
) -> Trial<ProcessedMessageContent> {
    let m = MlsMessageIn::tls_deserialize_exact(bytes)?;
    check(m.wire_format() == WireFormat::PrivateMessage)?;
    let processed = g.process_message(&c.provider, m.try_into_protocol_message()?)?;
    check(processed.sender() == &Sender::Member(LeafNodeIndex::new(sender as u32)))?;
    Ok(processed.into_content())
}

fn send_app(c: &Client, g: &mut MlsGroup, payload: &[u8]) -> Trial<Vec<u8>> {
    Ok(g.create_message(&c.provider, &c.signer, payload)?
        .tls_serialize_detached()?)
}
fn app(c: &Client, g: &mut MlsGroup, bytes: &[u8], sender: usize) -> Trial<Vec<u8>> {
    let ProcessedMessageContent::ApplicationMessage(m) = message(c, g, bytes, sender)? else {
        return Err("expected application".into());
    };
    Ok(m.into_bytes())
}
fn accept(
    c: &Client,
    g: &mut MlsGroup,
    bytes: &[u8],
    sender: usize,
    expected: Option<&KeyPackage>,
) -> Trial<()> {
    let ProcessedMessageContent::StagedCommitMessage(m) = message(c, g, bytes, sender)? else {
        return Err("expected commit".into());
    };
    check(
        m.queued_proposals().count() == usize::from(expected.is_some())
            && m.update_path_leaf_node().is_some(),
    )?;
    if let Some(kp) = expected {
        check(
            m.add_proposals()
                .next()
                .is_some_and(|p| p.add_proposal().key_package() == kp),
        )?;
    }
    g.merge_staged_commit(&c.provider, *m)?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Ready,
    Decline,
    Restricted,
}
struct Stats {
    delegated: bool,
    commit: usize,
    update: usize,
    coordination: usize,
    elapsed: u128,
}

fn owner(s: &mut Link<'_, impl Read + Write>, n: usize, case: Case) -> Trial<Stats> {
    let mut policy = Policy::GROUP;
    if case == Case::Restricted {
        policy.add = Role::Admin;
    }
    let (a, mut g) = fixture(policy).live.remove(&0).unwrap();
    let peer = n - 2;
    let mut initial: Vec<_> = (1..peer).map(|i| package(&Client::new(i))).collect();
    initial.push(unpack(&a, &s.recv()?, peer)?);
    let (_, w, _) = g.add_members(&a.provider, &a.signer, &initial)?;
    g.merge_pending_commit(&a.provider)?;
    s.send(&w.tls_serialize_detached()?)?;
    s.send(&g.export_ratchet_tree().tls_serialize_detached()?)?;
    let new = Client::new(n - 1);
    let kp = package(&new);
    let offer = app(&a, &mut g, &s.recv()?, peer)?;
    check(offer == [u8::from(case != Case::Decline)])?;
    let before = s.sent + s.received;
    let start = Instant::now();
    let selected = opportunistic::select(&g, std::slice::from_ref(&kp), account, |i| {
        i.u32() as usize == peer && offer == [1]
    })
    .ok_or("selection")?;
    let delegated = selected != g.own_leaf_index();
    check(delegated == (case == Case::Ready))?;
    let (commit, w) = if delegated {
        // One request bound to the current MLS epoch. No retry after dispatch.
        s.send(&send_app(&a, &mut g, &kp.tls_serialize_detached()?)?)?;
        let commit = s.recv()?;
        accept(&a, &mut g, &commit, peer, Some(&kp))?;
        (commit, welcome(&s.recv()?)?)
    } else {
        let (commit, w, _) = g.add_members(&a.provider, &a.signer, std::slice::from_ref(&kp))?;
        g.merge_pending_commit(&a.provider)?;
        let bytes = commit.tls_serialize_detached()?;
        s.send(&bytes)?;
        (bytes, w)
    };
    check(app(&a, &mut g, &s.recv()?, peer)? == b"added")?;
    let elapsed = start.elapsed().as_micros();
    let coordination = s.sent + s.received - before;
    let mut joined = new.join(&w, &g.export_ratchet_tree().tls_serialize_detached()?);
    agree(&a, &g, &new, &joined, n);
    let update = g
        .self_update(&a.provider, &a.signer, LeafNodeParameters::default())?
        .commit()
        .tls_serialize_detached()?;
    g.merge_pending_commit(&a.provider)?;
    new.receive(&mut joined, &update, ContentType::Commit);
    s.send(&update)?;
    let ack = s.recv()?;
    check(
        app(&a, &mut g, &ack, peer)? == b"synced"
            && app(&new, &mut joined, &ack, peer)? == b"synced",
    )?;
    agree(&a, &g, &new, &joined, n);
    Ok(Stats {
        delegated,
        commit: commit.len(),
        update: update.len(),
        coordination,
        elapsed,
    })
}

fn helper(s: &mut Link<'_, impl Read + Write>, n: usize, case: Case) -> Trial<Stats> {
    let b = Client::new(n - 2);
    s.send(&package(&b).tls_serialize_detached()?)?;
    let mut g = b.join(&welcome(&s.recv()?)?, &s.recv()?);
    check(g.own_leaf_index().u32() as usize == n - 2 && g.members().count() == n - 1)?;
    let roles = songbird_groups::ds::roles_in(g.extensions())?;
    check(
        roles
            == Roles::new(
                AccountId::from_bytes([0; 16]),
                Policy {
                    add: if case == Case::Restricted {
                        Role::Admin
                    } else {
                        Role::Member
                    },
                    ..Policy::GROUP
                },
            ),
    )?;
    s.send(&send_app(&b, &mut g, &[u8::from(case != Case::Decline)])?)?;
    let before = s.sent + s.received;
    let start = Instant::now();
    let bytes = s.recv()?;
    let delegated = case == Case::Ready;
    let commit = if delegated {
        let kp = unpack(&b, &app(&b, &mut g, &bytes, 0)?, n - 1)?;
        check(
            opportunistic::select(&g, std::slice::from_ref(&kp), account, |_| false)
                == Some(g.own_leaf_index()),
        )?;
        let (m, w, _) = g.add_members(&b.provider, &b.signer, &[kp])?;
        g.merge_pending_commit(&b.provider)?;
        let wire = m.tls_serialize_detached()?;
        s.send(&wire)?;
        s.send(&w.tls_serialize_detached()?)?;
        wire.len()
    } else {
        let ProcessedMessageContent::StagedCommitMessage(m) = message(&b, &mut g, &bytes, 0)?
        else {
            return Err("expected local commit".into());
        };
        check(
            m.queued_proposals().count() == 1
                && m.add_proposals().count() == 1
                && m.update_path_leaf_node().is_some(),
        )?;
        g.merge_staged_commit(&b.provider, *m)?;
        bytes.len()
    };
    check(
        g.members().count() == n
            && g.members().any(|m| {
                m.index.u32() as usize == n - 1
                    && m.credential.serialized_content() == ((n - 1) as u128).to_be_bytes()
            }),
    )?;
    s.send(&send_app(&b, &mut g, b"added")?)?;
    let elapsed = start.elapsed().as_micros();
    let coordination = s.sent + s.received - before;
    let update = s.recv()?;
    accept(&b, &mut g, &update, 0, None)?;
    s.send(&send_app(&b, &mut g, b"synced")?)?;
    Ok(Stats {
        delegated,
        commit,
        update: update.len(),
        coordination,
        elapsed,
    })
}

fn exercise(io: &mut (impl Read + Write), sim: bool, sizes: &[usize]) -> Trial<String> {
    let mut out = String::from(
        "size,owner,case,delegated,add_bytes,update_bytes,exchange_bytes,elapsed_us,sent,received\n",
    );
    for &n in sizes {
        for sim_owner in [false, true] {
            for (case, label) in [
                (Case::Decline, "decline"),
                (Case::Restricted, "restricted"),
                (Case::Ready, "ready"),
            ] {
                let mut link = Link {
                    io,
                    sent: 0,
                    received: 0,
                };
                let r = if sim == sim_owner {
                    owner(&mut link, n, case)?
                } else {
                    helper(&mut link, n, case)?
                };
                let who = if sim_owner { "sim" } else { "phone" };
                writeln!(
                    out,
                    "{n},{who},{label},{},{},{},{},{},{},{}",
                    u8::from(r.delegated),
                    r.commit,
                    r.update,
                    r.coordination,
                    r.elapsed,
                    link.sent,
                    link.received
                )?;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_frames_reject_oversize_and_truncation() {
        for bytes in [vec![0xff; 4], vec![0; 4], vec![0, 0, 0, 2, 1]] {
            assert!(read_frame(&mut &bytes[..]).is_err());
        }
    }

    #[test]
    fn independent_members_complete_both_directions() {
        let a = identity().unwrap();
        let b = identity().unwrap();
        let a_cert = a.cert.der().to_vec();
        let b_cert = b.cert.der().to_vec();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let socket = listener.accept().unwrap().0;
            let mut s = server_stream(socket, &a, b_cert).unwrap();
            exercise(&mut s, true, &[8, 128]).unwrap()
        });
        let mut c = client_stream(TcpStream::connect(addr).unwrap(), &b, a_cert).unwrap();
        let phone = exercise(&mut c, false, &[8, 128]).unwrap();
        let sim = server.join().unwrap();
        assert_eq!(phone.lines().count(), 13);
        assert_eq!(sim.lines().count(), 13);
    }
}

#[cfg(target_os = "ios")]
pub fn run(mode: u32) -> Trial<()> {
    use std::{fs, net::SocketAddrV4, thread::sleep};
    let dir = crate::meter_dir()?;
    let status = |state: &str| fs::write(dir.join("live-status"), state);
    let addr: SocketAddrV4 = fs::read_to_string(dir.join("live-address"))?.parse()?;
    check(addr.ip().is_private() && addr.port() >= 1024)?;
    let local = identity()?;
    let pin = dir.join("peer.der");
    for name in [
        "peer.der",
        "live.csv",
        "local.der",
        "faults.csv",
        "cutoff.csv",
        "reads.csv",
    ] {
        let path = dir.join(name);
        if path.exists() {
            fs::remove_file(path)?;
        }
    }
    fs::write(dir.join("local.der"), local.cert.der().as_ref())?;
    status("Waiting for peer certificate")?;
    let start = Instant::now();
    let timeout = Duration::from_secs(240);
    while !pin.exists() && start.elapsed() < timeout {
        sleep(Duration::from_millis(150));
    }
    sleep(Duration::from_millis(300));
    check(fs::metadata(&pin)?.len() <= 2048)?;
    let peer = fs::read(&pin)?;
    fs::remove_file(pin)?;
    #[cfg(feature = "log-meter")]
    if mode == 3 {
        return reads::run(addr, peer);
    }
    let sizes = [8, 128, 1024];
    let out = if cfg!(target_abi = "sim") {
        status("Starting simulator listener")?;
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        status("Waiting for iPhone")?;
        let open = || -> Trial<_> {
            let socket = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && start.elapsed() < timeout =>
                    {
                        sleep(Duration::from_millis(100))
                    }
                    Err(e) => return Err(e.into()),
                }
            };

            socket.set_nonblocking(false)?;
            server_stream(socket, &local, peer.clone())
        };
        if mode == 2 {
            return study::run(true, open);
        }
        status("Checking encrypted additions")?;
        exercise(&mut open()?, true, &sizes)?
    } else {
        status("Connecting to simulator")?;
        let open = || -> Trial<_> {
            let socket = loop {
                match TcpStream::connect_timeout(&addr.into(), Duration::from_secs(4)) {
                    Ok(s) => break s,
                    Err(_) if start.elapsed() < timeout => sleep(Duration::from_millis(800)),
                    Err(e) => return Err(e.into()),
                }
            };
            client_stream(socket, &local, peer.clone())
        };
        if mode == 2 {
            return study::run(false, open);
        }
        status("Checking encrypted additions")?;
        exercise(&mut open()?, false, &sizes)?
    };
    fs::write(dir.join("live.csv"), out)?;
    status("All 18 live checks passed")?;
    Ok(())
}

#[cfg(test)]
mod sweep {
    use super::*;
    #[test]
    #[ignore = "exhaustive local size study"]
    fn intermediate() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut s = listener.accept().unwrap().0;
            configure(&s).unwrap();
            exercise(&mut s, true, &(8..=128).collect::<Vec<_>>()).unwrap()
        });
        let mut c = TcpStream::connect(addr).unwrap();
        configure(&c).unwrap();
        let phone = exercise(&mut c, false, &(8..=128).collect::<Vec<_>>()).unwrap();
        let remote = server.join().unwrap();
        assert_eq!(phone.lines().count(), 727);
        assert_eq!(remote.lines().count(), 727);
        std::fs::write("target/sweep.csv", phone).unwrap();
    }
}
