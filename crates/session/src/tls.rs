//! The TLS every connection of the core uses: rustls with aws-lc-rs, TLS 1.3, Mozilla's roots
//! (`songbird_client::web_tls`).
//!
//! A development build may also trust one development machine's CA (D-0215, D-0221), and only
//! for that endpoint's own private addresses: a certificate for any other name is checked
//! against Mozilla's roots alone, and one of the endpoint's addresses against the development
//! CA alone. The CA is pinned here, never added to a trust store, so it can't vouch for anything
//! else, and a core built without the `dev-tls` feature refuses it.

use std::net::IpAddr;
use std::sync::Arc;

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use rustls_pki_types::pem::PemObject as _;
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};

use crate::endpoint::{Endpoint, EndpointError};

/// The TLS configuration for `endpoint`'s connections.
///
/// # Errors
/// [`EndpointError::Invalid`] when this device can't set up TLS; [`EndpointError::DevCa`] when a
/// development CA is given to a build without `dev-tls`, or isn't a CA certificate.
pub(crate) fn client_tls(endpoint: &Endpoint) -> Result<Arc<ClientConfig>, EndpointError> {
    let Some(ca) = &endpoint.dev_ca else {
        return songbird_client::web_tls().ok_or(EndpointError::Invalid("TLS"));
    };
    if !cfg!(feature = "dev-tls") {
        return Err(EndpointError::DevCa("this isn't a development build"));
    }
    pinned(ca, endpoint.dev_hosts())
}

/// Mozilla's roots for every name, and `ca` alone for `hosts`.
fn pinned(ca: &[u8], hosts: Vec<IpAddr>) -> Result<Arc<ClientConfig>, EndpointError> {
    let verifier = Pinned::new(ca, hosts)?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| EndpointError::Invalid("TLS"))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Checks the endpoint's own addresses against the development CA, every other name against
/// Mozilla's roots.
#[derive(Debug)]
struct Pinned {
    hosts: Vec<ServerName<'static>>,
    dev: Arc<WebPkiServerVerifier>,
    web: Arc<WebPkiServerVerifier>,
}

impl Pinned {
    fn new(ca: &[u8], hosts: Vec<IpAddr>) -> Result<Self, EndpointError> {
        if hosts.is_empty() {
            return Err(EndpointError::DevCa("the endpoint has no private address"));
        }
        let ca = CertificateDer::from_pem_slice(ca)
            .unwrap_or_else(|_| CertificateDer::from(ca.to_vec()));
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut dev_roots = RootCertStore::empty();
        dev_roots
            .add(ca)
            .map_err(|_| EndpointError::DevCa("the development CA isn't a CA certificate"))?;
        let dev =
            WebPkiServerVerifier::builder_with_provider(Arc::new(dev_roots), provider.clone())
                .build()
                .map_err(|_| EndpointError::DevCa("the development CA isn't a CA certificate"))?;
        let web_roots = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let web = WebPkiServerVerifier::builder_with_provider(Arc::new(web_roots), provider)
            .build()
            .map_err(|_| EndpointError::Invalid("TLS"))?;
        Ok(Self {
            hosts: hosts
                .into_iter()
                .map(|ip| ServerName::IpAddress(ip.into()))
                .collect(),
            dev,
            web,
        })
    }
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let verifier = if self.hosts.iter().any(|h| h == server_name) {
            &self.dev
        } else {
            &self.web
        };
        verifier.verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.web.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.web.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.web.supported_verify_schemes()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rcgen::{
        BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, KeyUsagePurpose, SanType,
    };

    /// A development CA: its certificate (PEM) and what issues under it.
    pub(crate) fn ca() -> (Vec<u8>, Issuer<'static, KeyPair>) {
        let key = KeyPair::generate().unwrap();
        let mut p = CertificateParams::new(Vec::<String>::new()).unwrap();
        p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        p.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let cert = p.self_signed(&key).unwrap();
        (cert.pem().into_bytes(), Issuer::new(p, key))
    }

    fn leaf(issuer: &Issuer<'_, KeyPair>, san: SanType) -> CertificateDer<'static> {
        let key = KeyPair::generate().unwrap();
        let mut p = CertificateParams::new(Vec::<String>::new()).unwrap();
        p.subject_alt_names = vec![san];
        p.signed_by(&key, issuer).unwrap().der().clone()
    }

    fn check(v: &Pinned, cert: &CertificateDer<'_>, name: &str) -> bool {
        let name = ServerName::try_from(name.to_owned()).unwrap();
        v.verify_server_cert(cert, &[], &name, &[], UnixTime::now())
            .is_ok()
    }

    #[test]
    fn the_development_ca_vouches_for_the_endpoints_addresses_alone() {
        let (pem, issuer) = ca();
        let lan: IpAddr = "192.168.1.20".parse().unwrap();
        assert!(pinned(&pem, vec![lan]).is_ok());
        let v = Pinned::new(&pem, vec![lan]).unwrap();
        let for_lan = leaf(&issuer, SanType::IpAddress(lan));
        assert!(check(&v, &for_lan, "192.168.1.20"));
        // Another private address the endpoint doesn't have: Mozilla's roots, which refuse.
        let other = leaf(&issuer, SanType::IpAddress("10.0.0.5".parse().unwrap()));
        assert!(!check(&v, &other, "10.0.0.5"));
        // A public name, even one the development CA signed: Mozilla's roots alone.
        let public = leaf(
            &issuer,
            SanType::DnsName("api.songbird.chat".try_into().unwrap()),
        );
        assert!(!check(&v, &public, "api.songbird.chat"));
        // The endpoint's address with a certificate for another one.
        assert!(!check(&v, &other, "192.168.1.20"));
        // The endpoint's address with a certificate from another CA.
        let (_, stranger) = ca();
        assert!(!check(
            &v,
            &leaf(&stranger, SanType::IpAddress(lan)),
            "192.168.1.20"
        ));
    }

    #[test]
    fn a_development_ca_needs_a_ca_and_an_address() {
        let (pem, _) = ca();
        assert!(pinned(&pem, Vec::new()).is_err());
        assert!(pinned(b"junk", vec!["10.0.0.1".parse().unwrap()]).is_err());
    }
}
