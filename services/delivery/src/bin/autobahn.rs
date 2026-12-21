//! Echo server for the Autobahn WebSocket conformance suite (`cargo xtask autobahn`).
//!
//! It uses the delivery service's own upgrade code and WebSocket configuration
//! (`songbird_delivery::ws`), with the default limits, so the suite tests what production runs.
//! The only differences: any path, no subprotocol, and text messages are echoed (the Songbird
//! protocol itself is binary-only). Not deployed.
//!
//! Settings come from the environment: `AUTOBAHN_LISTEN` (default `127.0.0.1:9001`) and
//! `AUTOBAHN_MAX_MESSAGE_BYTES` (default: the production limit), which raises the message limit
//! to check that the WebSocket layer itself handles the suite's 16 MiB cases.
#![forbid(unsafe_code)]
#![allow(clippy::print_stderr, reason = "a test tool; stderr is its interface")]

use std::net::SocketAddr;
use std::process::ExitCode;

use songbird_proto::Limits;

fn main() -> ExitCode {
    sockudo_ws::init_clock();
    let addr: SocketAddr = std::env::var("AUTOBAHN_LISTEN")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 9001)));
    let max = std::env::var("AUTOBAHN_MAX_MESSAGE_BYTES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| Limits::DEFAULT.max_message_bytes());
    run(addr, max)
}

fn run(addr: SocketAddr, max: usize) -> ExitCode {
    let Ok(rt) = compio::runtime::Runtime::new() else {
        return ExitCode::FAILURE;
    };
    rt.block_on(async move {
        let Ok(listener) = compio::net::TcpListener::bind(addr).await else {
            eprintln!("cannot bind {addr}");
            return ExitCode::FAILURE;
        };
        eprintln!("Compio Autobahn echo on {addr}, max message {max} bytes");
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                continue;
            };
            compio::runtime::spawn(songbird_delivery::completion::echo(tcp, max)).detach();
        }
    })
}
