//! End to end: client -> outer TLS (proxy cert) -> inner TLS (upstream cert) -> upstream echo.
//! Proves the proxy relays an opaque TLS session it cannot read, and refuses unknown SNI.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::as_conversions,
    reason = "integration test: failures should panic"
)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use songbird_proxy::config::{ContentLimits, Limits, Mode, ProxyConfig, TlsConfig, Upstream};
use songbird_proxy::relay::{Relay, tls_acceptor};
use songbird_types::SecretRef;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

fn cert(name: &str) -> (CertificateDer<'static>, String, String) {
    let ck = rcgen::generate_simple_self_signed(vec![name.to_owned()]).unwrap();
    (
        ck.cert.der().clone(),
        ck.cert.pem(),
        ck.signing_key.serialize_pem(),
    )
}

fn client(root: CertificateDer<'static>) -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.add(root).unwrap();
    let cfg = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(cfg))
}

/// TLS echo server standing in for a Songbird edge.
async fn upstream(name: &str) -> (SocketAddr, CertificateDer<'static>) {
    let (der, _, key_pem) = cert(name);
    let key = rustls::pki_types::pem::PemObject::from_pem_slice(key_pem.as_bytes()).unwrap();
    let cfg = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![der.clone()], PrivateKeyDer::Pkcs8(key))
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(cfg));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let mut tls = acceptor.accept(tcp).await.unwrap();
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    let n = tls.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    tls.write_all(&buf[..n]).await.unwrap();
                    tls.flush().await.unwrap();
                }
            });
        }
    });
    (addr, der)
}

async fn proxy(
    up: SocketAddr,
    limits: Limits,
) -> (SocketAddr, CertificateDer<'static>, tempfile::TempDir) {
    proxy_pool(&[up], limits).await
}

async fn proxy_pool(
    targets: &[SocketAddr],
    limits: Limits,
) -> (SocketAddr, CertificateDer<'static>, tempfile::TempDir) {
    let upstream = targets
        .iter()
        .enumerate()
        .map(|(i, address)| Upstream {
            sni: if i == 0 {
                "edge.songbird.test"
            } else {
                "EDGE.songbird.test"
            }
            .into(),
            address: address.to_string(),
        })
        .collect();
    proxy_routes(upstream, limits).await
}

async fn proxy_routes(
    upstream: Vec<Upstream>,
    limits: Limits,
) -> (SocketAddr, CertificateDer<'static>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let (der, cert_pem, key_pem) = cert("proxy.test");
    let cert_path = dir.path().join("cert.pem");
    let key_path = dir.path().join("key.pem");
    std::fs::write(&cert_path, cert_pem).unwrap();
    std::fs::write(&key_path, key_pem).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let config = ProxyConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        tls: TlsConfig {
            cert: cert_path,
            key: SecretRef::File(key_path),
        },
        mode: Mode::Relay,
        upstream,
        limits,
        content: ContentLimits::default(),
    };
    let acceptor = tls_acceptor(&config.tls).unwrap();
    let listener = TcpListener::bind(config.listen).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let relay = Relay::new(config, acceptor);
    tokio::spawn(relay.serve(listener, std::future::pending(), Duration::from_secs(1)));
    (addr, der, dir)
}

#[tokio::test]
async fn relays_nested_tls_end_to_end() {
    let (up, up_root) = upstream("edge.songbird.test").await;
    let (px, px_root, _dir) = proxy(up, Limits::default()).await;

    let tcp = TcpStream::connect(px).await.unwrap();
    let outer = client(px_root)
        .connect(ServerName::try_from("proxy.test").unwrap(), tcp)
        .await
        .unwrap();
    let mut inner = client(up_root)
        .connect(ServerName::try_from("edge.songbird.test").unwrap(), outer)
        .await
        .unwrap();

    let payload: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let (mut r, mut w) = tokio::io::split(&mut inner);
    let send = async {
        w.write_all(&payload).await.unwrap();
        w.flush().await.unwrap();
    };
    let mut got = vec![0u8; payload.len()];
    let recv = r.read_exact(&mut got);
    let ((), res) = tokio::join!(send, recv);
    res.unwrap();
    assert_eq!(got, payload);
}

#[tokio::test]
async fn refuses_unknown_sni() {
    let (up, _) = upstream("edge.songbird.test").await;
    let (px, px_root, _dir) = proxy(up, Limits::default()).await;
    let (other_root, _, _) = cert("elsewhere.test");

    let tcp = TcpStream::connect(px).await.unwrap();
    let outer = client(px_root)
        .connect(ServerName::try_from("proxy.test").unwrap(), tcp)
        .await
        .unwrap();
    let r = client(other_root)
        .connect(ServerName::try_from("elsewhere.test").unwrap(), outer)
        .await;
    assert!(r.is_err(), "an open relay would have connected");
}

#[tokio::test]
async fn closes_silent_clients_after_handshake_timeout() {
    let (up, _) = upstream("edge.songbird.test").await;
    let limits = Limits {
        handshake_timeout_secs: 1,
        ..Limits::default()
    };
    let (px, _, _dir) = proxy(up, limits).await;
    let mut tcp = TcpStream::connect(px).await.unwrap();
    let mut buf = [0u8; 16];
    let n = tokio::time::timeout(Duration::from_secs(5), tcp.read(&mut buf))
        .await
        .unwrap();
    assert!(matches!(n, Ok(0) | Err(_)), "connection should be closed");
}

#[tokio::test]
async fn non_tls_probes_get_nothing() {
    let (up, _) = upstream("edge.songbird.test").await;
    let (px, _, _dir) = proxy(up, Limits::default()).await;
    let mut tcp = TcpStream::connect(px).await.unwrap();
    tcp.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    let mut buf = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), tcp.read_to_end(&mut buf))
        .await
        .unwrap();
    // rustls answers garbage with at most a TLS alert; never HTTP or upstream data.
    assert!(
        !buf.starts_with(b"HTTP"),
        "proxy answered a non-TLS probe with HTTP ({} bytes)",
        buf.len()
    );
}

#[test]
fn config_accepts_distinct_replicas_only_in_relay_mode() {
    let parse = |mode: &str, second: &str| {
        let config = format!(
            r#"
mode = "{mode}"
[tls]
cert = "/unused"
key = {{ file = "/unused" }}
[[upstream]]
sni = "edge.songbird.test"
address = "first.test:443"
[[upstream]]
sni = "EDGE.songbird.test"
address = "{second}"
"#
        );
        songbird_types::config::load_from_parts::<ProxyConfig, _>(
            &config,
            Vec::<(String, String)>::new(),
            "SONGBIRD_PROXY",
        )
    };
    assert!(parse("relay", "other.test:443").is_ok());
    assert!(parse("relay", "FIRST.TEST:443").is_err());
    assert!(parse("relay", "other.test:0").is_err());
    assert!(parse("content", "other.test:443").is_err());
}

async fn echo_via(
    px: SocketAddr,
    proxy_root: &CertificateDer<'static>,
    upstream_root: &CertificateDer<'static>,
) {
    tokio::time::timeout(Duration::from_secs(3), async {
        let tcp = TcpStream::connect(px).await.unwrap();
        let outer = client(proxy_root.clone())
            .connect(ServerName::try_from("proxy.test").unwrap(), tcp)
            .await
            .unwrap();
        // Trust only this particular backend's certificate, so this also
        // checks which server the relay actually selected.
        let mut inner = client(upstream_root.clone())
            .connect(ServerName::try_from("edge.songbird.test").unwrap(), outer)
            .await
            .unwrap();
        inner.write_all(b"hello").await.unwrap();
        inner.flush().await.unwrap();
        let mut got = [0; 5];
        inner.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"hello");
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn independent_relays_rotate_among_the_same_two_replicas() {
    let (a, root_a) = upstream("edge.songbird.test").await;
    let (b, root_b) = upstream("edge.songbird.test").await;
    let (first, cert1, _dir1) = proxy_pool(&[a, b], Limits::default()).await;
    let (second, cert2, _dir2) = proxy_pool(&[a, b], Limits::default()).await;
    echo_via(first, &cert1, &root_a).await;
    echo_via(second, &cert2, &root_a).await;
    echo_via(first, &cert1, &root_b).await;
    echo_via(second, &cert2, &root_b).await;
    echo_via(first, &cert1, &root_a).await;
}

#[tokio::test]
async fn an_unavailable_replica_falls_back_before_forwarding() {
    let down = tokio::net::TcpSocket::new_v4().unwrap();
    down.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let (up, root) = upstream("edge.songbird.test").await;
    let (proxy, cert, _dir) = proxy_pool(
        &[down.local_addr().unwrap(), up],
        Limits {
            connect_timeout_secs: 1,
            ..Limits::default()
        },
    )
    .await;
    echo_via(proxy, &cert, &root).await;
}

#[tokio::test]
async fn never_replays_forwarded_bytes_to_another_replica() {
    let a = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (px, root, _dir) = proxy_pool(
        &[a.local_addr().unwrap(), b.local_addr().unwrap()],
        Limits::default(),
    )
    .await;
    tokio::time::timeout(Duration::from_secs(3), async {
        let tcp = TcpStream::connect(px).await.unwrap();
        let mut outer = client(root)
            .connect(ServerName::try_from("proxy.test").unwrap(), tcp)
            .await
            .unwrap();
        let hello = songbird_proxy::sni::build_client_hello("edge.songbird.test", None);
        outer.write_all(&hello).await.unwrap();
        outer.flush().await.unwrap();
        let (mut first, _) = a.accept().await.unwrap();
        let mut got = vec![0; hello.len()];
        first.read_exact(&mut got).await.unwrap();
        assert_eq!(hello, got);
        drop(first);

        let mut byte = [0];
        tokio::select! {
            biased;
            _ = b.accept() => panic!("a second replica received the same stream"),
            result = outer.read(&mut byte) => assert!(matches!(result, Ok(0) | Err(_))),
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn failed_replicas_share_one_deadline_and_cannot_reach_another_service() {
    // Bind without listening. Depending on the OS this gives an immediate
    // refusal or a timeout. Neither may send a hello to the other service.
    let mut reserved = Vec::new();
    let mut targets = Vec::new();
    for _ in 0..4 {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        targets.push(Upstream {
            sni: "edge.songbird.test".into(),
            address: socket.local_addr().unwrap().to_string(),
        });
        reserved.push(socket);
    }
    let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
    targets.insert(
        1,
        Upstream {
            sni: "other.songbird.test".into(),
            address: other.local_addr().unwrap().to_string(),
        },
    );
    let (px, root, _dir) = proxy_routes(
        targets,
        Limits {
            connect_timeout_secs: 1,
            ..Limits::default()
        },
    )
    .await;
    let tcp = TcpStream::connect(px).await.unwrap();
    let mut outer = client(root)
        .connect(ServerName::try_from("proxy.test").unwrap(), tcp)
        .await
        .unwrap();
    let hello = songbird_proxy::sni::build_client_hello("edge.songbird.test", None);
    outer.write_all(&hello).await.unwrap();
    outer.flush().await.unwrap();
    let mut byte = [0];
    tokio::select! {
        biased;
        _ = other.accept() => panic!("cross-service fallback"),
        result = outer.read(&mut byte) => assert!(matches!(result, Ok(0) | Err(_))),
        () = tokio::time::sleep(Duration::from_secs(3)) => panic!("each replica got a new deadline"),
    }
}
