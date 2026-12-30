//! Who gets in, over a real socket.
#![allow(clippy::unwrap_used, reason = "tests")]

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;

use songbird_sim_lab::{Lab, routes};

fn ask(at: SocketAddr, head: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(at).unwrap();
    write!(
        s,
        "{head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut text = String::new();
    s.read_to_string(&mut text).unwrap();
    (text[9..12].parse().unwrap(), text)
}

#[test]
fn only_this_page_with_the_key_can_do_anything() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let (at, lab) = rt.block_on(async {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        let lab = Arc::new(Lab::open(at, dir.path(), 1).unwrap());
        let app = routes(lab.clone());
        tokio::spawn(async move { axum::serve(l, app).await });
        (at, lab)
    });
    let key = lab.key();
    let order = r#"{"first":1,"seeds":100,"steps":10}"#;
    let post = |host: &str, origin: &str, key: &str| {
        ask(at, &format!("POST /api/jobs HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nAuthorization: Bearer {key}"), order).0
    };
    let (here, page) = (at.to_string(), format!("http://{at}"));
    assert_eq!(post(&here, &page, key), 200);
    assert_eq!(post(&here, &page, "0".repeat(48).as_str()), 401);
    assert_eq!(post(&here, "https://example.org", key), 403, "another page");
    assert_eq!(
        post("lab.example.org", &page, key),
        421,
        "a name that was pointed here"
    );
    assert_eq!(
        ask(at, &format!("GET /api/state HTTP/1.1\r\nHost: {here}"), "").0,
        401
    );
    let (code, first) = ask(at, &format!("GET / HTTP/1.1\r\nHost: {here}"), "");
    assert_eq!(code, 200);
    assert!(first.contains("default-src 'none'") && !first.contains(key));
    let bad = format!(
        "POST /api/jobs HTTP/1.1\r\nHost: {here}\r\nOrigin: {page}\r\nAuthorization: Bearer {key}"
    );
    assert_eq!(
        ask(
            at,
            &bad,
            r#"{"first":1,"seeds":1,"steps":1,"target":"https://example.org"}"#
        )
        .0,
        400,
        "no field for a target"
    );
    let way = format!(
        "GET /api/failures/1/..%2F..%2Flab.json/full HTTP/1.1\r\nHost: {here}\r\nAuthorization: Bearer {key}"
    );
    assert_eq!(ask(at, &way, "").0, 400);
}
