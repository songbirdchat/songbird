//! Run via tests/cluster.py to create a disposable authenticated cluster.
#![allow(clippy::unwrap_used, reason = "integration test assertions")]
use songbird_compio_clients::{
    Endpoint,
    cluster::Cluster,
    pubsub::{Mode, Subscriber},
    valkey::{Auth, Client},
};
use std::{env, time::Duration};

#[test]
#[ignore = "uses the isolated three-primary fixture in tests/cluster.py"]
fn live_cluster() {
    let nodes = env::var("SB_TEST_NODES")
        .unwrap()
        .split(',')
        .map(|s| Endpoint::loopback(s.parse().unwrap()).unwrap())
        .collect();
    let auth = Auth {
        username: None,
        password: env::var("SB_TEST_PASS").unwrap().into(),
    };
    compio::runtime::Runtime::new().unwrap().block_on(async {
        compio::time::timeout(Duration::from_secs(10), async {
            let mut c = Cluster::new(nodes, Some(&auth)).unwrap();
            let key = b"sb{foo}";
            // Slot 12182 belongs to the third primary. Exercise real MOVED first.
            assert_eq!(
                c.query::<i64>(key, redis::cmd("INCR").arg(key))
                    .await
                    .unwrap(),
                1
            );
            c.refresh().await.unwrap();
            for i in 0..96 {
                let k = format!("test-{i}");
                assert_eq!(
                    c.query::<i64>(k.as_bytes(), redis::cmd("INCR").arg(&k))
                        .await
                        .unwrap(),
                    1
                );
            }
            let keys: Vec<_> = (0..128).map(|i| format!("pipeline-{i}")).collect();
            let calls: Vec<_> = keys
                .iter()
                .map(|k| {
                    let mut c = redis::cmd("SET");
                    c.arg(k).arg(k);
                    (k.as_bytes(), c)
                })
                .collect();
            for status in c.pipeline(&calls).await.unwrap() {
                assert_eq!(status.unwrap(), redis::Value::Okay);
            }
            let calls: Vec<_> = keys
                .iter()
                .map(|k| {
                    let mut cmd = redis::cmd("GET");
                    cmd.arg(k);
                    (k.as_bytes(), cmd)
                })
                .collect();
            let replies = c.pipeline(&calls).await.unwrap();
            assert_eq!(replies.len(), calls.len());
            for (k, v) in keys.iter().zip(replies) {
                assert_eq!(v.unwrap(), redis::Value::BulkString(k.as_bytes().to_vec()));
            }
            for mode in [Mode::Classic, Mode::Sharded] {
                let ep = c.primary(key).unwrap();
                let mut publisher = Client::new(ep.clone(), Some(auth.clone()));
                let mut sub = Subscriber::connect(ep, Some(auth.clone()), mode)
                    .await
                    .unwrap();
                sub.subscribe(key).await.unwrap();
                sub.subscribe(key).await.unwrap();
                sub.unsubscribe(key).await.unwrap();
                for b in [b"first".as_slice(), b"after-reconnect"] {
                    let n = match mode {
                        Mode::Classic => publisher.publish(key, b).await.unwrap(),
                        Mode::Sharded => c.spublish(key, b).await.unwrap(),
                    };
                    assert_eq!(n, 1);
                    let message = sub.recv().await.unwrap();
                    assert_eq!(message.channel, key);
                    assert_eq!(message.payload, b);
                    if b == b"first" {
                        sub.reconnect().await.unwrap();
                    }
                }
                sub.unsubscribe(key).await.unwrap();
            }
        })
        .await
        .unwrap();
    });
}
