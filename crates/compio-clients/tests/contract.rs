#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test assertions"
)]

use redis::{Value, cmd};
use songbird_compio_clients::{
    Endpoint, Error,
    cluster::{Cluster, slot},
    valkey::{Client, Manager},
};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

fn server(f: impl FnOnce(TcpListener) + Send + 'static) -> (SocketAddr, thread::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    (addr, thread::spawn(move || f(l)))
}

fn accept(l: &TcpListener) -> BufReader<TcpStream> {
    let s = l.accept().unwrap().0;
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    BufReader::new(s)
}

fn line(s: &mut BufReader<TcpStream>) -> String {
    let mut line = String::new();
    s.read_line(&mut line).unwrap();
    line
}

fn read_cmd(s: &mut BufReader<TcpStream>) -> Vec<Vec<u8>> {
    let n: usize = line(s).trim().trim_start_matches('*').parse().unwrap();
    (0..n)
        .map(|_| {
            let n: usize = line(s).trim().trim_start_matches('$').parse().unwrap();
            let mut b = vec![0; n + 2];
            s.read_exact(&mut b).unwrap();
            b.truncate(n);
            b
        })
        .collect()
}

fn run(f: impl Future<Output = ()>) {
    compio::runtime::Runtime::new().unwrap().block_on(async {
        compio::time::timeout(Duration::from_secs(5), f)
            .await
            .unwrap();
    });
}

fn local(addr: SocketAddr) -> Endpoint {
    Endpoint::loopback(addr).unwrap()
}

#[test]
fn slot_vectors_and_plaintext_scope() {
    assert_eq!(slot(b"123456789"), 0x31c3);
    assert_eq!(slot(b"a{foo}c"), 12182);
    assert_eq!(slot(b"{foo}"), slot(b"foo"));
    assert_ne!(slot(b"x{}foo"), slot(b"foo"));
    assert!(Endpoint::loopback("192.0.2.1:1234".parse().unwrap()).is_err());
}

#[test]
fn pipeline_preserves_order_errors_and_binary() {
    let (a, t) = server(|l| {
        let mut s = accept(&l);
        for _ in 0..3 {
            read_cmd(&mut s);
        }
        s.get_mut().write_all(b"$4\r\nx\0").unwrap();
        s.get_mut()
            .write_all(b"\r\n\r\n-ERR example\r\n:5\r\n")
            .unwrap();
        read_cmd(&mut s);
        s.get_mut().write_all(b"+PONG\r\n").unwrap();
    });
    run(async {
        let mut c = Client::new(local(a), None);
        let replies = c
            .pipeline(&[cmd("PING"), cmd("PING"), cmd("PING")])
            .await
            .unwrap();
        assert_eq!(replies[0], Value::BulkString(b"x\0\r\n".to_vec()));
        assert!(matches!(replies[1], Value::ServerError(_)));
        assert_eq!(replies[2], Value::Int(5));
        assert_eq!(c.query::<String>(&cmd("PING")).await.unwrap(), "PONG");
    });
    t.join().unwrap();
}

#[test]
fn abort_discards_socket_and_never_replays_a_write() {
    let (a, t) = server(|l| {
        let mut s = accept(&l);
        assert_eq!(read_cmd(&mut s)[0], b"INCR");
        s.get_mut().write_all(b"$8\r\nold").unwrap();
        let mut next = accept(&l);
        assert_eq!(read_cmd(&mut next)[0], b"PING");
        next.get_mut().write_all(b"+PONG\r\n").unwrap();
    });
    run(async {
        let mut c = Client::new(local(a), None);
        let mut inc = cmd("INCR");
        inc.arg("a");
        assert!(
            compio::time::timeout(Duration::from_millis(100), c.query::<i64>(&inc))
                .await
                .is_err()
        );
        assert_eq!(c.query::<String>(&cmd("PING")).await.unwrap(), "PONG");
    });
    t.join().unwrap();
}

#[test]
fn bounded_manager_correlates_replies() {
    let (a, t) = server(|l| {
        let mut s = accept(&l);
        for i in 0..8 {
            read_cmd(&mut s);
            write!(s.get_mut(), ":{i}\r\n").unwrap();
        }
    });
    run(async {
        let c = Manager::start(Client::new(local(a), None), 8).unwrap();
        let jobs = (0..8).map(|_| c.query::<i64>(cmd("PING")));
        let r = futures_util::future::join_all(jobs).await;
        for (i, v) in r.into_iter().enumerate() {
            assert_eq!(v.unwrap(), i64::try_from(i).unwrap());
        }
    });
    t.join().unwrap();
}

#[test]
fn manager_rejects_excess_work_without_losing_accepted_call() {
    let (a, t) = server(|l| {
        let mut s = accept(&l);
        assert_eq!(read_cmd(&mut s)[0], b"PING");
        s.get_mut().write_all(b"+PONG\r\n").unwrap();
    });
    run(async {
        let c = Manager::start(Client::new(local(a), None), 1).unwrap();
        let mut first = std::pin::pin!(c.query::<String>(cmd("PING")));
        assert!(futures_util::poll!(&mut first).is_pending());
        assert_eq!(c.query::<String>(cmd("PING")).await, Err(Error::Busy));
        assert_eq!(first.await.unwrap(), "PONG");
    });
    t.join().unwrap();
}

#[test]
fn malformed_maps_leave_previous_primary_intact() {
    let (a, t) = server(|l| {
        let port = l.local_addr().unwrap().port();
        let mut s = accept(&l);
        let row = |end: u16| format!("*3\r\n:0\r\n:{end}\r\n*2\r\n$-1\r\n:{port}\r\n");
        for reply in [
            format!("*1\r\n{}", row(50)),
            format!("*2\r\n{}{}", row(50), row(16383)),
        ] {
            assert_eq!(read_cmd(&mut s)[0], b"CLUSTER");
            s.get_mut().write_all(reply.as_bytes()).unwrap();
        }
        assert_eq!(read_cmd(&mut s)[0], b"PING");
        s.get_mut().write_all(b"+PONG\r\n").unwrap();
    });
    run(async {
        let mut c = Cluster::new(vec![local(a)], None).unwrap();
        for _ in 0..2 {
            assert_eq!(c.refresh().await, Err(Error::Protocol));
        }
        assert_eq!(
            c.query::<String>(b"foo", &cmd("PING")).await.unwrap(),
            "PONG"
        );
    });
    t.join().unwrap();
}

#[test]
fn cluster_moved_cached_ask_temporary() {
    let (b, tb) = server(|l| {
        let mut s = accept(&l);
        assert_eq!(read_cmd(&mut s)[0], b"ASKING");
        read_cmd(&mut s);
        s.get_mut().write_all(b"+OK\r\n:1\r\n").unwrap();
        for n in 2..=3 {
            read_cmd(&mut s);
            write!(s.get_mut(), ":{n}\r\n").unwrap();
        }
    });
    let (a, ta) = server(move |l| {
        let mut s = accept(&l);
        for mode in ["ASK", "MOVED"] {
            read_cmd(&mut s);
            write!(s.get_mut(), "-{mode} 12182 {b}\r\n").unwrap();
        }
    });
    run(async {
        let mut c = Cluster::new(vec![local(a), local(b)], None).unwrap();
        for n in 1..=3 {
            assert_eq!(
                c.query::<i64>(b"foo", cmd("INCR").arg("foo"))
                    .await
                    .unwrap(),
                n
            );
        }
    });
    ta.join().unwrap();
    tb.join().unwrap();
}

#[test]
fn iggy_rejects_bad_frame_sizes_before_reading_any_body() {
    use iggy_binary_protocol::{HEADER_SIZE, ReplyHeader, read_size_field};
    use songbird_compio_clients::iggy;
    let (a, t) = server(|l| {
        for size in [255, u32::MAX] {
            let mut s = accept(&l);
            let mut header = [0; HEADER_SIZE];
            s.read_exact(&mut header).unwrap();
            let frame_len = usize::try_from(read_size_field(&header).unwrap()).unwrap();
            assert!((HEADER_SIZE..4096).contains(&frame_len));
            let mut body = vec![0; frame_len - HEADER_SIZE];
            s.read_exact(&mut body).unwrap();
            let reply = ReplyHeader {
                size,
                ..Default::default()
            };
            s.get_mut().write_all(bytemuck::bytes_of(&reply)).unwrap();
        }
    });
    run(async {
        for expected in [Error::Protocol, Error::Limit] {
            let result = iggy::Client::connect(&local(a), "test", "fixture".into()).await;
            assert_eq!(result.unwrap_err(), expected);
        }
    });
    t.join().unwrap();
}

#[test]
fn reject_state_changes_before_pipeline_dispatch() {
    let (a, t) = server(|l| {
        let mut s = accept(&l);
        assert_eq!(read_cmd(&mut s)[0], b"PING");
        s.get_mut().write_all(b"+PONG\r\n").unwrap();
    });
    run(async {
        let mut c = Client::new(local(a), None);
        for name in ["sUbScRiBe", "CLIENT", "HELLO", "Asking", "multi", "auth"] {
            assert_eq!(
                c.pipeline(&[cmd("INCR"), cmd(name)]).await,
                Err(Error::Invalid)
            );
        }
        assert_eq!(c.query::<String>(&cmd("PING")).await.unwrap(), "PONG");
    });
    t.join().unwrap();
}

#[test]
fn oversized_responses_rejected_before_body() {
    let (a, t) = server(|l| {
        for header in [b"$999999999\r\n".as_slice(), b"*999999999\r\n"] {
            let mut s = accept(&l);
            read_cmd(&mut s);
            s.get_mut().write_all(header).unwrap();
        }
    });
    run(async {
        let mut c = Client::new(local(a), None);
        for _ in 0..2 {
            assert!(matches!(
                c.query::<Value>(&cmd("PING")).await,
                Err(Error::Limit)
            ));
        }
    });
    t.join().unwrap();
}

#[test]
fn subscriptions_count_references_and_preserve_interleaved_messages() {
    use songbird_compio_clients::pubsub::{Mode, Subscriber};
    let (a, t) = server(|l| {
        let mut s = accept(&l);
        assert_eq!(read_cmd(&mut s)[0], b"SUBSCRIBE");
        s.get_mut()
            .write_all(b"*3\r\n$9\r\nsubscribe\r\n$1\r\nx\r\n:1\r\n")
            .unwrap();
        assert_eq!(read_cmd(&mut s)[0], b"UNSUBSCRIBE");
        s.get_mut().write_all(b"*3\r\n$7\r\nmessage\r\n$1\r\nx\r\n$3\r\na\0b\r\n*3\r\n$11\r\nunsubscribe\r\n$1\r\nx\r\n:0\r\n").unwrap();
    });
    run(async {
        let mut sub = Subscriber::connect(local(a), None, Mode::Classic)
            .await
            .unwrap();
        sub.subscribe(b"x").await.unwrap();
        sub.subscribe(b"x").await.unwrap();
        sub.unsubscribe(b"x").await.unwrap();
        sub.unsubscribe(b"x").await.unwrap();
        let m = sub.recv().await.unwrap();
        assert_eq!(m.channel, b"x");
        assert_eq!(m.payload, b"a\0b");
    });
    t.join().unwrap();
}

#[test]
fn refusing_an_unknown_cluster_target_does_not_change_ownership() {
    let (a, t) = server(|l| {
        let mut s = accept(&l);
        read_cmd(&mut s);
        s.get_mut()
            .write_all(b"-MOVED 12182 192.0.2.1:1234\r\n")
            .unwrap();
        read_cmd(&mut s);
        s.get_mut().write_all(b":1\r\n").unwrap();
    });
    run(async {
        let mut c = Cluster::new(vec![local(a)], None).unwrap();
        assert_eq!(
            c.query::<i64>(b"foo", cmd("INCR").arg("foo")).await,
            Err(Error::Redirect)
        );
        assert_eq!(
            c.query::<i64>(b"foo", cmd("INCR").arg("foo"))
                .await
                .unwrap(),
            1
        );
    });
    t.join().unwrap();
}

#[test]
fn batched_publish_matches_redis_rs_and_reuses_counts() {
    let (a, t) = server(|l| {
        let mut s = accept(&l);
        for _ in 0..2 {
            for payload in [b"hello".as_slice(), b"a\r\n\0"] {
                let bytes = cmd("PUBLISH").arg("room").arg(payload).get_packed_command();
                let mut input = vec![0; bytes.len()];
                s.read_exact(&mut input).unwrap();
                assert_eq!(input, bytes);
            }
            s.get_mut().write_all(b":2\r\n:3\r\n").unwrap();
        }
    });
    run(async {
        let mut c = Client::new(local(a), None);
        for _ in 0..2 {
            let counts = c
                .publish_batch(&[(b"room", b"hello"), (b"room", b"a\r\n\0")])
                .await
                .unwrap();
            assert_eq!(counts, [2, 3]);
        }
    });
    t.join().unwrap();
}

#[test]
fn tls_checks_name_and_never_downgrades() {
    use std::sync::Arc;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let rcgen::CertifiedKey { cert, signing_key } =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(signing_key.serialize_der());
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert.der().clone()).unwrap();
    let server_cfg = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::clone(&provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.der().clone()], key.into())
            .unwrap(),
    );
    let client_cfg = Arc::new(
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );
    let (a, t) = server(move |l| {
        for valid in [false, true] {
            let sock = accept(&l).into_inner();
            let conn = rustls::ServerConnection::new(server_cfg.clone()).unwrap();
            let mut s = rustls::StreamOwned::new(conn, sock);
            let mut bytes = [0u8; 14];
            if valid {
                s.read_exact(&mut bytes).unwrap();
                assert_eq!(&bytes, b"*1\r\n$4\r\nPING\r\n");
                s.write_all(b"+PONG\r\n").unwrap();
                s.flush().unwrap();
            } else {
                assert!(s.read_exact(&mut bytes).is_err());
            }
        }
    });
    run(async {
        let mut bad = Client::new(
            Endpoint::tls(a, "wrong.invalid".to_owned(), client_cfg.clone()).unwrap(),
            None,
        );
        assert!(bad.query::<String>(&cmd("PING")).await.is_err());
        let mut good = Client::new(
            Endpoint::tls(a, "localhost".to_owned(), client_cfg).unwrap(),
            None,
        );
        assert_eq!(good.query::<String>(&cmd("PING")).await.unwrap(), "PONG");
    });
    t.join().unwrap();
}
