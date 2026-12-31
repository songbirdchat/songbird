//! A way to a server that can lose what is written to it.
#![allow(dead_code, reason = "each test uses some of it")]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

/// The way from a phone to a server. While it is `lost`, both ends take what is written to them,
/// and none of it arrives: what an app sees and says as its phone freezes it.
#[derive(Clone, Default)]
pub struct Way {
    lost: Arc<AtomicBool>,
}

impl Way {
    /// From now on what is written gets lost, or arrives again.
    pub fn loses(&self, lost: bool) {
        self.lost.store(lost, Ordering::SeqCst);
    }

    /// Where the phone reaches `address` over this way.
    pub async fn to(&self, address: &str) -> String {
        let target: std::net::SocketAddr = address.parse().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let here = listener.local_addr().unwrap();
        let lost = Arc::clone(&self.lost);
        tokio::spawn(async move {
            while let Ok((mut phone, _)) = listener.accept().await {
                let lost = Arc::clone(&lost);
                tokio::spawn(async move {
                    let Ok(mut server) = TcpStream::connect(target).await else {
                        return;
                    };
                    let (phone_says, to_phone) = phone.split();
                    let (server_says, to_server) = server.split();
                    // The first end to close closes the other.
                    tokio::select! {
                        () = carry(phone_says, to_server, &lost) => {}
                        () = carry(server_says, to_phone, &lost) => {}
                    }
                });
            }
        });
        here.to_string()
    }
}

async fn carry(
    mut from: tokio::net::tcp::ReadHalf<'_>,
    mut to: tokio::net::tcp::WriteHalf<'_>,
    lost: &AtomicBool,
) {
    let mut buffer = [0; 8192];
    while let Ok(n @ 1..) = from.read(&mut buffer).await {
        if lost.load(Ordering::SeqCst) {
            continue;
        }
        if to.write_all(buffer.get(..n).unwrap()).await.is_err() {
            return;
        }
    }
}
