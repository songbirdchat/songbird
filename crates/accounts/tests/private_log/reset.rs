use super::*;
const RESET: &str = include_str!("../../../../bench/group-recovery/reset-beta.surql");

#[tokio::test]
async fn reset_refuses_wrong_targets_and_preserves_accounts_and_private_groups() {
    let Some(r) = registry().await else { return };
    let (d, key) = dev(1);
    let account = AccountId::random().unwrap();
    r.create_account(&account, &[(d, key)]).await.unwrap();
    let mut roster = vec![2, 1, 1, 1, 3, 1, 1, 0];
    roster.extend(d.as_bytes());
    roster.push(4);
    r.create_group(&GROUP, b"tree", &roster).await.unwrap();
    r.create_group_link(&[8; 16], &GROUP, &[9; 32], None, 3, true)
        .await
        .unwrap();
    r.add_group_request(&GROUP, account.as_bytes())
        .await
        .unwrap();
    r.reserve_group_avatar(&GROUP, &[7; 32]).await.unwrap();
    r.make_group_avatar_current(&GROUP, &[7; 32]).await.unwrap();
    let other = [12; 16];
    r.new_private_group(&other, &keys(10)).await.unwrap();
    let config = r.db().config_clone().unwrap();
    let bindings = |database: &str, count: i64| {
        vec![
            (
                "expected_namespace".into(),
                config.namespace.as_str().into(),
            ),
            ("expected_database".into(), database.into()),
            ("expected_groups".into(), count.into()),
            ("confirmation".into(), "reset-prelaunch-groups".into()),
        ]
    };
    let run = |database: &str, count: i64| r.db().exec(RESET, bindings(database, count));
    assert!(!r.legacy_groups_empty().await.unwrap());
    assert!(r.db().exec(RESET, vec![]).await.is_err());
    assert!(run("wrong", 1).await.is_err());
    assert!(run(&config.database, 2).await.is_err());
    r.create_community(&[11; 16], &GROUP).await.unwrap();
    assert!(run(&config.database, 1).await.is_err());
    r.delete_community(&[11; 16]).await.unwrap();
    let interrupted = RESET.replace(
        "COMMIT TRANSACTION;",
        "THROW 'interrupted'; COMMIT TRANSACTION;",
    );
    assert!(
        r.db()
            .exec(&interrupted, bindings(&config.database, 1))
            .await
            .is_err()
    );
    assert!(r.group(&GROUP).await.unwrap().is_some());
    assert!(r.group_avatar_current(&GROUP, &[7; 32]).await.unwrap());
    run(&config.database, 1).await.unwrap();
    assert!(r.legacy_groups_empty().await.unwrap());
    assert!(run(&config.database, 1).await.is_err());
    assert!(r.group(&GROUP).await.unwrap().is_none());
    assert!(!r.group_avatar_current(&GROUP, &[7; 32]).await.unwrap());
    assert_eq!(r.device(&d).await.unwrap().unwrap().account, account);
    assert!(r.private_head(&other, &[10; 16]).await.unwrap().is_some());
}
