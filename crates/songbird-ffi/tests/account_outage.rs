//! Exercise the same signed-in cores across a real service outage. Only the fixture's
//! own loopback children are stopped. Keep their keys, database and object store.
#![allow(
    clippy::unwrap_used,
    clippy::too_many_lines,
    reason = "live service assertions follow one outage and recovery"
)]

mod common;

use common::{phone::Phone, random_key, servers, until};
use songbird_session::{BackupConfig, Found, Link, TicketKind};

#[allow(
    clippy::manual_assert_eq,
    clippy::assert_is_empty,
    reason = "avoid logging private links, account IDs, tickets or avatar bytes on failure"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn interruption_does_not_confirm_or_erase_account_changes() {
    let Some(mut stack) = servers().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut owner = Phone::start("owner", dir.path().join("owner"), &stack.endpoint).await;
    let mut viewer = Phone::start("viewer", dir.path().join("viewer"), &stack.endpoint).await;
    let mut fresh = Phone::start("new", dir.path().join("new"), &stack.endpoint).await;
    let suffix = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    let name = format!("owner{suffix:x}");
    let fresh_name = format!("fresh{suffix:x}");
    let account = owner.register(&name).await;
    viewer.register(&format!("viewer{suffix:x}")).await;
    let core = &owner.core;
    let link = core.make_username_link().await.unwrap();
    let call = core
        .create_call_link("Planning".into(), true, true)
        .await
        .unwrap();
    let plan = core.refresh_plan().await.unwrap();
    let ticket = core
        .open_ticket(TicketKind::Help, "Interrupted".into(), None, false)
        .await
        .unwrap();
    core.set_pin("482915".into()).await.unwrap();
    let image = vec![37; 2048];
    core.set_avatar(image.clone()).await.unwrap();
    assert_eq!(core.devices().await.unwrap().len(), 1);
    core.set_backup_config(BackupConfig {
        on: true,
        ..BackupConfig::default()
    })
    .await
    .unwrap();
    assert!(core.back_up_now().await.unwrap().uploaded > 0);
    let last = core.backup_status().get().last_ms;
    assert!(last > 0);
    stack.stop_lab();

    assert!(
        fresh
            .core
            .register_with_username(None, fresh_name.clone())
            .await
            .is_err()
    );
    assert!(fresh.core.account().get().is_none());
    assert!(core.clear_pin().await.is_err());
    assert!(core.devices().await.is_err());
    assert!(core.account_report().await.is_err());
    assert!(core.refresh_plan().await.is_err());
    assert_eq!(core.plan().get().level, plan.level);
    assert!(core.make_username_link().await.is_err());
    assert!(core.username_link().await.unwrap().as_ref() == Some(&link));
    assert!(viewer.core.find(link.clone()).await.is_err());
    assert!(core.set_avatar(vec![42; 2048]).await.is_err());
    assert!(core.avatar(account.id).await.unwrap().as_ref() == Some(&image));
    assert!(core.revoke_call_link(call.url.clone()).await.is_err());
    assert_eq!(core.call_links().await.unwrap().len(), 1);
    assert!(core.close_ticket(ticket.id.clone()).await.is_err());
    assert_eq!(core.tickets().await.unwrap().len(), 1);
    assert!(core.back_up_now().await.is_err());
    let interrupted = core.backup_status().get();
    assert!(interrupted.running.is_none() && interrupted.problem.is_some());
    assert_eq!(interrupted.last_ms, last);
    assert!(core.delete_account().await.is_err());
    assert!(core.account().get().is_some_and(|a| a.id == account.id));

    stack.launch_all().await;
    for client in [core, &viewer.core] {
        client.reconnect().unwrap();
        until(&mut client.link().changes(), 30, |l| {
            (*l == Link::Connected).then_some(())
        })
        .await;
    }
    fresh.register(&fresh_name).await;
    core.back_up_now().await.unwrap();
    let resumed = core.backup_status().get();
    assert!(resumed.running.is_none() && resumed.problem.is_none());
    assert!(resumed.last_ms > last);
    assert!(fresh.core.claim_username(name.clone()).await.is_err());
    assert!(core.factors().await.unwrap().pin);
    core.clear_pin().await.unwrap();
    assert!(!core.factors().await.unwrap().pin);
    let devices = core.devices().await.unwrap();
    assert_eq!(devices.len(), 1);
    assert!(devices[0].this_device);
    assert!(core.account_report().await.unwrap().contains("devices"));
    assert_eq!(core.refresh_plan().await.unwrap().level, plan.level);
    assert!(
        viewer.core.find(link.clone()).await.unwrap()
            == Found::Account {
                account: account.id,
                username: name
            }
    );
    core.make_username_link().await.unwrap();
    assert!(viewer.core.find(link).await.is_err());
    assert!(core.avatar(account.id).await.unwrap().as_ref() == Some(&image));
    core.remove_avatar().await.unwrap();
    assert!(core.avatar(account.id).await.unwrap().is_none());
    core.revoke_call_link(call.url).await.unwrap();
    assert!(core.call_links().await.unwrap().is_empty());
    assert!(
        !core
            .read_ticket(ticket.id.clone())
            .await
            .unwrap()
            .is_empty()
    );
    core.close_ticket(ticket.id).await.unwrap();
    assert!(core.tickets().await.unwrap().is_empty());
    fresh.stop().await;
    viewer.stop().await;
    owner.stop().await;
}
