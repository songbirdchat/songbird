//! Development only. One real Core per process, disposable vault, pinned LAN
//! services. No user accounts, shared containers, credentials or message logs.
use songbird_session::{Config, Core, CoreEvent, Endpoint, Found, Lifecycle, Link, Received, Role};
use std::{
    fs, io,
    net::SocketAddrV4,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};
type Trial<T> = Result<T, Box<dyn std::error::Error>>;
type Id = [u8; 16];

struct Vault([u8; 32]);
impl songbird_session::Platform for Vault {
    fn vault_key(&self) -> Result<songbird_session::VaultKey, songbird_session::PlatformError> {
        Ok(songbird_session::VaultKey::new(self.0))
    }
}
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other("unexpected state"))
    }
}
fn status(s: &str) -> io::Result<()> {
    fs::write(super::meter_dir()?.join("live-status"), s)
}
async fn tick() {
    sleep(Duration::from_millis(150)).await;
}
async fn count(core: &Core, g: Id, author: Id, n: usize) -> Trial<()> {
    while core
        .messages(g, None, 50)
        .await?
        .iter()
        .filter(|row| row.author == author)
        .count()
        < n
    {
        tick().await;
    }
    Ok(())
}
async fn owner(core: &Core, peer: Id) -> Trial<()> {
    status("Waiting for direct contact")?;
    while core.messages(peer, None, 10).await?.is_empty() {
        tick().await;
    }
    core.accept_request(peer).await?;
    status("Creating private group")?;
    let g = core.create_group("Lab".into(), vec![peer]).await?;
    core.open_chat(g, 50).await?;
    count(core, g, peer, 1).await?;
    status("Waiting for offline recovery")?;
    sleep(Duration::from_secs(2)).await;
    let start = Instant::now();
    core.send_text(g, "offline".into(), None).await?;
    count(core, g, peer, 2).await?;
    let reconnect = start.elapsed().as_millis();
    status("Checking continuous delivery")?;
    let start = Instant::now();
    core.send_text(g, "live".into(), None).await?;
    count(core, g, peer, 3).await?;
    let round = start.elapsed().as_millis();
    status("Checking role and policy rotation")?;
    check(
        core.set_role(
            g,
            core.account().get().ok_or("no account")?.id,
            Role::Member,
        )
        .await
        .is_err(),
    )?;
    core.set_role(g, peer, Role::Admin).await?;
    status("Promoted. Waiting for new group policy")?;
    while !core.group_info(g).await?.policy.admins_send {
        tick().await;
    }
    core.set_role(g, peer, Role::Member).await?;
    status("Demoted. Waiting for direct confirmation")?;
    while core.messages(peer, None, 10).await?.len() < 2 {
        tick().await;
    }
    status("Removing and readmitting member")?;
    core.remove_members(g, vec![peer]).await?;
    core.send_text(g, "excluded".into(), None).await?;
    while core.messages(peer, None, 10).await?.len() < 3 {
        tick().await;
    }
    core.add_members(g, vec![peer]).await?;
    core.send_text(g, "return".into(), None).await?;
    status("Checking voluntary departure")?;
    while core.group_info(g).await?.members.len() != 1 {
        tick().await;
    }
    status("Verifying approval link")?;
    let link = core.create_group_link(g, true, 86400, 1).await?;
    core.send_text(peer, link, None).await?;
    loop {
        sleep(Duration::from_secs(1)).await;
        if core.join_requests(g).await?.iter().any(|(a, _)| *a == peer) {
            break;
        }
    }
    check(core.group_info(g).await?.members.len() == 1)?;
    core.answer_join_request(g, peer, true).await?;
    core.send_text(g, "admitted".into(), None).await?;
    count(core, peer, peer, 4).await?;
    core.revoke_group_link(g).await?;
    check(core.group_info(g).await?.link.is_none())?;
    core.send_text(peer, "done".into(), None).await?;
    status(&format!(
        "PASS owner · offline round trip {reconnect} ms · live round trip {round} ms"
    ))?;
    Ok(())
}
async fn member(core: &Core, peer: Id) -> Trial<()> {
    status("Sharing profile through direct chat")?;
    let mut events = core.events();
    core.send_text(peer, "contact".into(), None).await?;
    let g = loop {
        if let CoreEvent::Received(Received::GroupUpdated { group, .. }) = events.recv().await? {
            break group;
        }
    };
    core.open_chat(g, 50).await?;
    check(core.remove_members(g, vec![peer]).await.is_err())?;
    status("Going offline for six seconds")?;
    core.send_text(g, "ready".into(), None).await?;
    core.go_offline()?;
    sleep(Duration::from_secs(6)).await;
    core.reconnect()?;
    while core.link().get() != Link::Connected {
        tick().await;
    }
    count(core, g, peer, 1).await?;
    core.send_text(g, "caught up".into(), None).await?;
    count(core, g, peer, 2).await?;
    core.send_text(g, "live reply".into(), None).await?;
    status("Checking administrator permissions")?;
    while core.group_info(g).await?.my_role != Role::Admin {
        tick().await;
    }
    let mut policy = core.group_info(g).await?.policy;
    policy.admins_send = true;
    status("Applying admin-only posting")?;
    core.set_group_policy(g, policy).await?;
    status("Policy applied. Waiting for demotion")?;
    while core.group_info(g).await?.my_role != Role::Member {
        tick().await;
    }
    check(core.send_text(g, "blocked".into(), None).await.is_err())?;
    status("Confirming demotion over direct chat")?;
    core.send_text(peer, "demoted".into(), None).await?;
    status("Checking removal and readmission")?;
    while core.group_info(g).await.is_ok() {
        tick().await;
    }
    check(core.send_text(g, "blocked".into(), None).await.is_err())?;
    core.send_text(peer, "removed".into(), None).await?;
    while core.group_info(g).await.is_err() {
        tick().await;
    }
    count(core, g, peer, 3).await?;
    let messages = core.messages(g, None, 50).await?;
    check(messages.iter().filter(|r| r.author == peer).count() == 3)?;
    for expected in ["offline", "live", "return"] {
        check(messages.iter().any(|r| {
            r.author == peer
                && matches!(&r.body,songbird_session::MessageBody::Text{text,..} if text==expected)
        }))?;
    }
    status("Leaving group")?;
    core.leave_group(g).await?;
    while core.group_info(g).await.is_ok() {
        tick().await;
    }
    status("Requesting readmission by link")?;
    let url = loop {
        if let Some(link) = core
            .messages(peer, None, 10)
            .await?
            .into_iter()
            .find_map(|m| match m.body {
                songbird_session::MessageBody::Text { text, .. }
                    if m.author == peer && text.starts_with("https://songbird.chat/g#") =>
                {
                    Some(text)
                }
                _ => None,
            })
        {
            break link;
        }
        tick().await;
    };
    check(matches!(
        core.join_by_link(url.clone()).await?,
        Found::WaitingForApproval
    ))?;
    count(core, g, peer, 4).await?;
    check(core.group_info(g).await?.members.len() == 2)?;
    check(core.join_by_link(url).await.is_err())?;
    core.send_text(peer, "admitted".into(), None).await?;
    count(core, peer, peer, 2).await?;
    status("PASS member · delivery, removal, leave and approval link")?;
    Ok(())
}
async fn review_peer(core: &Core, host: Id) -> Trial<()> {
    let mut events = core.events();
    status("Waiting for group key review")?;
    core.send_text(host, "contact".into(), None).await?;
    let mut initial = None;
    let review = loop {
        if initial.is_none() {
            while let Ok(event) = events.try_recv() {
                if let CoreEvent::Received(Received::GroupUpdated { group, .. }) = event {
                    initial = Some(group);
                    core.send_text(host, "ready".into(), None).await?;
                    break;
                }
            }
        }
        if let Some(review) = core.group_key_reviews().await?.pop() {
            break review;
        }
        tick().await;
    };
    check(review.invitation == initial.is_none() && review.accounts.len() == 1)?;
    check(core.request_group_keys(String::new()).await.is_err())?;
    status("Checking explicit synthetic key request")?;
    core.request_group_keys(review.token.clone()).await?;
    check(core.request_group_keys(review.token).await.is_err())?;
    let g = if let Some(g) = initial {
        g
    } else {
        loop {
            if let Some(chat) = core
                .chats()
                .get()
                .into_iter()
                .find(|c| c.kind == songbird_session::ChatKind::Group)
            {
                break chat.id;
            }
            tick().await;
        }
    };
    check(core.group_info(g).await?.members.len() == 3)?;
    core.open_chat(g, 50).await?;
    count(core, g, host, 1).await?;
    core.send_text(host, "checked".into(), None).await?;
    status(if review.invitation {
        "PASS invitation review and delivery"
    } else {
        "PASS member review and delivery"
    })?;
    Ok(())
}

async fn exercise(core: &Core, sim: bool, suffix: &str, review: bool) -> Trial<()> {
    while core.lifecycle().get() == Lifecycle::Starting {
        tick().await;
    }
    check(core.lifecycle().get() == Lifecycle::Ready)?;
    let (our, their) = if sim {
        ("owner", "guest")
    } else {
        ("guest", "owner")
    };
    let their = if review { "host" } else { their };
    let mut events = core.events();
    status("Registering temporary test account")?;
    core.register_with_username(None, format!("{our}{suffix}"))
        .await?;
    while !matches!(events.recv().await?, CoreEvent::Published) {}
    while core.link().get() != Link::Connected {
        tick().await;
    }
    core.set_app_focused(true);
    core.set_profile(our.into(), String::new()).await?;
    status("Waiting for the other device")?;
    let peer = loop {
        sleep(Duration::from_secs(2)).await;
        if let Ok(Found::Account { account, .. }) = core.find(format!("{their}{suffix}")).await {
            break account;
        }
    };
    sleep(Duration::from_secs(2)).await;
    if review {
        review_peer(core, peer).await
    } else if sim {
        owner(core, peer).await
    } else {
        member(core, peer).await
    }
}
pub(super) fn run() -> Trial<()> {
    status("Preparing private group test")?;
    let dir = super::meter_dir()?;
    let config = fs::read_to_string(dir.join("live-address"))?;
    let mut fields = config.split(',');
    let addr: SocketAddrV4 = fields.next().ok_or("api")?.parse()?;
    let ws: u16 = fields.next().ok_or("delivery")?.parse()?;
    let suffix = fields.next().ok_or("suffix")?;
    check(
        addr.ip().is_private()
            && addr.port() > 1024
            && ws > 1024
            && suffix.len() == 8
            && suffix.bytes().all(|b| b.is_ascii_hexdigit()),
    )?;
    let mode = fields.next();
    let review = mode == Some("review");
    let reverse = match mode {
        None | Some("review") => false,
        Some("reverse") => true,
        _ => return Err("invalid mode".into()),
    };
    check(fields.next().is_none())?;
    let endpoint = Endpoint {
        api: format!("https://{addr}"),
        api_name: "api.localhost".into(),
        ws_addr: format!("{}:{ws}", addr.ip()),
        ws_name: addr.ip().to_string(),
        billing: "http://127.0.0.1:1".into(),
        proxy: None,
        content_relay: None,
        dev_ca: Some(fs::read(dir.join("trial.pem"))?),
    };
    let data_dir = dir.join(format!("session-{suffix}"));
    fs::create_dir(&data_dir)?;
    let core = Core::start(
        Arc::new(Vault(*songbird_app_core::crypto::random()?)),
        Config {
            data_dir: data_dir.clone(),
            endpoint,
            media: None,
            runs: songbird_session::Runs::Phone,
            connect: true,
        },
    )?;
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            timeout(
                Duration::from_secs(240),
                exercise(&core, cfg!(target_abi = "sim") != reverse, suffix, review),
            )
            .await
        });
    if !core.stop() {
        return Err("shutdown".into());
    }
    fs::remove_dir_all(data_dir)?;
    result?
}
