//! Loopback-only checks for the FFI fixture. No compose services required.
#![allow(clippy::unwrap_used, reason = "test fixtures")]

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

#[allow(
    clippy::too_many_lines,
    reason = "common includes three complete server configurations"
)]
mod common;

async fn probe(response: &'static [u8]) -> bool {
    // A listener held for another test accepts TCP but is not our service.
    let public = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, public.local_addr().unwrap().port());
    let admin = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let admin_port = admin.local_addr().unwrap().port();
    let reply = tokio::spawn(async move {
        let (mut client, _) = admin.accept().await.unwrap();
        let expected = b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        let mut request = vec![0; expected.len()];
        client.read_exact(&mut request).await.unwrap();
        assert_eq!(request, expected);
        client.write_all(response).await.unwrap();
    });
    let ready = common::service_ready(address, admin_port).await;
    tokio::time::timeout(Duration::from_secs(5), reply)
        .await
        .unwrap()
        .unwrap();
    ready
}

#[tokio::test]
async fn accepting_tcp_is_not_sufficient_for_fixture_readiness() {
    assert!(!probe(b"HTTP/1.1 503 Service Unavailable\r\n\r\nnot ready\n").await);
    assert!(!probe(b"HTTP/1.1 200 OK\r\n\r\nok\n").await);
    assert!(probe(b"HTTP/1.1 200 OK\r\ncontent-length: 6\r\n\r\nready\n").await);
}

#[tokio::test]
async fn a_silent_listener_cannot_stall_the_startup_loop() {
    let held = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = held.local_addr().unwrap().port();
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let probe = common::service_ready(address, port);
    assert!(
        !tokio::time::timeout(Duration::from_secs(5), probe)
            .await
            .unwrap()
    );
}
