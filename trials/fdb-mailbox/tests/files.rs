//! How long FoundationDB's files keep a row after it is deleted. Needs `FDB_DATA_DIR`, the data
//! directory of the server `FDB_CLUSTER_FILE` names; without it, does nothing.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use bytes::Bytes;
use songbird_mailbox::{Mailbox as _, NewEnvelope, Payload, StoreRequest};
use songbird_trial_fdb_mailbox::FdbConfig;
use songbird_types::DeviceId;

use crate::common::WithPhones;

const MESSAGES: usize = 50;

/// How many of `rows` are in some file under `dir`.
fn found(dir: &Path, rows: &[Vec<u8>]) -> usize {
    let mut files = vec![dir.to_path_buf()];
    let mut seen = vec![false; rows.len()];
    while let Some(p) = files.pop() {
        if p.is_dir() {
            files.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
        } else if let Ok(bytes) = std::fs::read(&p) {
            // Rows are random bytes: look at each place where some row's first two bytes are.
            let mut first = vec![Vec::new(); 1 << 16];
            for (i, r) in rows.iter().enumerate() {
                first[usize::from(u16::from_be_bytes([r[0], r[1]]))].push(i);
            }
            for at in 0..bytes.len().saturating_sub(1) {
                for i in &first[usize::from(u16::from_be_bytes([bytes[at], bytes[at + 1]]))] {
                    seen[*i] |= bytes[at..].starts_with(&rows[*i]);
                }
            }
        }
    }
    seen.iter().filter(|s| **s).count()
}

#[tokio::test]
async fn deleted_rows_stay_in_the_files_for_a_while() {
    let Ok(dir) = std::env::var("FDB_DATA_DIR") else {
        return;
    };
    let cfg = FdbConfig::new(
        std::env::var("FDB_CLUSTER_FILE").expect("FDB_CLUSTER_FILE"),
        format!("files-{}/", DeviceId::random().unwrap().to_hex_unredacted()).into_bytes(),
        [7; 32],
    );
    let m = WithPhones::connect(cfg);
    let device = DeviceId::random().unwrap();
    for _ in 0..MESSAGES {
        let envelope = Bytes::from_static(&[1; 256]);
        let payload = Payload::PerDevice(vec![NewEnvelope { device, envelope }]);
        m.store(StoreRequest {
            idempotency_key: None,
            mls: None,
            payload,
            expires_after: None,
        })
        .await
        .unwrap();
    }
    // The last 64 bytes of each message's value: all sealed, so found only if it is that row.
    let rows: Vec<Vec<u8>> = m
        .dump()
        .await
        .unwrap()
        .into_iter()
        .filter(|(_, v)| v.len() > 300 && v.len() < 400)
        .map(|(_, v)| v[v.len() - 64..].to_vec())
        .collect();
    assert_eq!(rows.len(), MESSAGES);
    m.ack_up_to(&device, u64::MAX).await.unwrap();
    let began = Instant::now();
    loop {
        let n = found(Path::new(&dir), &rows);
        println!(
            "{:>3} s after the ACK: {n} of {MESSAGES} rows in the files",
            began.elapsed().as_secs()
        );
        if n == 0 || began.elapsed() > Duration::from_secs(45) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(8)).await;
    }
}
