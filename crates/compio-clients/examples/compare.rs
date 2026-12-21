//! Opt-in live interoperability checks and paired latency measurements. Dedicated loopback servers only.
#![allow(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::indexing_slicing,
    reason = "local benchmark assertions and aggregate output"
)]
use iggy::prelude::{
    AutoLogin, BatchProducer, Client as _, ClientWrapper, Consumer, ConsumerOffsetClient as _,
    Credentials, Durability, Identifier, IggyClient, IggyMessage, MessageClient as _, PollOptions,
    PollingStrategy, StreamClient as _, StreamCreateOptions, TcpClient, TcpClientConfig,
    TopicClient as _, TopicCreateOptions,
};
use redis::IntoConnectionInfo as _;
use secrecy::SecretString;
use songbird_compio_clients::{Endpoint, iggy as native, valkey};
use std::{env, sync::Arc, time::Instant};

fn env(key: &str) -> String {
    env::var(key).unwrap()
}
fn report(engine: &str, work: &str, batch: usize, mut samples: Vec<u128>) {
    let elapsed = samples.iter().sum::<u128>();
    samples.sort_unstable();
    let n = samples.len();
    println!(
        "{engine},{work},{batch},{n},{},{},{}",
        samples[n / 2],
        samples[(99 * n).div_ceil(100) - 1],
        1_000_000_000u128 * u128::try_from(batch * n).unwrap() / elapsed.max(1)
    );
}

fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let cp = compio::runtime::Runtime::new().unwrap();
    #[cfg(all(feature = "uring", target_os = "linux"))]
    assert!(cp.driver_type().is_iouring());
    let count = env::var("SB_SAMPLES").map_or(20, |v| v.parse::<usize>().unwrap());
    assert!((1..=100_000).contains(&count));
    assert!(
        env::var_os("SB_REDIS_ADDR").is_some() || env::var_os("SONGBIRD_TEST_IGGY").is_some(),
        "set SB_REDIS_ADDR or SONGBIRD_TEST_IGGY to a dedicated loopback endpoint"
    );
    if env::var_os("SB_REDIS_ADDR").is_some() {
        redis_bench(&rt, &cp, count);
    }
    if env::var_os("SONGBIRD_TEST_IGGY").is_some() {
        iggy_bench(&rt, &cp, count);
    }
}

fn setup(
    rt: &tokio::runtime::Runtime,
    addr: String,
    name: &str,
    stream: &Identifier,
    user: &str,
    pass: &SecretString,
) -> IggyClient {
    rt.block_on(async {
        let cfg = TcpClientConfig {
            server_address: addr,
            nodelay: true,
            auto_login: AutoLogin::Enabled(Credentials::UsernamePassword(
                user.to_owned(),
                pass.clone(),
            )),
            ..Default::default()
        };
        let client = IggyClient::new(ClientWrapper::Tcp(
            TcpClient::create(Arc::new(cfg)).unwrap(),
        ));
        client.connect().await.unwrap();
        client
            .create_stream(name, &StreamCreateOptions::default())
            .await
            .unwrap();
        client
            .create_topic(
                stream,
                "messages",
                &TopicCreateOptions {
                    partitions_count: Some(1),
                    durability: Durability::Persisted,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        client
    })
}

async fn verify_sdk(
    sdk: &IggyClient,
    stream: &Identifier,
    topic: &Identifier,
    offset: u64,
    payload: &bytes::Bytes,
) {
    let reply = sdk
        .poll_messages(
            stream,
            topic,
            0,
            &Consumer::new(Identifier::numeric(1).unwrap()),
            &PollingStrategy::offset(offset),
            PollOptions {
                count: 1,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(&reply.messages[0].payload, payload);
    let cursor = sdk
        .get_consumer_offset(
            &Consumer::new(Identifier::numeric(1).unwrap()),
            stream,
            topic,
            Some(0),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cursor.stored_offset, offset);
}

fn iggy_bench(rt: &tokio::runtime::Runtime, cp: &compio::runtime::Runtime, count: usize) {
    let addr = env("SONGBIRD_TEST_IGGY");
    let ep = Endpoint::loopback(addr.parse().unwrap()).unwrap();
    let user = env("SONGBIRD_TEST_IGGY_USER");
    let pass = SecretString::from(env("SONGBIRD_TEST_IGGY_PASS"));
    let name = format!("bench-{:016x}", getrandom::u64().unwrap());
    let stream = Identifier::named(&name).unwrap();
    let topic = Identifier::named("messages").unwrap();
    let sdk = setup(rt, addr, &name, &stream, &user, &pass);
    let payload = bytes::Bytes::from_static(&[5; 256]);
    let (mut client, partition, offset) = cp.block_on(async {
        let mut c = native::Client::connect(&ep, &user, pass).await.unwrap();
        c.ping().await.unwrap();
        let p = c.partition(&name, "messages", 0).await.unwrap();
        let first = [native::RawMessage {
            id: 1,
            origin_timestamp: 1,
            headers: None,
            payload: &payload,
        }];
        let id = BatchProducer::new(77, 1, 0).unwrap();
        let offset = c.append(&p, Some(id), &first).await.unwrap();
        let mut polled = c.poll(&p, 1, offset, 1).await.unwrap();
        assert_eq!(polled.header.messages_count, 1);
        assert_eq!(
            polled.messages.next().unwrap().unwrap().payload,
            payload.as_ref()
        );
        c.store_offset(&p, 1, offset).await.unwrap();
        (c, p, offset)
    });
    rt.block_on(verify_sdk(&sdk, &stream, &topic, offset, &payload));
    let mut next = offset + 1;
    let mut producer = BatchProducer::new(88, 1, 0).unwrap();
    for batch in [1, 32] {
        let mut messages: Vec<_> = (0..batch)
            .map(|_| {
                IggyMessage::builder()
                    .payload(payload.clone())
                    .build()
                    .unwrap()
            })
            .collect();
        let raw: Vec<_> = messages
            .iter()
            .map(|m| native::RawMessage {
                id: m.header.id,
                origin_timestamp: 1,
                headers: None,
                payload: &payload,
            })
            .collect();
        for use_sdk in [true, false, false, true] {
            let mut timings = Vec::with_capacity(count);
            for i in 0..count + 5 {
                let t = Instant::now();
                let base = if use_sdk {
                    rt.block_on(sdk.send_producer_messages(
                        &stream,
                        &topic,
                        0,
                        producer,
                        &mut messages,
                    ))
                    .unwrap()
                    .confirmations[0]
                        .base_offset
                } else {
                    cp.block_on(client.append(&partition, Some(producer), &raw))
                        .unwrap()
                };
                if i >= 5 {
                    timings.push(t.elapsed().as_nanos());
                }
                assert_eq!(base, next);
                next += u64::try_from(batch).unwrap();
                producer = producer.next(u32::try_from(batch).unwrap());
            }
            report(
                if use_sdk { "sdk" } else { "native" },
                "append",
                batch,
                timings,
            );
        }
    }
}

fn redis_bench(rt: &tokio::runtime::Runtime, cp: &compio::runtime::Runtime, count: usize) {
    let addr: std::net::SocketAddr = env("SB_REDIS_ADDR").parse().unwrap();
    let ep = Endpoint::loopback(addr).unwrap();
    let mut info = redis::ConnectionAddr::Tcp(addr.ip().to_string(), addr.port())
        .into_connection_info()
        .unwrap();
    let auth = env::var("SB_REDIS_PASS").ok().map(|p| {
        info = info
            .clone()
            .set_redis_settings(redis::RedisConnectionInfo::default().set_password(&p));
        valkey::Auth {
            username: None,
            password: p.into(),
        }
    });
    let mut c = valkey::Client::new(ep, auth);
    let mut sdk = rt.block_on(async {
        redis::Client::open(info)
            .unwrap()
            .get_multiplexed_async_connection()
            .await
            .unwrap()
    });
    for batch in [1, 32] {
        let mut pipe = redis::pipe();
        let mut commands = Vec::new();
        let fast = vec![(b"sb-bench-synthetic".as_slice(), [5_u8; 256].as_slice()); batch];
        for _ in 0..batch {
            let mut cmd = redis::cmd("PUBLISH");
            cmd.arg("sb-bench-synthetic").arg(&[5_u8; 256][..]);
            pipe.add_command(cmd.clone());
            commands.push(cmd);
        }
        for engine in ["sdk", "native", "packed", "packed", "native", "sdk"] {
            let mut timings = Vec::with_capacity(count);
            for i in 0..count + 20 {
                let t = Instant::now();
                if engine == "packed" {
                    let v = cp.block_on(c.publish_batch(&fast)).unwrap();
                    if i >= 20 {
                        timings.push(t.elapsed().as_nanos());
                    }
                    assert_eq!(v.len(), batch);
                    assert!(v.iter().all(|n| *n == 0));
                    continue;
                }
                let v: Vec<redis::Value> = if engine == "sdk" {
                    rt.block_on(pipe.query_async(&mut sdk)).unwrap()
                } else {
                    cp.block_on(c.pipeline(&commands)).unwrap()
                };
                if i >= 20 {
                    timings.push(t.elapsed().as_nanos());
                }
                assert_eq!(v.len(), batch);
                assert!(v.iter().all(|v| matches!(v, redis::Value::Int(0))));
            }
            report(engine, "publish", batch, timings);
        }
    }
}
