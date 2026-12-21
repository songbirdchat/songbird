use super::*;
const RESET: &str = include_str!("../../../../bench/group-recovery/reset-beta.surql");

#[tokio::test]
async fn reset_refuses_wrong_targets_and_preserves_accounts_and_private_groups() {
    let Some(r) = registry().await else { return };
    let (d, key) = dev(1);
    let account = AccountId::random().unwrap();
    r.create_account(&account, &[(d, key)]).await.unwrap();
    // Only the disposable lab creates prelaunch tables. No old writer is
    // linked into the registry.
    assert!(r.legacy_groups_empty().await.unwrap());
    r.db()
        .exec(
            "DEFINE TABLE pg_head SCHEMALESS; CREATE pg_head:old SET epoch=1;",
            vec![],
        )
        .await
        .unwrap();
    assert!(!r.legacy_groups_empty().await.unwrap());
    r.db()
        .exec(
            "DELETE pg_head:old;
                 DEFINE TABLE grp SCHEMALESS;
                 DEFINE TABLE grp_link SCHEMALESS;
                 DEFINE TABLE grp_req SCHEMALESS;
                 DEFINE TABLE grp_prune SCHEMALESS;
                 DEFINE TABLE grp_log SCHEMALESS;
                 DEFINE TABLE grp_fanout SCHEMALESS;
                 DEFINE TABLE gavatar SCHEMALESS;
                 DEFINE TABLE cmty SCHEMALESS;
                 DEFINE TABLE cmty_grp SCHEMALESS;
                 CREATE grp:old SET epoch=1;
                 CREATE grp_link:old SET uses=0;
                 CREATE grp_req:old SET at=time::now();
                 CREATE gavatar:old SET grp='old';",
            vec![],
        )
        .await
        .unwrap();
    let photo_current = || {
        r.db().query1(
            "RETURN count(SELECT id FROM gavatar WHERE replaced_at=NONE);",
            vec![],
        )
    };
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
    r.db()
        .exec("CREATE cmty:old SET ann=true;", vec![])
        .await
        .unwrap();
    assert!(run(&config.database, 1).await.is_err());
    r.db().exec("DELETE cmty:old;", vec![]).await.unwrap();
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
    assert!(!r.legacy_groups_empty().await.unwrap());
    assert_eq!(photo_current().await.unwrap().as_i64(), Some(1));
    run(&config.database, 1).await.unwrap();
    assert!(r.legacy_groups_empty().await.unwrap());
    assert!(run(&config.database, 1).await.is_err());
    assert_eq!(photo_current().await.unwrap().as_i64(), Some(0));
    assert_eq!(r.device(&d).await.unwrap().unwrap().account, account);
    assert!(r.private_head(&other, &[10; 16]).await.unwrap().is_some());
}
