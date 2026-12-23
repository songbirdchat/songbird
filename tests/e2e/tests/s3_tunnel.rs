//! Exercise the client used for both attachment and vault buckets against a tunnel
//! that requires a client certificate. No external endpoints or deployment keys.
#![allow(clippy::unwrap_used, reason = "generated local test PKI")]

use rustls::server::WebPkiClientVerifier;
use rustls_pki_types::{PrivatePkcs8KeyDer, ServerName};
use songbird_api::config::S3Settings;
use songbird_s3::Config;
use songbird_types::{SecretRef, config::load_from_parts};
use std::sync::Arc;

fn settings(extra: &str) -> Result<S3Settings, songbird_types::ConfigError> {
    let source = format!(
        r#"
addr = "127.0.0.1:9010"
bucket = "test-attachments"
access_key = {{ env = "SB_TEST_ACCESS" }}
secret_key = {{ env = "SB_TEST_SECRET" }}
{extra}
"#
    );
    load_from_parts(&source, Vec::<(String, String)>::new(), "SONGBIRD")
}

#[test]
fn incomplete_tunnels_fail_closed() {
    let tls = "tls_ca = 'root.pem'\ntls_domain = 'rustfs.test'";
    let cert = "tls_cert = 'client.pem'";
    let key = "tls_key = { file = 'client.key' }";
    assert!(!settings("").unwrap().has_mtls());
    assert!(!settings(tls).unwrap().has_mtls());
    for bad in [
        "tls_domain = 'rustfs.test'".to_owned(),
        "tls_ca = 'root.pem'".to_owned(),
        format!("{cert}\n{key}"),
        format!("{tls}\n{cert}"),
        format!("{tls}\n{key}"),
        format!("{tls}\n{cert}\ntls_key = 'inline'"),
    ] {
        assert!(settings(&bad).is_err());
    }
    assert!(
        settings(&format!("{tls}\n{cert}\n{key}"))
            .unwrap()
            .has_mtls()
    );
}

#[tokio::test]
async fn tunnel_receives_the_configured_client_leaf() {
    let ca_key = rcgen::KeyPair::generate().unwrap();
    let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let ca = params.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::from_params(&params, &ca_key);
    let leaf = |name: &str| {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec![name.to_owned()])
            .unwrap()
            .signed_by(&key, &issuer)
            .unwrap();
        (cert, key)
    };
    let (server, server_key) = leaf("rustfs.test");
    let (client, client_key) = leaf("api.test");
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca.der().clone()).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .unwrap();
    let server = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![server.der().clone()],
            PrivatePkcs8KeyDer::from(server_key.serialize_der()).into(),
        )
        .unwrap();
    let accept = tokio_rustls::TlsAcceptor::from(Arc::new(server));
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, data: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, data).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        path
    };
    let mut s = settings("").unwrap();
    s.access_key = SecretRef::File(write("access", "fixture"));
    s.secret_key = SecretRef::File(write("secret", "fixture"));
    s.tls_ca = Some(write("ca.pem", &ca.pem()));
    s.tls_domain = Some("rustfs.test".into());
    s.tls_cert = Some(write("client.pem", &client.pem()));
    s.tls_key = Some(SecretRef::File(write(
        "client.key",
        &client_key.serialize_pem(),
    )));
    let cfg = Config::from_settings(&s).unwrap();
    assert_eq!(cfg.host, "rustfs.test");
    let tls = cfg.tls.unwrap();
    let connect = tokio_rustls::TlsConnector::from(tls.config);
    let (a, b) = tokio::io::duplex(8192);
    let (accepted, connected) = tokio::join!(
        accept.accept(a),
        connect.connect(ServerName::try_from(tls.server_name).unwrap(), b)
    );
    connected.unwrap();
    let accepted = accepted.unwrap();
    assert_eq!(
        accepted.get_ref().1.peer_certificates().unwrap(),
        &[client.der().clone()]
    );
    s.tls_key = Some(SecretRef::File(write(
        "other.key",
        &server_key.serialize_pem(),
    )));
    assert!(Config::from_settings(&s).is_err());
}

#[test]
fn deployed_api_requires_a_tunnel_identity() {
    let source = r#"
[common]
environment = "dev"
admin_listen = "127.0.0.1:9102"
[api]
listen = "127.0.0.1:8443"
server_name = "api.test"
push_public_key = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
push_index_secret = { env = "SB_TEST_INDEX" }
[api.surrealdb]
addr = "127.0.0.1:47800"
host = "localhost"
user = "root"
pass = { env = "SB_TEST_DB" }
[api.valkey_hot]
addr = "127.0.0.1:47379"
pass = { env = "SB_TEST_HOT" }
[api.jobs]
secret = { env = "SB_TEST_JOB" }
[api.jobs.valkey]
addr = "127.0.0.1:47380"
pass = { env = "SB_TEST_JOBS" }
[api.s3]
addr = "127.0.0.1:9010"
bucket = "test-attachments"
access_key = { env = "SB_TEST_ACCESS" }
secret_key = { env = "SB_TEST_SECRET" }
tls_domain = "rustfs.test"
tls_ca = "ca.pem"
"#;
    let load = |env| {
        load_from_parts::<songbird_api::ApiConfig, _>(
            &source.replace("dev", env),
            Vec::<(String, String)>::new(),
            "SONGBIRD",
        )
    };
    load("dev").unwrap();
    for env in ["staging", "production"] {
        let err = load(env).unwrap_err();
        assert!(err.to_string().contains("api.s3.tls_cert"), "{err}");
    }
}
