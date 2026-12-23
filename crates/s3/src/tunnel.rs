//! Configure the internal `RustFS` tunnel for both the API and worker.

use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use rustls_pki_types::pem::PemObject as _;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use songbird_types::config::{S3Settings, Validate as _, Validator};

use crate::{Config, Tls};

fn certs(path: &Path) -> Result<Vec<CertificateDer<'static>>, &'static str> {
    let file = std::fs::File::open(path).map_err(|_| "S3 certificate file")?;
    let chain: Vec<_> = CertificateDer::pem_reader_iter(BufReader::new(file))
        .collect::<Result<_, _>>()
        .map_err(|_| "S3 certificate PEM")?;
    if chain.is_empty() {
        return Err("empty S3 certificate file");
    }
    Ok(chain)
}

impl Config {
    /// Build the attachment or vault client from validated service settings.
    /// Deployed services require mutual TLS in their top-level validation.
    ///
    /// # Errors
    /// Invalid or incomplete tunnel settings, unreadable credentials, or invalid PEM.
    pub fn from_settings(s: &S3Settings) -> Result<Self, &'static str> {
        let mut v = Validator::default();
        s.validate(&mut v);
        if !v.violations().is_empty() {
            return Err("invalid S3 settings");
        }
        let mut cfg = Self::new(
            s.addr.clone(),
            s.bucket.clone(),
            s.access_key.resolve().map_err(|_| "S3 access key")?,
            s.secret_key.resolve().map_err(|_| "S3 secret key")?,
        );
        let (Some(ca), Some(domain)) = (&s.tls_ca, &s.tls_domain) else {
            return Ok(cfg);
        };
        ServerName::try_from(domain.as_str()).map_err(|_| "invalid S3 tls_domain")?;
        let mut roots = rustls::RootCertStore::empty();
        for cert in certs(ca)? {
            roots.add(cert).map_err(|_| "S3 root certificate")?;
        }
        let client = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| "S3 TLS protocol")?
        .with_root_certificates(roots);
        let config = match (&s.tls_cert, &s.tls_key) {
            (Some(cert), Some(key)) => {
                let pem = key.resolve().map_err(|_| "S3 tls_key")?;
                let key = PrivateKeyDer::from_pem_slice(pem.expose().as_bytes())
                    .map_err(|_| "invalid S3 tls_key PEM")?;
                client
                    .with_client_auth_cert(certs(cert)?, key)
                    .map_err(|_| "S3 client identity")?
            }
            (None, None) => client.with_no_client_auth(),
            _ => return Err("incomplete S3 client identity"),
        };
        cfg.tls = Some(Tls {
            config: Arc::new(config),
            server_name: domain.clone(),
        });
        cfg.host.clone_from(domain);
        Ok(cfg)
    }
}
