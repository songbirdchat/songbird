//! HTTP fallback and WebSocket sends share an inbox through an API-only link.
#![allow(clippy::unwrap_used, reason = "loopback fixture")]
use bytes::Bytes;
use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    PKCS_ECDSA_P256_SHA256,
};
use songbird_link::{LinkClient, LinkTls};
use songbird_mailbox::{
    Mailbox, MailboxError, NewEnvelope, Payload, StoreRequest, StoreSend, memory::MemoryMailbox,
};
use songbird_proto::Limits;
use songbird_send::submit::{Submitter, handler};
use songbird_types::DeviceId;
use std::{sync::Arc, time::Duration};

#[tokio::test]
async fn only_api_peers_can_submit_and_retries_share_the_inbox() {
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let mut root = CertificateParams::new(Vec::<String>::new()).unwrap();
    root.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    let pem = root.self_signed(&key).unwrap().pem();
    let issuer = Issuer::new(root, key);
    let issue = |name: &str| {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = CertificateParams::new(vec![name.to_owned()]).unwrap();
        p.is_ca = IsCa::ExplicitNoCa;
        p.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let cert = p.signed_by(&key, &issuer).unwrap();
        LinkTls::from_pem(
            cert.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            pem.as_bytes(),
            name,
        )
        .unwrap()
    };
    let server = "delivery.test.songbird.internal";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, rx) = tokio::sync::watch::channel(false);
    let db = Arc::new(MemoryMailbox::new(100, 1));
    let task = tokio::spawn(songbird_link::serve(
        listener,
        issue(server),
        "api.".into(),
        handler(db.clone(), Limits::DEFAULT),
        Arc::default(),
        rx,
    ));
    let sender = |name| {
        Submitter::new(
            vec![LinkClient::new(addr, server, issue(name))],
            Duration::from_secs(3),
        )
    };
    let d = DeviceId::from_bytes([6; 16]);
    let req = StoreRequest {
        payload: Payload::PerDevice(vec![NewEnvelope {
            device: d,
            envelope: Bytes::from_static(b"ciphertext"),
        }]),
        idempotency_key: Some([9; 16]),
        mls: None,
        expires_after: None,
    };
    assert_eq!(
        sender("worker.test.songbird.internal")
            .store_send(req.clone())
            .await,
        Err(MailboxError::Unavailable)
    );
    assert_eq!(db.count_pending(&d).await.unwrap(), 0);
    let api = sender("api.test.songbird.internal");
    let stored = api.store_send(req.clone()).await.unwrap();
    assert_eq!(stored.seqs, [1]);
    assert!(!stored.replayed);
    assert!(db.store(req.clone()).await.unwrap().replayed);
    assert!(api.store_send(req).await.unwrap().replayed);
    assert_eq!(db.count_pending(&d).await.unwrap(), 1);
    stop.send(true).unwrap();
    task.await.unwrap();
}
