//! What someone gets who seizes everything the server has: every key and value, copied before
//! anything was acknowledged, and the master key. `FDB_CLUSTER_FILE` names the cluster file.

mod common;

use std::collections::HashMap;
use std::time::Duration;

use bytes::Bytes;
use songbird_mailbox::{Mailbox as _, MailboxError, NewEnvelope, Payload, StoreRequest};
use songbird_trial_fdb_mailbox::{FdbConfig, KeyError};
use songbird_types::DeviceId;

use crate::common::WithPhones;

const MARKER: &[u8] = b"SECRET-MARKER";

fn config(name: &str) -> FdbConfig {
    let file = std::env::var("FDB_CLUSTER_FILE").expect("FDB_CLUSTER_FILE");
    let run = DeviceId::random().unwrap().to_hex_unredacted();
    let mut cfg = FdbConfig::new(file, format!("{name}-{run}/").into_bytes(), [7; 32]);
    cfg.ack_interval = Duration::from_millis(20);
    cfg
}

fn d(b: u8) -> DeviceId {
    DeviceId::from_bytes([b; 16])
}

fn request(payload: Payload) -> StoreRequest {
    StoreRequest {
        idempotency_key: None,
        mls: None,
        payload,
        expires_after: None,
    }
}

fn one(device: u8) -> StoreRequest {
    request(Payload::PerDevice(vec![NewEnvelope {
        device: d(device),
        envelope: Bytes::from_static(MARKER),
    }]))
}

fn shared(devices: &[u8]) -> StoreRequest {
    request(Payload::Shared {
        devices: devices.iter().map(|b| d(*b)).collect(),
        body: Bytes::from_static(MARKER),
    })
}

fn shows(loot: &[Vec<u8>], what: &[u8]) -> bool {
    loot.iter()
        .any(|v| v.windows(what.len()).any(|w| w == what))
}

async fn emptied(m: &WithPhones, device: u8) {
    for _ in 0..200 {
        if m.count_pending(&d(device)).await.unwrap() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never emptied");
}

#[tokio::test]
async fn disks_and_master_key_open_no_message_even_before_it_is_delivered() {
    let m = WithPhones::connect(config("seized"));
    m.store(one(1)).await.unwrap();
    m.store(shared(&[1, 2])).await.unwrap();
    let loot = m.seize().await.unwrap();
    assert!(!shows(&loot, MARKER));
    // The attack takes off every layer of the server's: it holds what the devices are sent.
    let sent = m.mailbox.fetch_after(&d(1), 0, 9).await.unwrap();
    assert!(shows(&loot, &sent[0].envelope[1..]));
    // And the devices do open it.
    let got = m.fetch_after(&d(1), 0, 9).await.unwrap();
    assert!(got.len() == 2 && got.iter().all(|e| e.envelope == MARKER));
    assert_eq!(
        m.fetch_after(&d(2), 0, 9).await.unwrap()[0].envelope,
        MARKER
    );
}

#[tokio::test]
async fn a_device_seized_later_does_not_open_an_old_copy_of_the_disks() {
    let m = WithPhones::connect(config("later"));
    m.store(one(1)).await.unwrap();
    let copy = m.mailbox.fetch_after(&d(1), 0, 9).await.unwrap();
    let starts: HashMap<_, _> = m.chains(&d(1)).await.unwrap();
    let open = async || {
        let mut phones = m.phones.lock().await;
        let phone = phones.get_mut(&d(1)).unwrap();
        phone.open(1, &copy[0].envelope, &starts).is_ok()
    };
    assert!(open().await);
    assert_eq!(m.rotate(&d(1)).await, Ok(1));
    // Not acknowledged: the device still needs the old key.
    assert!(open().await);
    m.phones
        .lock()
        .await
        .get_mut(&d(1))
        .unwrap()
        .acknowledged(1);
    assert!(!open().await);
}

/// Messages keep coming while the key is replaced: each is locked for the key the device has for
/// its `seq`, and old chains go away.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_is_replaced_while_messages_arrive_on_two_nodes() {
    let trace = std::env::var_os("TRACE_ROTATION").is_some();
    if trace {
        songbird_trial_fdb_mailbox::timing::enable();
    }
    let cfg = config("replaced");
    let m = WithPhones::connect(cfg.clone());
    let other = WithPhones::node(cfg, m.phones.clone());
    m.store(one(1)).await.unwrap();
    let sending = async {
        for _ in 0..150 {
            let (a, b) = tokio::join!(m.store(one(1)), other.store(shared(&[1, 2])));
            a.unwrap();
            b.unwrap();
        }
    };
    let reading = async {
        let (mut seen, mut changed, mut waited) = (0, 0, 0);
        while seen < 301 {
            for e in m.fetch_after(&d(1), seen, 7).await.unwrap() {
                assert_eq!((e.seq, &e.envelope[..]), (seen + 1, MARKER));
                seen = e.seq;
            }
            m.ack_up_to(&d(1), seen).await.unwrap();
            // The app acknowledges first; here too, or an old key would go too early.
            m.phones
                .lock()
                .await
                .get_mut(&d(1))
                .unwrap()
                .acknowledged(seen);
            match m.rotate(&d(1)).await {
                Ok(_) => changed += 1,
                Err(KeyError::Waiting) => waited += 1,
                Err(e) => panic!("{e}"),
            }
        }
        (changed, waited)
    };
    let ((), (changed, waited)) = tokio::join!(sending, reading);
    println!("{changed} keys, {waited} refusals");
    if trace {
        let samples = songbird_trial_fdb_mailbox::timing::drain();
        println!(
            "conflicts={} longest_batch_us={}",
            samples.iter().filter(|s| s.error == 1020).count(),
            samples.iter().map(|s| s.total_us).max().unwrap_or_default()
        );
    }
    assert!(changed > 3 && waited > 0);
    emptied(&m, 1).await;
    m.rotate(&d(1)).await.unwrap();
    m.rotate(&d(1)).await.unwrap();
    assert!(m.chains(&d(1)).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_send_to_a_device_without_a_key_is_refused_whole() {
    let m = WithPhones::connect(config("keyless"));
    m.store(one(1)).await.unwrap();
    let refused = m.mailbox.store(shared(&[1, 9])).await;
    assert_eq!(refused.unwrap_err(), MailboxError::Unavailable);
    assert_eq!(m.count_pending(&d(1)).await.unwrap(), 1);
    assert_eq!(m.set_key(&d(9), &[0; 1216]).await, Err(KeyError::Invalid));
}

/// A chain is replaced when it is used up, and a node that starts again needs nothing back.
#[tokio::test]
async fn long_mailboxes_and_restarted_nodes_open() {
    let cfg = config("long");
    let m = WithPhones::connect(cfg.clone());
    let burst = |m: WithPhones| async move {
        let sends = (0..1500).map(|_| m.store(one(1)));
        futures_util::future::try_join_all(sends).await.unwrap();
        m
    };
    let m = burst(m).await;
    let m = burst(WithPhones::node(cfg, m.phones.clone())).await;
    let got = m.fetch_after(&d(1), 0, 5000).await.unwrap();
    assert_eq!(got.len(), 3000);
    assert!(got.iter().all(|e| e.envelope == MARKER));
    assert!(m.chains(&d(1)).await.unwrap().len() >= 4);
}
