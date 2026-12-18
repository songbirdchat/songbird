//! Exercise independent attachment confirmations without requiring root to
//! assign extra IPv4 aliases to lo0 on macOS.
use super::{SERVER, Stack};

pub(super) async fn confirm_from(s: &Stack, source: u8, path: &str) -> u16 {
    let addr = [127, 0, 0, source].into();
    #[cfg(target_os = "macos")]
    if source != 1 {
        use tower_service::Service as _;

        // Only the accepted peer address is synthetic. Use the same Axum
        // handler, budgets, confirmation counters and real stores. Source 1
        // still exercises the TCP listener, as do all sources on Linux CI.
        let req = hyper::Request::post(path)
            .header("host", SERVER)
            .header("content-length", 0)
            .extension(songbird_api::registration::Peer(addr))
            .body(axum::body::Body::empty())
            .unwrap();
        return songbird_api::router(s.app.clone())
            .call(req)
            .await
            .unwrap()
            .status()
            .as_u16();
    }
    songbird_api::client::unsigned_from(s.addr, addr, SERVER, "POST", path)
        .await
        .unwrap()
        .0
}
