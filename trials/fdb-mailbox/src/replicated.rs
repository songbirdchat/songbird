//! Two delivery instances with leases and mTLS, plus the broker cluster.
//! Uses the same identity and discovery scheme as mailbox/tests/iggy_cluster.rs.
use crate::workload::{env, random_secret, setting};
use iggy::prelude::{Durability, Identifier, StreamClient, TopicClient};
use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    PKCS_ECDSA_P256_SHA256,
};
use songbird_link::LinkTls;
use songbird_mailbox::iggy::{ClusterConfig, IggyConfig, IggyConnection, IggyMailbox};
use songbird_types::DeviceId;
use std::{sync::Arc, time::Duration};

async fn wait(check: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(40), async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("cluster did not settle");
}

pub async fn iggy() {
    let conn = IggyConnection {
        addr: env("IGGY_ADDR"),
        tls_domain: None,
        tls_ca_file: None,
        user: "iggy".into(),
        pass: env("IGGY_PASS"),
    };
    let admin = conn.client().await.unwrap();
    let stream = format!("mixed{}", DeviceId::random().unwrap().to_hex_unredacted());
    let id = Identifier::named(&stream).unwrap();
    let master = random_secret();
    let idem = random_secret();
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let mut p = CertificateParams::new(Vec::<String>::new()).unwrap();
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    let ca_pem = p.self_signed(&key).unwrap().pem();
    let ca = Issuer::new(p, key);
    let root = tempfile::tempdir().unwrap();
    let mut nodes = Vec::<Arc<IggyMailbox>>::new();
    for n in ["a", "b"] {
        let name = format!("delivery.{n}.songbird.internal");
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = CertificateParams::new(vec![name.clone()]).unwrap();
        p.is_ca = IsCa::ExplicitNoCa;
        p.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let cert = p.signed_by(&key, &ca).unwrap();
        let tls = LinkTls::from_pem(
            cert.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            ca_pem.as_bytes(),
            &name,
        )
        .unwrap();
        let addr = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let dir = tempfile::tempdir_in(root.path()).unwrap().keep();
        let mut cfg = IggyConfig::new(conn.clone(), idem, dir, master);
        cfg.stream.clone_from(&stream);
        cfg.partitions = 4;
        cfg.ack_interval = Duration::from_millis(setting("ACK_MS", 50));
        cfg.cache_bytes = setting("IGGY_CACHE_MIB", 64) as usize * (1 << 20);
        cfg.cluster = Some(ClusterConfig {
            node_name: name,
            link_listen: addr,
            link_advertise: addr,
            link_tls: tls,
            valkey_url: env("VALKEY_URL"),
            valkey_tls_ca_pem: None,
            valkey_tls_client: None,
            lease_ttl: Duration::from_secs(2),
            zone: String::new(),
            senders: vec!["api.".into()],
        });
        let m = Arc::new(IggyMailbox::connect(cfg).await.unwrap());
        if nodes.is_empty() {
            wait(|| m.owned_partitions().len() == 4).await;
        }
        nodes.push(m);
    }
    let [a, b]: [_; 2] = nodes.try_into().ok().unwrap();
    tokio::time::sleep(Duration::from_secs(9)).await;
    wait(|| {
        a.cluster_members() == 2
            && b.cluster_members() == 2
            && a.owned_partitions().len() + b.owned_partitions().len() == 4
            && a.standbys_synced()
            && b.standbys_synced()
    })
    .await;
    println!(
        "partitions={:?}/{:?}",
        a.owned_partitions(),
        b.owned_partitions()
    );
    for before in [true, false] {
        for t in ["mailbox", "mailbox-idem"] {
            let topic = admin
                .get_topic(&id, &Identifier::named(t).unwrap())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(topic.partitions.len(), 4);
            assert_eq!(
                topic.resolved_options().runtime.durability,
                Durability::Persisted
            );
            for p in topic.partitions {
                assert_eq!(p.members.len(), 3);
                assert_eq!(p.in_sync_members.len(), 3);
            }
            println!("topic={t} persisted replicas=3 in_sync=3");
        }
        if before {
            crate::mixed::run([a.clone(), b.clone()]).await;
        }
    }
    wait(|| a.standbys_synced() && b.standbys_synced()).await;
    let failures = a.replica_failures() + b.replica_failures();
    println!(
        "replica_failures={failures} reads={}",
        [&a, &b]
            .iter()
            .map(|m| m.stats().reads.load(std::sync::atomic::Ordering::Relaxed))
            .sum::<u64>()
    );
    a.shutdown().await;
    b.shutdown().await;
    admin.delete_stream(&id).await.unwrap();
    assert_eq!(failures, 0);
}
