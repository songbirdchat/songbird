//! Disposable synthetic groups only. No account, server or stored group.
use openmls::prelude::tls_codec::{Deserialize as _, Serialize as _};
use openmls::prelude::*;
#[cfg(target_os = "ios")]
boltffi::scaffolding!();
use songbird_app_core::mls::{
    DeviceProvider,
    crypto::{DeviceSigner, GROUP_CIPHERSUITE},
};
use std::{fmt::Write as _, time::Instant};

struct Client {
    provider: DeviceProvider,
    signer: DeviceSigner,
    credential: CredentialWithKey,
}

impl Client {
    fn new(index: usize) -> Self {
        let signer = DeviceSigner::generate().unwrap();
        let credential = CredentialWithKey {
            credential: BasicCredential::new(u128::try_from(index).unwrap().to_be_bytes().to_vec())
                .into(),
            signature_key: signer.public().into(),
        };
        Self {
            provider: DeviceProvider::default(),
            signer,
            credential,
        }
    }

    fn package(&self) -> KeyPackage {
        KeyPackage::builder()
            .build(
                GROUP_CIPHERSUITE,
                &self.provider,
                &self.signer,
                self.credential.clone(),
            )
            .unwrap()
            .key_package()
            .clone()
    }

    fn join(&self, welcome: &MlsMessageOut, tree: &[u8]) -> MlsGroup {
        let config = MlsGroupJoinConfig::builder()
            .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
            .max_past_epochs(1)
            .build();
        let msg =
            MlsMessageIn::tls_deserialize_exact(welcome.tls_serialize_detached().unwrap()).unwrap();
        let MlsMessageBodyIn::Welcome(w) = msg.extract() else {
            panic!("expected Welcome")
        };
        // Pass a serialized tree locally. A real private tree transport is outside this spike.
        let tree = RatchetTreeIn::tls_deserialize_exact(tree).unwrap();
        StagedWelcome::new_from_welcome(&self.provider, &config, w, Some(tree))
            .unwrap()
            .into_group(&self.provider)
            .unwrap()
    }

    fn receive(&self, group: &mut MlsGroup, bytes: &[u8], kind: ContentType) {
        let msg = MlsMessageIn::tls_deserialize_exact(bytes).unwrap();
        assert_eq!(msg.wire_format(), WireFormat::PrivateMessage);
        let wire = msg.try_into_protocol_message().unwrap();
        assert_eq!(wire.content_type(), kind);
        assert!(matches!(&wire, ProtocolMessage::PrivateMessage(m) if m.aad().is_empty()));
        match group
            .process_message(&self.provider, wire)
            .unwrap()
            .into_content()
        {
            ProcessedMessageContent::StagedCommitMessage(c) => {
                group.merge_staged_commit(&self.provider, *c).unwrap()
            }
            ProcessedMessageContent::ProposalMessage(p) => group
                .store_pending_proposal(self.provider.storage(), *p)
                .unwrap(),
            _ => panic!("expected a member handshake"),
        }
    }
}

fn agree(a: &Client, ga: &MlsGroup, b: &Client, gb: &MlsGroup, members: usize) {
    assert_eq!(ga.epoch(), gb.epoch());
    assert_eq!(ga.members().count(), members);
    assert_eq!(gb.members().count(), members);
    assert!(
        ga.export_secret(a.provider.crypto(), "songbird-group-bench-test", b"", 32)
            .unwrap()
            == gb
                .export_secret(b.provider.crypto(), "songbird-group-bench-test", b"", 32)
                .unwrap()
    );
}

fn timed(f: impl FnOnce()) -> u128 {
    let start = Instant::now();
    f();
    start.elapsed().as_micros()
}

/// One isolated group at a supported size. All output is counts, sizes and wall time.
pub fn run(n: usize) -> String {
    assert!(matches!(n, 8 | 128 | 1024));
    let a = Client::new(0);
    let b = Client::new(1);
    let config = MlsGroupCreateConfig::builder()
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .max_past_epochs(1)
        .ciphersuite(GROUP_CIPHERSUITE)
        .build();
    let mut ga = MlsGroup::new(&a.provider, &a.signer, &config, a.credential.clone()).unwrap();
    let (_, welcome, _) = ga
        .add_members(&a.provider, &a.signer, &[b.package()])
        .unwrap();
    ga.merge_pending_commit(&a.provider).unwrap();
    let mut gb = b.join(
        &welcome,
        &ga.export_ratchet_tree().tls_serialize_detached().unwrap(),
    );
    // Each synthetic leaf has a distinct signer and KeyPackage. Only the test
    // participants need to maintain live client state.
    for start in (2..n - 1).step_by(64) {
        let packages: Vec<_> = (start..(start + 64).min(n - 1))
            .map(|i| Client::new(i).package())
            .collect();
        let (commit, _, _) = ga.add_members(&a.provider, &a.signer, &packages).unwrap();
        ga.merge_pending_commit(&a.provider).unwrap();
        b.receive(
            &mut gb,
            &commit.tls_serialize_detached().unwrap(),
            ContentType::Commit,
        );
    }
    agree(&a, &ga, &b, &gb, n - 1);
    let mut out = String::from("members,step,bytes,receive_us\n");
    let c = Client::new(n - 1);
    let (commit, welcome, _) = ga
        .add_members(&a.provider, &a.signer, &[c.package()])
        .unwrap();
    ga.merge_pending_commit(&a.provider).unwrap();
    let add = commit.tls_serialize_detached().unwrap();
    let us = timed(|| b.receive(&mut gb, &add, ContentType::Commit));
    writeln!(out, "{n},add,{},{us}", add.len()).unwrap();
    let tree = ga.export_ratchet_tree().tls_serialize_detached().unwrap();
    let start = Instant::now();
    let mut gc = c.join(&welcome, &tree);
    let join = start.elapsed().as_micros();
    writeln!(
        out,
        "{n},join,{},{}",
        tree.len() + welcome.tls_serialize_detached().unwrap().len(),
        join
    )
    .unwrap();
    agree(&a, &ga, &b, &gb, n);
    agree(&a, &ga, &c, &gc, n);

    let (proposal, _) = gb
        .propose_self_update(&b.provider, &b.signer, LeafNodeParameters::default())
        .unwrap();
    let proposal = proposal.tls_serialize_detached().unwrap();
    let us = timed(|| a.receive(&mut ga, &proposal, ContentType::Proposal));
    c.receive(&mut gc, &proposal, ContentType::Proposal);
    writeln!(out, "{n},proposal,{},{us}", proposal.len()).unwrap();
    let (commit, _, _) = ga
        .commit_to_pending_proposals(&a.provider, &a.signer)
        .unwrap();
    ga.merge_pending_commit(&a.provider).unwrap();
    let wire = commit.tls_serialize_detached().unwrap();
    let us = timed(|| b.receive(&mut gb, &wire, ContentType::Commit));
    c.receive(&mut gc, &wire, ContentType::Commit);
    writeln!(out, "{n},commit,{},{us}", wire.len()).unwrap();
    agree(&a, &ga, &b, &gb, n);
    agree(&a, &ga, &c, &gc, n);

    let update = ga
        .self_update(&a.provider, &a.signer, LeafNodeParameters::default())
        .unwrap()
        .commit()
        .tls_serialize_detached()
        .unwrap();
    ga.merge_pending_commit(&a.provider).unwrap();
    let us = timed(|| b.receive(&mut gb, &update, ContentType::Commit));
    c.receive(&mut gc, &update, ContentType::Commit);
    writeln!(out, "{n},update,{},{us}", update.len()).unwrap();
    agree(&a, &ga, &b, &gb, n);
    agree(&a, &ga, &c, &gc, n);

    let (remove, _, _) = ga
        .remove_members(&a.provider, &a.signer, &[gc.own_leaf_index()])
        .unwrap();
    ga.merge_pending_commit(&a.provider).unwrap();
    let remove = remove.tls_serialize_detached().unwrap();
    let us = timed(|| b.receive(&mut gb, &remove, ContentType::Commit));
    c.receive(&mut gc, &remove, ContentType::Commit);
    assert!(!gc.is_active());
    writeln!(out, "{n},remove,{},{us}", remove.len()).unwrap();
    agree(&a, &ga, &b, &gb, n - 1);
    out
}

// Swift and devicectl exchange files in the iOS app container's tmp folder.
// Never fall back to a shared system directory or follow a redirected folder.
#[cfg(target_os = "ios")]
fn meter_dir() -> std::io::Result<std::path::PathBuf> {
    use std::{io, path::PathBuf};
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.join("Library").is_dir() && p.join("Documents").is_dir())
        .ok_or_else(|| io::Error::other("missing app container"))?
        .canonicalize()?;
    let dir = home.join("tmp");
    if !dir.is_dir() || dir.canonicalize()? != dir {
        return Err(io::Error::other("invalid app container directory"));
    }
    Ok(dir)
}

// The same experiment on a development iPhone. The generated bridge is
// the only FFI and the report lives in this benchmark's own app sandbox.
#[cfg(target_os = "ios")]
#[allow(unsafe_code, reason = "BoltFFI generated ABI for the mobile bindings")]
#[boltffi::export]
pub fn bench_run(members: u32) -> u32 {
    if !matches!(members, 8 | 128 | 1024) {
        return 1;
    }
    let Ok(result) = std::panic::catch_unwind(|| run(members as usize)) else {
        return 2;
    };
    let Ok(dir) = meter_dir() else { return 3 };
    let path = dir.join(format!("group-bench-{members}.csv"));
    if std::fs::write(path, result).is_err() {
        return 3;
    }
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn encrypted_handshakes_converge() {
        let report = super::run(8);
        for step in ["add", "proposal", "commit", "update", "remove"] {
            assert!(report.contains(&format!("8,{step},")));
        }
    }
}

pub mod history;

#[cfg(target_os = "ios")]
#[allow(unsafe_code, reason = "BoltFFI generated ABI for the mobile bindings")]
#[boltffi::export]
pub fn bench_add(code: u32) -> u32 {
    let Ok(result) = std::panic::catch_unwind(|| history::adds::run(code)) else {
        return 2;
    };
    let Some(row) = result else {
        return 1;
    };
    let Ok(dir) = meter_dir() else { return 3 };
    let path = dir.join(format!("group-bench-add-{code}.csv"));
    if std::fs::write(path, row).is_err() {
        return 3;
    }
    0
}

#[cfg(target_os = "ios")]
#[allow(unsafe_code, reason = "BoltFFI generated ABI for the mobile bindings")]
#[boltffi::export]
pub fn bench_live(mode: u32) -> u32 {
    #[cfg(feature = "device-session")]
    if mode == 4 {
        return match std::panic::catch_unwind(device_session::run) {
            Ok(Ok(())) => 0,
            Ok(Err(_)) => 4,
            Err(_) => 5,
        };
    }
    if !(matches!(mode, 1 | 2) || (mode == 3 && cfg!(feature = "log-meter"))) {
        return 1;
    }
    match std::panic::catch_unwind(|| history::adds::live::run(mode)) {
        Ok(Ok(())) => 0,
        Ok(Err(_)) => 2,
        Err(_) => 3,
    }
}

#[cfg(test)]
mod private_log;

#[cfg(all(target_os = "ios", feature = "device-session"))]
mod device_session;
