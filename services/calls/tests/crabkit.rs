//! Run with deploy/crabkit/check.sh. An isolated SFU with synthetic keys, no media.
#![allow(
    clippy::unwrap_used,
    reason = "an unexpected answer must fail the probe"
)]

use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt as _;
use http_body_util::Empty;
use hyper::{Request, StatusCode};
use hyper_util::rt::TokioIo;
use livekit_protocol::{SignalResponse, TrackSource, signal_response::Message};
use prost::Message as _;
use sockudo_ws::WebSocketStream;
use songbird_calls::{Minter, Publish, RoomClient, RoomId};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};
use zeroize::Zeroizing;

const DEADLINE: Duration = Duration::from_secs(5);

async fn validate(endpoint: SocketAddrV4, token: &str) -> StatusCode {
    timeout(DEADLINE, async {
        let socket = TcpStream::connect(endpoint).await.unwrap();
        let (mut client, connection) = hyper::client::conn::http1::handshake(TokioIo::new(socket))
            .await
            .unwrap();
        tokio::spawn(connection);
        let req = Request::get("/rtc/validate?protocol=15")
            .header(hyper::header::HOST, endpoint.to_string())
            .header(hyper::header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Empty::<Bytes>::new())
            .unwrap();
        client.send_request(req).await.unwrap().status()
    })
    .await
    .unwrap()
}

async fn signal(endpoint: SocketAddrV4, token: &str) -> Option<WebSocketStream<TcpStream>> {
    timeout(DEADLINE, async {
        let tcp = TcpStream::connect(endpoint).await.unwrap();
        let client = sockudo_ws::client::WebSocketClient::<sockudo_ws::Http1>::new(
            sockudo_ws::Config::builder().build(),
        );
        let path = format!(
            "/rtc?access_token={token}&auto_subscribe=1&protocol=16&sdk=rust&version=0.0.0"
        );
        client
            .connect_raw(tcp, &endpoint.to_string(), &path, None)
            .await
            .ok()
            .map(|(socket, _)| socket)
    })
    .await
    .unwrap()
}

// Same signalling-only join as calls. No media or external participant.
#[allow(
    clippy::manual_assert_eq,
    reason = "a failed match must not print room or participant names"
)]
async fn join(
    endpoint: SocketAddrV4,
    token: &str,
    room: &RoomId,
    identity: &str,
    publish: Publish,
) -> WebSocketStream<TcpStream> {
    let mut socket = signal(endpoint, token).await.unwrap();
    loop {
        if let sockudo_ws::Message::Binary(bytes) = socket.next().await.unwrap().unwrap()
            && let Some(Message::Join(join)) = SignalResponse::decode(bytes).unwrap().message
        {
            let opened = join.room.unwrap();
            assert!(opened.name == room.name());
            assert_eq!(opened.max_participants, 2);
            let participant = join.participant.unwrap();
            assert!(participant.identity == identity);
            let grants = participant.permission.unwrap();
            assert!(grants.can_subscribe);
            assert_eq!(grants.can_publish, publish != Publish::Nothing);
            assert_eq!(grants.can_publish_data, publish != Publish::Nothing);
            assert!(!grants.can_update_metadata);
            let expected: &[TrackSource] = match publish {
                Publish::Nothing => &[],
                Publish::Audio => &[TrackSource::Microphone],
                Publish::Everything => &[
                    TrackSource::Camera,
                    TrackSource::Microphone,
                    TrackSource::ScreenShare,
                    TrackSource::ScreenShareAudio,
                ],
            };
            let mut sources = grants.can_publish_sources;
            sources.sort_unstable();
            assert_eq!(
                sources,
                expected.iter().copied().map(i32::from).collect::<Vec<_>>()
            );
            return socket;
        }
    }
}

async fn removed(mut socket: WebSocketStream<TcpStream>) {
    while let Some(frame) = socket.next().await {
        match frame.unwrap() {
            sockudo_ws::Message::Close(_) => return,
            sockudo_ws::Message::Binary(bytes) => {
                if matches!(
                    SignalResponse::decode(bytes).unwrap().message,
                    Some(Message::Leave(_))
                ) {
                    return;
                }
            }
            _ => {}
        }
    }
}

#[tokio::test]
#[ignore = "requires the disposable CrabKit container in deploy/crabkit/check.sh"]
async fn control_plane() {
    // Loopback only. Refuse URLs, default LiveKit ports and existing application keys.
    let port: u16 = std::env::var("CRABKIT_TEST_PORT").unwrap().parse().unwrap();
    assert!(port >= 1024 && port != 7880);
    let endpoint = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let secret = Zeroizing::new(std::env::var("CRABKIT_TEST_SECRET").unwrap());
    assert!(secret.len() == 64 && secret.bytes().all(|b| b.is_ascii_hexdigit()));
    let minter = Arc::new(Minter::new("songbirdtest", secret, Duration::from_secs(60)));
    let client = RoomClient::new(
        &format!("http://{endpoint}"),
        None,
        minter.clone(),
        DEADLINE,
    )
    .unwrap();
    let room = RoomId::random().unwrap();
    timeout(Duration::from_secs(15), async {
        while client.exists(&room).await.is_err() {
            sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .unwrap();
    assert!(!client.exists(&room).await.unwrap());
    let identity = RoomId::random().unwrap().name();
    let ticket = minter
        .participant(&room, &identity, Publish::Audio)
        .unwrap();
    assert_eq!(validate(endpoint, &ticket).await, StatusCode::NOT_FOUND);
    assert!(signal(endpoint, &ticket).await.is_none());
    assert!(!client.exists(&room).await.unwrap());
    client.create_room(&room, 180, 20, 2).await.unwrap();
    client.create_room(&room, 180, 20, 2).await.unwrap();
    assert!(client.exists(&room).await.unwrap());
    assert_eq!(validate(endpoint, &ticket).await, StatusCode::OK);
    assert!(!client.exists(&RoomId::random().unwrap()).await.unwrap());
    for publish in [Publish::Nothing, Publish::Audio, Publish::Everything] {
        let user = RoomId::random().unwrap().name();
        let token = minter.participant(&room, &user, publish).unwrap();
        assert_eq!(validate(endpoint, &token).await, StatusCode::OK);
        let socket = timeout(DEADLINE, join(endpoint, &token, &room, &user, publish))
            .await
            .unwrap();
        let participants = client.participants(&room).await.unwrap();
        assert_eq!(participants.len(), 1);
        assert!(participants.contains(&user));
        client.remove(&room, &user).await.unwrap();
        timeout(DEADLINE, removed(socket)).await.unwrap();
    }
    assert_eq!(client.participants(&room).await.unwrap().len(), 0);
    client.remove(&room, &identity).await.unwrap();
    client.delete_room(&room).await.unwrap();
    assert!(!client.exists(&room).await.unwrap());
    assert_eq!(validate(endpoint, &ticket).await, StatusCode::NOT_FOUND);
    assert!(signal(endpoint, &ticket).await.is_none());
    assert!(!client.exists(&room).await.unwrap());
}
