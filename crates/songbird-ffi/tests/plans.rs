//! Plans, Family seats, support and invites (PHX-M2, D-0225). Real cores against the real
//! `songbird-api` (with its token keys and support key), `songbird-delivery` and
//! `songbird-billing` (with no payment provider configured) on the compose stack:
//!
//! - the plan reads Free, and chat themes beyond the default are refused (GAP-8);
//! - billing's answers for a device that never paid come back in plain words (checkout, renewal,
//!   tokens), through the pinned token key;
//! - the owner makes a family and a seat, then removes it; a member's seat, filled with a plan
//!   token as billing issues one after a payment, is claimed and redeemed: the member is on Plus,
//!   and may set a chat theme;
//! - support tickets open (with and without the account), read and close;
//! - the invite link and codes.
//!
//! Needs the stack and its settings in the environment (see `common`); skipped without them
//! unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "tests"
)]

mod common;

use common::phone::Phone;
use common::{random_key, servers};
use songbird_session::{
    CoreError, Interval, PlanChoice, PlanLevel, Standing, TicketKind, TicketMessage,
};
use songbird_tokens::family::{Invite, bearer_hash, manage_hash};
use songbird_tokens::token::{self, Info, Keys, Kind};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// One HTTP/1.1 request to the api on loopback: (status, body).
async fn http(
    base: &str,
    method: &str,
    path: &str,
    header: Option<(&str, &str)>,
    body: Option<serde_json::Value>,
) -> (u16, serde_json::Value) {
    let addr = base.trim_start_matches("http://");
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: {addr}\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n",
        body.len()
    );
    if let Some((k, v)) = header {
        req = format!("{req}{k}: {v}\r\n");
    }
    req.push_str("\r\n");
    req.push_str(&body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    let text = String::from_utf8_lossy(&out);
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap();
    let json = text
        .split_once("\r\n\r\n")
        .and_then(|(_, b)| serde_json::from_str(b.trim()).ok())
        .unwrap_or(serde_json::Value::Null);
    (status, json)
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        use std::fmt::Write as _;
        let _ = write!(s, "{x:02x}");
        s
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plans_family_support_and_invites_work_with_no_ui() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    ana.core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;

    // --- The plan: Free, in good standing; themes beyond the default need Plus.
    let plan = ana.core.refresh_plan().await.unwrap();
    assert_eq!(
        (plan.level, plan.last_day, plan.standing),
        (PlanLevel::Free, None, Standing::Good)
    );
    assert_eq!(ana.core.plan().get(), plan);
    assert!(matches!(
        ana.core.set_chat_theme(b.id, 2),
        Err(CoreError::Refused(_))
    ));

    // --- Billing, with no payment provider and no payment: plain words, nothing redeemed.
    let checkout = ana
        .core
        .checkout(PlanChoice::Plus, Interval::Month)
        .await
        .unwrap_err();
    assert!(matches!(checkout, CoreError::Refused(_)), "{checkout:?}");
    let renewal = ana.core.renew().await.unwrap_err();
    assert_eq!(
        renewal,
        CoreError::Refused("No subscription found for this device.".into())
    );
    assert_eq!(
        ana.core.refresh_plan().await.unwrap().level,
        PlanLevel::Free
    );

    // --- The owner's family: a seat made (empty: nothing paid yet), listed, removed.
    let seat = ana.core.family_invite("Ben".into()).await.unwrap();
    assert_eq!(seat.name, "Ben");
    assert!(Invite::parse(&seat.link).is_some());
    assert_eq!(
        ana.core.family_seats().await.unwrap(),
        std::slice::from_ref(&seat)
    );
    ben.core.join_family(seat.link.clone()).await.unwrap();
    assert!(ben.core.has_seat().await.unwrap());
    assert!(!ben.core.claim_seat().await.unwrap(), "nothing paid yet");
    ana.core.family_remove(seat.link.clone()).await.unwrap();
    assert_eq!(ana.core.family_seats().await.unwrap(), []);
    let gone = ben.core.claim_seat().await.unwrap_err();
    assert!(matches!(gone, CoreError::Refused(_)), "{gone:?}");
    ben.core.leave_family().await.unwrap();
    assert!(!ben.core.has_seat().await.unwrap());
    assert!(matches!(
        ben.core
            .join_family("https://example.com/not-a-seat".into())
            .await,
        Err(CoreError::Invalid(_))
    ));

    // --- A paid family's seat: filled with this month's plan token, issued as billing issues
    //     one after a payment (blinded, under the deployment's token key), and sealed into the
    //     seat through the real mailbox. Ben claims it and is on Plus.
    let manage: [u8; 32] = random_key();
    let (st, made) = http(
        &ep.api,
        "POST",
        "/v1/family",
        None,
        Some(serde_json::json!({ "manage": hex(&manage_hash(&manage)) })),
    )
    .await;
    assert_eq!(st, 200, "{made}");
    let family: [u8; 16] = (0..16)
        .map(|i| u8::from_str_radix(&made["family"].as_str().unwrap()[i * 2..i * 2 + 2], 16))
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
        .try_into()
        .unwrap();
    let invite = Invite::new(family).unwrap();
    let keys = Keys::derive(&stack.token_secret, &[1]).unwrap();
    let current = keys.current();
    let public = keys
        .public()
        .into_iter()
        .find(|(id, _)| *id == current)
        .unwrap()
        .1;
    let today = u32::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            / 86_400,
    )
    .unwrap();
    let (pending, req) = token::request(
        current,
        Info {
            kind: Kind::Plan,
            level: 1,
            period: token::month_of(today),
        },
        1,
    )
    .unwrap();
    let issued = pending
        .finish(&public, &keys.issue(&req).unwrap())
        .unwrap()
        .pop()
        .unwrap();
    let sealed = invite.seal(&serde_json::to_vec(&issued).unwrap()).unwrap();
    let (st, put) = http(
        &ep.api,
        "PUT",
        &format!("/v1/family/{}/slots/{}", hex(&family), hex(&invite.slot)),
        Some(("x-songbird-family-token", &hex(&manage))),
        Some(serde_json::json!({
            "auth": hex(&bearer_hash(&invite.bearer())),
            "sealed": hex(&sealed),
        })),
    )
    .await;
    assert!((200..300).contains(&st), "{st} {put}");
    ben.core.join_family(invite.link()).await.unwrap();
    assert!(ben.core.claim_seat().await.unwrap());
    let plus = ben.core.plan().get();
    assert_eq!(plus.level, PlanLevel::Plus, "{plus:?}");
    assert!(plus.last_day.is_some_and(|d| d >= today));
    // The server's own read catches up within its snapshot's poll.
    let mut read = ben.core.refresh_plan().await.unwrap();
    for _ in 0..50 {
        if read.level == PlanLevel::Plus {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        read = ben.core.refresh_plan().await.unwrap();
    }
    assert_eq!((read.level, read.last_day), (plus.level, plus.last_day));
    // Claiming again (a retry after a lost answer) is no error, and the plan stays.
    assert!(ben.core.claim_seat().await.unwrap());
    assert_eq!(ben.core.plan().get().level, PlanLevel::Plus);
    // Ben may theme his chats now; Ana still may not.
    ben.core.set_chat_theme(a.id, 2).unwrap();
    ben.chats_until(|l| {
        l.iter()
            .any(|c| c.id == a.id && c.state.theme == 2)
            .then_some(())
    })
    .await;
    assert!(ana.core.set_chat_theme(b.id, 2).is_err());

    // --- Support: a ticket without the account and an appeal with it, read and closed.
    let help = ana
        .core
        .open_ticket(TicketKind::Help, "My messages are slow".into(), None, false)
        .await
        .unwrap();
    let appeal = ana
        .core
        .open_ticket(
            TicketKind::Appeal,
            "Please look again".into(),
            Some("scrubbed logs".into()),
            true,
        )
        .await
        .unwrap();
    assert_ne!(help.id, appeal.id);
    assert_eq!(ana.core.tickets().await.unwrap().len(), 2);
    let read = ana.core.read_ticket(help.id.clone()).await.unwrap();
    assert_eq!(
        read,
        [TicketMessage {
            from_support: false,
            text: None
        }]
    );
    assert!(matches!(
        ana.core
            .open_ticket(TicketKind::Help, "  ".into(), None, false)
            .await,
        Err(CoreError::Invalid(_))
    ));
    ana.core.close_ticket(help.id.clone()).await.unwrap();
    let left = ana.core.tickets().await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].kind, TicketKind::Appeal);
    assert!(ana.core.read_ticket(help.id).await.is_err());
    ana.core.close_ticket(appeal.id).await.unwrap();
    assert_eq!(ana.core.tickets().await.unwrap(), []);

    // --- Invites: the link holds the card; codes come with whether each was used.
    let link = ana.core.my_invite_link().await.unwrap();
    assert!(link.len() > 40, "{link}");
    let codes = ana.core.invite_codes().await.unwrap();
    assert!(codes.iter().all(|c| !c.used), "{codes:?}");
    let _ = (&mut ana.events, &mut ben.events, stack.support_private);
}
