//! The content relay end to end (D-0222, PROTOCOL §1.4): app -> outer TLS (the relay's
//! certificate) -> `CONNECT` -> TLS with the site, end to end -> the site. The relay reads only the
//! request line; it refuses what isn't a public site on port 443, and ends a tunnel at its byte
//! budget.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration test: failures should panic"
)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use songbird_proxy::config::{ContentLimits, Limits, Mode, ProxyConfig, TlsConfig};
use songbird_proxy::content::ContentRelay;
use songbird_proxy::relay::tls_acceptor;
use songbird_types::SecretRef;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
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

/// A TLS echo server standing in for a site.
async fn site(name: &str) -> (SocketAddr, CertificateDer<'static>) {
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
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut buf = vec![0u8; 16 * 1024];
                loop {
                    let n = tls.read(&mut buf).await.unwrap_or(0);
                    if n == 0 || tls.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                    let _ = tls.flush().await;
                }
            });
        }
    });
    (addr, der)
}

async fn relay(
    private: bool,
    content: ContentLimits,
) -> (SocketAddr, CertificateDer<'static>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let (der, cert_pem, key_pem) = cert("content.test");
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
        mode: Mode::Content,
        upstream: Vec::new(),
        limits: Limits::default(),
        content,
    };
    let acceptor = tls_acceptor(&config.tls).unwrap();
    let listener = TcpListener::bind(config.listen).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut relay = ContentRelay::new(config, acceptor);
    if private {
        relay = relay.reaching_private_addresses_for_tests();
    }
    tokio::spawn(Arc::new(relay).serve(listener, std::future::pending(), Duration::from_secs(1)));
    (addr, der, dir)
}

/// Opens the outer TLS and asks for `authority`; answers the status line and the stream.
async fn connect(
    relay: SocketAddr,
    root: CertificateDer<'static>,
    authority: String,
) -> (String, impl AsyncRead + AsyncWrite + Unpin) {
    let tcp = TcpStream::connect(relay).await.unwrap();
    let mut outer = client(root)
        .connect(ServerName::try_from("content.test").unwrap(), tcp)
        .await
        .unwrap();
    outer
        .write_all(format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    outer.flush().await.unwrap();
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if outer.read(&mut byte).await.unwrap() == 0 {
            break;
        }
        head.push(byte[0]);
    }
    let status = String::from_utf8(head).unwrap();
    (status.lines().next().unwrap_or_default().to_owned(), outer)
}

#[tokio::test]
async fn a_page_is_fetched_end_to_end_through_the_relay() {
    let (site, site_root) = site("news.example").await;
    let (px, px_root, _dir) = relay(true, ContentLimits::default()).await;
    let (status, outer) = connect(px, px_root, site.to_string()).await;
    assert_eq!(status, "HTTP/1.1 200 Connection Established");
    // TLS with the site, inside: the relay carries it and can't read it.
    let mut inner = client(site_root)
        .connect(ServerName::try_from("news.example").unwrap(), outer)
        .await
        .unwrap();
    inner.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    inner.flush().await.unwrap();
    let mut got = [0u8; 18];
    inner.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"GET / HTTP/1.1\r\n\r\n");
}

#[tokio::test]
async fn the_relay_reaches_public_sites_on_443_alone() {
    let (site, _) = site("news.example").await;
    let (px, root, _dir) = relay(false, ContentLimits::default()).await;
    for authority in [
        site.to_string(),           // an IP literal (and loopback)
        "localhost:443".into(),     // this machine by name
        "example.com:80".into(),    // another port
        "printer.local:443".into(), // the relay's network
    ] {
        let (status, _) = connect(px, root.clone(), authority.clone()).await;
        assert_eq!(status, "HTTP/1.1 403 Forbidden", "{authority}");
    }
    let (status, _) = connect(px, root.clone(), "not a request".into()).await;
    assert_eq!(status, "HTTP/1.1 400 Bad Request");
}

#[tokio::test]
async fn a_tunnel_ends_at_its_byte_budget() {
    let (site, site_root) = site("big.example").await;
    let budget = 64 * 1024;
    let (px, px_root, _dir) = relay(
        true,
        ContentLimits {
            max_tunnel_secs: 30,
            max_tunnel_bytes: budget,
        },
    )
    .await;
    let (status, outer) = connect(px, px_root, site.to_string()).await;
    assert_eq!(status, "HTTP/1.1 200 Connection Established");
    let mut inner = client(site_root)
        .connect(ServerName::try_from("big.example").unwrap(), outer)
        .await
        .unwrap();
    let (mut r, mut w) = tokio::io::split(&mut inner);
    let send = async {
        let chunk = vec![7u8; 16 * 1024];
        for _ in 0..32 {
            if w.write_all(&chunk).await.is_err() || w.flush().await.is_err() {
                break;
            }
        }
    };
    let recv = async {
        let mut total = 0u64;
        let mut buf = vec![0u8; 16 * 1024];
        while let Ok(n) = r.read(&mut buf).await {
            if n == 0 {
                break;
            }
            total += u64::try_from(n).unwrap();
        }
        total
    };
    let ((), echoed) =
        tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(send, recv) })
            .await
            .expect("the tunnel never ended");
    assert!(
        echoed < 512 * 1024,
        "the tunnel carried {echoed} bytes past its budget"
    );
}
