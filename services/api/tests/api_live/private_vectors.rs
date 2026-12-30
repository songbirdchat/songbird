//! Stable authorization bytes for the registry. Bodies exercise the outer
//! MLS headers only. Real ciphertext and the SFU run in the native tests.
use super::{Ed25519KeyPair, Registry, stack};
use aws_lc_rs::{
    digest::{SHA256, digest},
    signature::KeyPair as _,
};
use songbird_accounts::private_log::{
    Change, Keys, Position,
    joins::{self, Admission, Link},
};
use songbird_proto::private_group::{Class, rpc::*, statement};
use std::fmt::Write as _;

const READ: [u8; 16] = [9; 16];
const ZERO: [u8; 8] = [0; 8];
const HANDLE: [u8; 16] = [17; 16];
fn signer(n: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[n; 32]).unwrap()
}
fn sign(n: u8, msg: &[u8]) -> [u8; 64] {
    signer(n).sign(msg).as_ref().try_into().unwrap()
}
fn hash(body: &[u8]) -> [u8; 32] {
    digest(&SHA256, body).as_ref().try_into().unwrap()
}
fn keys(n: u8) -> Keys {
    let pk = |i| signer(i).public_key().as_ref().try_into().unwrap();
    Keys {
        read: Keys::read_hash(&[n + 8; 16]),
        post: pk(n),
        edit: pk(n + 1),
        add: pk(n + 2),
        members: pk(n + 3),
        ask: pk(n + 5),
        admin: pk(n + 4),
    }
}
fn public(k: Keys) -> Vec<u8> {
    [k.read, k.post, k.edit, k.add, k.members, k.ask, k.admin].concat()
}
fn signed_link(g: [u8; 16], expires: u64) -> Vec<u8> {
    let link = Link {
        handle: HANDLE,
        sha: hash(&[11; 32]),
        expires,
        max: 2,
        approval: true,
    };
    encode(
        LINK,
        g,
        &[
            &ZERO,
            &HANDLE,
            &link.sha,
            &expires.to_be_bytes(),
            &2u32.to_be_bytes(),
            &[1],
            &sign(5, &link.statement(&g, 0)),
        ],
    )
}
fn body(g: [u8; 16], class: Class, extra: &[u8]) -> Vec<u8> {
    let mut b = vec![0, 1, 0, 2, 16];
    b.extend(g);
    b.extend(ZERO);
    b.extend([
        class.content_type(),
        u8::try_from(2 + extra.len()).unwrap(),
        songbird_proto::private_group::VERSION,
        class.code(),
    ]);
    b.extend(extra);
    b.extend([1, 1, 1, 7]);
    if class == Class::Members {
        // What the members open. The service only sees that it is there.
        b = songbird_proto::private_group::with_sealed(&[7; 64], &b).unwrap();
    }
    b
}
fn create(g: [u8; 16]) -> Vec<u8> {
    let dirs = public(keys(1));
    encode(
        CREATE,
        g,
        &[&dirs, &sign(5, &[CREATE_PREFIX, &g, &dirs].concat())],
    )
}
fn add(g: [u8; 16], request: Option<[u8; 32]>) -> Vec<u8> {
    let b = body(g, Class::Add, if request.is_some() { &HANDLE } else { &[] });
    let next = Keys {
        read: Keys::read_hash(&[10; 16]),
        ..keys(1)
    };
    let input = Change {
        class: Class::Add,
        next,
        body: &b,
    }
    .statement(&g, Position::default())
    .unwrap();
    let mut op = ADD;
    let mut auth = vec![];
    if let Some(request) = request {
        op = ADMIT;
        let msg = joins::decision(
            &g,
            0,
            &Admission {
                handle: HANDLE,
                request,
                approval: None,
            },
            &input,
        );
        auth.extend(HANDLE);
        auth.extend(request);
        auth.push(1);
        auth.extend(sign(5, &msg));
        auth.extend(sign(3, &msg));
    }
    encode(
        op,
        g,
        &[
            &ZERO,
            &ZERO,
            &ZERO,
            &sign(3, &input),
            &public(next),
            &auth,
            &b,
        ],
    )
}

/// The entry after `seq` in a new group: a post wakes phones, an edit does not.
const fn first(seq: u64) -> Slot {
    Slot {
        epoch: 0,
        rev: 0,
        seq,
        notify: seq == 0,
    }
}

struct Vectors<'a> {
    r: &'a Registry,
    out: String,
}
impl Vectors<'_> {
    fn line(&mut self, label: &str, request: &[u8], response: Option<&[u8]>) {
        let reply = match response {
            None => "absent".to_owned(),
            Some([]) => "ok".to_owned(),
            Some(b) => hex::encode(b),
        };
        writeln!(self.out, "{label} {} {reply}", hex::encode(request)).unwrap();
    }
    async fn run(&mut self, label: &str, request: Vec<u8>) {
        let key = songbird_send::Franker::from_secret(&[9; 32]).unwrap();
        let stamp = |c: &[u8; 32]| Some(key.stamp(c, 1_800_000_000_000, &[0; 16], &[0; 16]));
        let op = Frame::parse(&request).unwrap().kind;
        if !matches!(op, HEAD | RECORD | WAKE | JOIN) {
            let mut invalid = request.clone();
            *invalid.last_mut().unwrap() ^= 1;
            assert!(
                self.r.private_rpc(&invalid, stamp).await.is_err(),
                "{label}"
            );
        }
        let response = self
            .r
            .private_rpc(&request, stamp)
            .await
            .unwrap_or_else(|e| panic!("{label} {e:?}"));
        self.line(label, &request, response.as_deref());
    }
}

#[tokio::test]
async fn anonymous_log_over_http_registry_vectors() {
    let Some(s) = stack().await else { return };
    let mut v = Vectors {
        r: &s.app.registry,
        out: String::new(),
    };
    let g = [36; 16];
    v.run("create", create(g)).await;
    v.run("head", encode(HEAD, g, &[&READ])).await;
    v.run("unknown", encode(HEAD, g, &[&[0; 16]])).await;
    v.run("wake", encode(WAKE, g, &[&ZERO, &READ, &[1; ADDRESS_LEN]]))
        .await;
    let b = body(g, Class::Post, &[42; 32]);
    v.run(
        "post",
        entry(
            POST,
            g,
            first(0),
            &sign(1, &statement(&g, 0, 0, 1, Class::Post, &b)),
            &b,
        ),
    )
    .await;
    v.run("stamped", record(g, 0, 1, &READ)).await;
    let b = body(g, Class::Edit, &[]);
    v.run(
        "edit",
        entry(
            EDIT,
            g,
            first(1),
            &sign(2, &statement(&g, 0, 0, 2, Class::Edit, &b)),
            &b,
        ),
    )
    .await;
    v.run("edited", record(g, 0, 2, &READ)).await;
    let b = body(g, Class::Ask, &[]);
    v.run(
        "ask",
        ask(
            g,
            first(2),
            &sign(6, &statement(&g, 0, 0, 3, Class::Ask, &b)),
            &b,
        ),
    )
    .await;
    v.run("asked", record(g, 0, 3, &READ)).await;
    let b = body(g, Class::Members, &[]);
    let m = Change {
        class: Class::Members,
        next: keys(11),
        body: &b,
    };
    let input = m
        .statement(
            &g,
            Position {
                epoch: 0,
                rev: 0,
                seq: 3,
            },
        )
        .unwrap();
    v.run(
        "members",
        encode(
            MEMBERS,
            g,
            &[
                &ZERO,
                &ZERO,
                &3u64.to_be_bytes(),
                &sign(4, &input),
                &public(m.next),
                &sign(5, &input),
                &b,
            ],
        ),
    )
    .await;
    v.run("rotated", record(g, 0, 4, &READ)).await;

    for (n, void) in [(37, true), (38, false)] {
        let g = [n; 16];
        v.run("create", create(g)).await;
        v.run("add", add(g, None)).await;
        let one = 1u64.to_be_bytes();
        if void {
            let t =
                v.r.private_void_target(&g, 0, 1, &READ)
                    .await
                    .unwrap()
                    .unwrap();
            v.run(
                "void",
                encode(VOID, g, &[&ZERO, &one, &READ, &sign(5, &t.statement(&g))]),
            )
            .await;
        } else {
            let t =
                v.r.private_repair_target(&g, 0, 1, &READ)
                    .await
                    .unwrap()
                    .unwrap();
            let b = body(g, Class::Members, &[]);
            let m = Change {
                class: Class::Members,
                next: keys(11),
                body: &b,
            };
            let input = t.statement(&g, &m).unwrap();
            v.run(
                "repair",
                encode(
                    REPAIR,
                    g,
                    &[
                        &ZERO,
                        &one,
                        &READ,
                        &public(m.next),
                        &sign(4, &input),
                        &sign(5, &input),
                        &b,
                    ],
                ),
            )
            .await;
        }
        v.run("recovered", record(g, 0, 1, &READ)).await;
    }

    let g = [39; 16];
    v.run("create", create(g)).await;
    // The registry accepts at most one year. Keep the fixture clock
    // fixed and submit the same terms signed for the actual test clock.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    v.line(
        "link-fixed-clock",
        &signed_link(g, 1_800_000_000),
        Some(&[]),
    );
    v.r.private_rpc(&signed_link(g, now + 3600), |_| None)
        .await
        .unwrap();
    for n in [12, 13] {
        let encrypted = [n; 100];
        v.run("join", encode(JOIN, HANDLE, &[&[11; 32], &encrypted]))
            .await;
        v.run(
            "requests",
            encode(
                REQUESTS,
                g,
                &[&ZERO, &READ, &sign(3, &joins::requests(&g, 0, &READ))],
            ),
        )
        .await;
        let request = hash(&encrypted);
        if n == 12 {
            let msg = joins::decision(
                &g,
                0,
                &Admission {
                    handle: HANDLE,
                    request,
                    approval: None,
                },
                &[],
            );
            v.run(
                "decline",
                encode(DECLINE, g, &[&ZERO, &HANDLE, &request, &sign(5, &msg)]),
            )
            .await;
        } else {
            v.run("admit", add(g, Some(request))).await;
        }
    }
    v.run("new-head", encode(HEAD, g, &[&[10; 16]])).await;
    s.stop.send(true).unwrap();
    let fixed = include_str!("../../../../docs/vectors/private-group-v1-registry.txt");
    let expected = fixed
        .lines()
        .filter(|l| !l.starts_with('#'))
        .collect::<Vec<_>>();
    assert_eq!(expected, v.out.lines().collect::<Vec<_>>());
}

/// Different authorized operations on the same slot must never both commit.
/// The winning signature can be replayed after its response is lost.
#[tokio::test]
async fn concurrent_private_changes_have_one_winner_and_one_stable_record() {
    let Some(s) = stack().await else { return };
    let send = |wire: Vec<u8>| async {
        songbird_api::client::unsigned_body(s.addr, super::SERVER, "POST", PATH, &[], wire.into())
            .await
            .unwrap()
    };
    let g = [42; 16];
    assert_eq!(send(create(g)).await.0, 200);
    let a = add(g, None);
    let b = body(g, Class::Members, &[]);
    let m = Change {
        class: Class::Members,
        next: keys(11),
        body: &b,
    };
    let input = m.statement(&g, Position::default()).unwrap();
    let b = encode(
        MEMBERS,
        g,
        &[
            &ZERO,
            &ZERO,
            &ZERO,
            &sign(4, &input),
            &public(m.next),
            &sign(5, &input),
            &b,
        ],
    );
    let (left, right) = tokio::join!(send(a.clone()), send(b.clone()));
    let winner = match (left.0, right.0) {
        (200, 409) => a,
        (409, 200) => b,
        other => panic!("unexpected results {other:?}"),
    };
    let (code, stored) = send(record(g, 0, 1, &READ)).await;
    assert_eq!(code, 200);
    assert!(!stored.is_empty());
    assert_eq!(send(winner).await.0, 200);
    assert_eq!(send(record(g, 0, 1, &READ)).await.1, stored);
    assert_eq!(send(record(g, 0, 2, &READ)).await.0, 204);
    assert_eq!(send(record(g, 0, 1, &[0; 16])).await.0, 204);
}

#[tokio::test]
async fn private_requests_reject_identifiers_and_noncanonical_paths() {
    let Some(s) = stack().await else { return };
    let wire = create([44; 16]);
    for name in ["authorization", "cookie", "unidentified-access-key"] {
        let reply = songbird_api::client::unsigned_body(
            s.addr,
            super::SERVER,
            "POST",
            PATH,
            &[(name, "present".into())],
            wire.clone().into(),
        )
        .await
        .unwrap();
        assert_eq!(reply.0, 400);
    }
    for (path, status) in [
        ("/v1/log?account=1", 400),
        ("/v3/log", 404),
        ("/v1/groups", 404),
        ("/v1/groups/commit", 404),
        ("/v1/groups/avatar", 404),
        ("/v1/communities/state", 404),
        ("/v1/calls/group", 404),
        ("/v1/log/", 404),
    ] {
        let reply =
            songbird_api::client::unsigned(s.addr, super::SERVER, "POST", path, Some(&wire))
                .await
                .unwrap();
        assert_eq!(reply.0, status, "{path}");
    }
    assert!(
        s.app
            .registry
            .private_head(&[44; 16], &READ)
            .await
            .unwrap()
            .is_none()
    );
}
