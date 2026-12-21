//! Reproducible, bounded failures between the two disposable test clients.
use super::*;

pub(super) trait Channel: Read + Write {
    fn break_connection(&mut self) -> io::Result<()>;
}
macro_rules! socket {
    ($c:ty) => {
        impl Channel for StreamOwned<$c, TcpStream> {
            fn break_connection(&mut self) -> io::Result<()> {
                self.sock.shutdown(std::net::Shutdown::Both)
            }
        }
    };
}
socket!(ServerConnection);
socket!(ClientConnection);

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    Staged,
    Partial,
    LostAck,
    OwnerAdd,
    HelperAdd,
    Remove,
}

fn reconnect<T: Channel>(
    link: &mut Link<'_, T>,
    helper: bool,
    open: &mut impl FnMut() -> Trial<T>,
) -> Trial<()> {
    if helper {
        link.io.break_connection()?;
    } else {
        // A timeout or receiving a complete frame is not an observed dropped socket.
        match link.recv() {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                ) => {}
            _ => return Err("expected interrupted TLS connection".into()),
        }
    }
    *link.io = open()?;
    Ok(())
}

fn run_case<T: Channel>(
    owner: bool,
    fault: Fault,
    open: &mut impl FnMut() -> Trial<T>,
) -> Trial<(usize, u64, u128)> {
    let mut conn = open()?;
    let mut s = Link {
        io: &mut conn,
        sent: 0,
        received: 0,
    };
    let (c, mut g) = if owner {
        let (c, mut g) = fixture(Policy::GROUP).live.remove(&0).unwrap();
        let kp = unpack(&c, &s.recv()?, 2)?;
        let (_, w, _) = g.add_members(&c.provider, &c.signer, &[package(&Client::new(1)), kp])?;
        g.merge_pending_commit(&c.provider)?;
        s.send(&w.tls_serialize_detached()?)?;
        s.send(&g.export_ratchet_tree().tls_serialize_detached()?)?;
        (c, g)
    } else {
        let c = Client::new(2);
        s.send(&package(&c).tls_serialize_detached()?)?;
        let g = c.join(&welcome(&s.recv()?)?, &s.recv()?);
        (c, g)
    };
    check(g.members().count() == 3 && g.epoch().as_u64() == 1)?;
    let start = Instant::now();
    let target = Client::new(3);
    let alternative = Client::new(4);
    let local_wins = matches!(fault, Fault::OwnerAdd | Fault::Remove);
    let race = local_wins || fault == Fault::HelperAdd;
    let interrupted = matches!(fault, Fault::Staged | Fault::Partial);
    let mut join = None;
    if owner {
        let kp = package(&target);
        check(
            opportunistic::select(&g, std::slice::from_ref(&kp), account, |_| true)
                == Some(LeafNodeIndex::new(2)),
        )?;
        s.send(&send_app(&c, &mut g, &kp.tls_serialize_detached()?)?)?;
        // The owner acts as a one-epoch sequencer in this fixture. Both
        // writers have staged before either can learn which commit won.
        let contender = if race {
            let (msg, w) = if fault == Fault::Remove {
                let (m, w, _) =
                    g.remove_members(&c.provider, &c.signer, &[LeafNodeIndex::new(1)])?;
                (m, w)
            } else {
                let (m, w, _) = g.add_members(&c.provider, &c.signer, &[package(&alternative)])?;
                (m, Some(w))
            };
            Some((msg.tls_serialize_detached()?, w))
        } else {
            None
        };
        if interrupted {
            reconnect(&mut s, false, open)?;
            // No second commit. Ask for the saved result in the original epoch.
            check(g.epoch().as_u64() == 1)?;
            s.send(&send_app(&c, &mut g, b"resume")?)?;
        }
        let remote = s.recv()?;
        let remote_welcome = s.recv()?;
        if local_wins {
            let (winner, w) = contender.unwrap();
            g.merge_pending_commit(&c.provider)?;
            s.send(&winner)?;
            check(message(&c, &mut g, &remote, 2).is_err())?;
            if let Some(w) = w {
                join = Some((&alternative, w));
            }
        } else {
            accept(&c, &mut g, &remote, 2, Some(&kp))?;
            if let Some((loser, _)) = contender {
                // Both candidates crossed the wire. The stale loser must be refused.
                s.send(&loser)?;
            }
            join = Some((&target, welcome(&remote_welcome)?));
            s.send(b"chosen")?;
        }
        if fault == Fault::LostAck {
            reconnect(&mut s, false, open)?;
        }
    } else {
        let kp = unpack(&c, &app(&c, &mut g, &s.recv()?, 0)?, 3)?;
        check(
            opportunistic::select(&g, std::slice::from_ref(&kp), account, |_| false)
                == Some(g.own_leaf_index()),
        )?;
        let (msg, w, _) = g.add_members(&c.provider, &c.signer, &[kp])?;
        let saved = msg.tls_serialize_detached()?;
        if interrupted {
            if fault == Fault::Partial {
                s.io.write_all(&(saved.len() as u32).to_be_bytes())?;
                s.io.write_all(&saved[..saved.len() / 2])?;
                s.io.flush()?;
            }
            reconnect(&mut s, true, open)?;
            check(g.pending_commit().is_some() && app(&c, &mut g, &s.recv()?, 0)? == b"resume")?;
        }
        s.send(&saved)?;
        s.send(&w.tls_serialize_detached()?)?;
        if local_wins {
            let bytes = s.recv()?;
            let ProcessedMessageContent::StagedCommitMessage(m) = message(&c, &mut g, &bytes, 0)?
            else {
                return Err("expected winner".into());
            };
            check(m.queued_proposals().count() == 1)?;
            if fault == Fault::Remove {
                check(
                    m.remove_proposals()
                        .next()
                        .is_some_and(|p| p.remove_proposal().removed().u32() == 1),
                )?;
            } else {
                check(m.add_proposals().count() == 1)?;
            }
            g.merge_staged_commit(&c.provider, *m)?;
        } else {
            let loser = if race { Some(s.recv()?) } else { None };
            check(s.recv()? == b"chosen")?;
            g.merge_pending_commit(&c.provider)?;
            if let Some(bytes) = loser {
                check(message(&c, &mut g, &bytes, 0).is_err())?;
            }
            if fault == Fault::LostAck {
                reconnect(&mut s, true, open)?;
            }
        }
    }
    let want: Vec<usize> = match fault {
        Fault::Remove => vec![0, 2],
        Fault::OwnerAdd => vec![0, 1, 2, 4],
        _ => vec![0, 1, 2, 3],
    };
    let roster: Vec<_> = g
        .members()
        .map(|m| m.credential.serialized_content().to_vec())
        .collect();
    check(
        roster
            == want
                .iter()
                .map(|&i| (i as u128).to_be_bytes().to_vec())
                .collect::<Vec<_>>(),
    )?;
    check(g.epoch().as_u64() == 2 && g.pending_commit().is_none())?;
    if owner {
        check(app(&c, &mut g, &s.recv()?, 2)? == b"confirmed")?;
        if let Some((new, w)) = join {
            let joined = new.join(&w, &g.export_ratchet_tree().tls_serialize_detached()?);
            agree(&c, &g, new, &joined, want.len());
        }
        s.send(&send_app(&c, &mut g, b"complete")?)?;
    } else {
        s.send(&send_app(&c, &mut g, b"confirmed")?)?;
        check(app(&c, &mut g, &s.recv()?, 0)? == b"complete")?;
    }
    Ok((want.len(), g.epoch().as_u64(), start.elapsed().as_micros()))
}

fn failures<T: Channel>(sim: bool, mut open: impl FnMut() -> Trial<T>) -> Trial<String> {
    let mut out = String::from("owner,case,members,epoch,elapsed_us\n");
    for sim_owner in [false, true] {
        let who = if sim_owner { "sim" } else { "phone" };
        for (f, name) in [
            (Fault::Staged, "staged"),
            (Fault::Partial, "partial"),
            (Fault::LostAck, "lost_ack"),
            (Fault::OwnerAdd, "owner_add"),
            (Fault::HelperAdd, "helper_add"),
            (Fault::Remove, "remove"),
        ] {
            let (n, e, t) = run_case(sim == sim_owner, f, &mut open)?;
            writeln!(out, "{who},{name},{n},{e},{t}")?;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_sides_agree_after_interruptions_and_epoch_races() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let a = identity().unwrap();
        let b = identity().unwrap();
        let a_cert = a.cert.der().to_vec();
        let b_cert = b.cert.der().to_vec();
        let server = std::thread::spawn(move || {
            failures(true, || {
                server_stream(listener.accept()?.0, &a, b_cert.clone())
            })
            .unwrap()
        });
        let phone = failures(false, || {
            client_stream(TcpStream::connect(addr)?, &b, a_cert.clone())
        })
        .unwrap();
        let remote = server.join().unwrap();
        assert_eq!(phone.lines().count(), 13);
        assert_eq!(remote.lines().count(), 13);
        for (a, b) in phone.lines().zip(remote.lines()) {
            assert_eq!(a.rsplit_once(',').unwrap().0, b.rsplit_once(',').unwrap().0);
        }
    }
}

#[cfg(target_os = "ios")]
pub(super) fn run<T: Channel>(sim: bool, mut open: impl FnMut() -> Trial<T>) -> Trial<()> {
    let dir = crate::meter_dir()?;
    std::fs::write(
        dir.join("live-status"),
        "Testing disconnections and competing commits",
    )?;
    let result = failures(sim, &mut open)?;
    std::fs::write(dir.join("faults.csv"), result)?;
    let mut io = open()?;
    let mut out = String::from(
        "round,size,owner,case,delegated,add_bytes,update_bytes,exchange_bytes,elapsed_us,sent,received\n",
    );
    for round in 1..=5 {
        std::fs::write(
            dir.join("live-status"),
            format!("Group size test · {round} of 5"),
        )?;
        let mut sizes = [
            8, 9, 10, 11, 12, 16, 17, 18, 24, 32, 33, 34, 48, 64, 65, 66, 96, 128,
        ];
        if round % 2 == 0 {
            sizes.reverse();
        }
        for n in sizes {
            for sim_owner in [false, true] {
                for attempt in 0..2 {
                    let (case, label) = if (round + attempt + n) % 2 == 0 {
                        (Case::Ready, "ready")
                    } else {
                        (Case::Decline, "decline")
                    };
                    let mut link = Link {
                        io: &mut io,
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
                        "{round},{n},{who},{label},{},{},{},{},{},{},{}",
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
        std::fs::write(dir.join("cutoff.csv"), &out)?;
    }
    Ok(())
}
