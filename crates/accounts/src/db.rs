//! A SurrealDB handle that reconnects (the RPC client closes on any connection failure and
//! leaves reconnecting to its owner), and the shared `[*.surrealdb]` settings.

use std::io::BufReader;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject as _;
use serde::Deserialize;
use songbird_surreal::{Client, Config, RpcError, Value};
use songbird_types::config::{Validate, Validator};
use songbird_types::secret::SecretRef;

/// `[*.surrealdb]`: where the registry lives.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurrealSettings {
    /// `host:port` of the RPC endpoint.
    pub addr: String,
    /// Host name for TLS and the `Host` header.
    pub host: String,
    /// PEM CA certificate for the server's TLS (required outside development).
    #[serde(default)]
    pub tls_ca: Option<PathBuf>,
    /// User.
    pub user: String,
    /// Password.
    pub pass: SecretRef,
    /// Namespace.
    #[serde(default = "default_ns")]
    pub namespace: String,
    /// Database.
    #[serde(default = "default_ns")]
    pub database: String,
    /// Connect and per-request timeout.
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

fn default_ns() -> String {
    "songbird".into()
}

const fn default_timeout_ms() -> u64 {
    5_000
}

impl Validate for SurrealSettings {
    fn validate(&self, v: &mut Validator) {
        v.check(
            songbird_types::dns::is_valid_host(self.host.as_bytes()),
            "host",
            "must be a DNS host name",
        );
        v.check(!self.addr.is_empty(), "addr", "must be host:port");
        v.check(
            (100..=60_000).contains(&self.timeout_ms),
            "timeout_ms",
            "must be in 100..=60000",
        );
    }
}

impl SurrealSettings {
    /// Reads the CA and password and builds the client configuration.
    ///
    /// # Errors
    /// A file or secret could not be read.
    pub fn config(&self) -> Result<Config, DbError> {
        let tls = match &self.tls_ca {
            None => None,
            Some(path) => {
                let file = std::fs::File::open(path).map_err(|_| DbError::Settings("tls_ca"))?;
                let mut roots = rustls::RootCertStore::empty();
                for cert in CertificateDer::pem_reader_iter(BufReader::new(file)) {
                    roots
                        .add(cert.map_err(|_| DbError::Settings("tls_ca"))?)
                        .map_err(|_| DbError::Settings("tls_ca"))?;
                }
                let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
                let cfg = rustls::ClientConfig::builder_with_provider(provider)
                    .with_protocol_versions(&[&rustls::version::TLS13])
                    .map_err(|_| DbError::Settings("tls"))?
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                Some(Arc::new(cfg))
            }
        };
        Ok(Config {
            addr: self.addr.clone(),
            host: self.host.clone(),
            tls,
            user: self.user.clone(),
            pass: self
                .pass
                .resolve()
                .map_err(|_| DbError::Settings("pass"))?
                .expose()
                .to_owned(),
            namespace: self.namespace.clone(),
            database: self.database.clone(),
            timeout: Duration::from_millis(self.timeout_ms),
            max_message_bytes: 16 << 20,
        })
    }
}

/// The tag of a `THROW 'songbird:<tag>'` (ASCII letters and `_` only), if the message is one.
fn thrown_tag(message: &str) -> Option<&str> {
    let tag = message.split("songbird:").nth(1)?;
    let tag = tag
        .split(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
        .next()?;
    (!tag.is_empty()).then_some(tag)
}

/// The statement kind given to a transaction that lost a write conflict and may be retried.
pub(crate) const TRANSACTION_CONFLICT: &str = "TransactionConflict";

/// Database failures. Server messages can quote data: only kinds are shown.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// Settings could not be read.
    #[error("surrealdb settings: cannot read {0}")]
    Settings(&'static str),
    /// Connection or request failure.
    #[error("surrealdb: {0}")]
    Rpc(#[from] RpcError),
    /// A statement failed (its kind; the message is never shown).
    #[error("surrealdb statement failed ({0})")]
    Statement(String),
}

/// A reconnecting SurrealDB handle.
pub struct Db {
    #[cfg(feature = "compio-rpc")]
    native: bool,
    cfg: Config,
    current: tokio::sync::Mutex<Option<Client>>,
    #[cfg(test)]
    failures: Option<tokio::sync::Mutex<std::collections::VecDeque<DbError>>>,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

impl Db {
    /// Registry RPC on Compio, including reconnects.
    ///
    /// # Errors
    /// Returns connection or scoped login errors.
    #[cfg(feature = "compio-rpc")]
    pub async fn connect_compio(cfg: Config) -> Result<Self, DbError> {
        let c = Client::connect_compio(&cfg).await?;
        Ok(Self {
            cfg,
            native: true,
            current: tokio::sync::Mutex::new(Some(c)),
            #[cfg(test)]
            failures: None,
        })
    }

    /// Connects now (a bad address or password fails at start-up).
    ///
    /// # Errors
    /// [`DbError`].
    pub async fn connect(cfg: Config) -> Result<Self, DbError> {
        let c = Client::connect(&cfg).await?;
        Ok(Self {
            cfg,
            #[cfg(feature = "compio-rpc")]
            native: false,
            current: tokio::sync::Mutex::new(Some(c)),
            #[cfg(test)]
            failures: None,
        })
    }

    /// The configuration this handle connects with (a second, independent connection to the
    /// same database: tests of concurrent writers).
    ///
    /// # Errors
    /// Never; a `Result` for symmetry with [`SurrealSettings::config`].
    pub fn config_clone(&self) -> Result<Config, DbError> {
        Ok(self.cfg.clone())
    }

    async fn client(&self) -> Result<Client, DbError> {
        let mut cur = self.current.lock().await;
        if let Some(c) = cur.as_ref()
            && !c.is_closed()
        {
            return Ok(c.clone());
        }
        #[cfg(feature = "compio-rpc")]
        let c = if self.native {
            Client::connect_compio(&self.cfg).await?
        } else {
            Client::connect(&self.cfg).await?
        };
        #[cfg(not(feature = "compio-rpc"))]
        let c = Client::connect(&self.cfg).await?;
        *cur = Some(c.clone());
        Ok(c)
    }

    /// Runs `SurrealQL`; returns every statement's result. Any failed statement fails the call
    /// (with the first failure's kind, skipping the "not executed" ones a failed transaction
    /// adds). A dropped connection is replaced on the next call.
    ///
    /// # Errors
    /// [`DbError`].
    pub async fn query(
        &self,
        sql: &str,
        vars: Vec<(String, Value)>,
    ) -> Result<Vec<Value>, DbError> {
        #[cfg(test)]
        if let Some(failures) = &self.failures {
            return failures
                .lock()
                .await
                .pop_front()
                .map_or_else(|| Ok(Vec::new()), Err);
        }
        let c = self.client().await?;
        let results = c.query(sql, vars).await?;
        let mut out = Vec::with_capacity(results.len());
        // The real cause wins over the "not executed" cancellations a failed transaction adds.
        let mut cause: Option<String> = None;
        let mut cancelled: Option<String> = None;
        for r in results {
            match r {
                Ok(v) => out.push(v),
                Err(e) => {
                    // The message itself is never shown; an existing record is told apart by kind.
                    let kind = if e.message.contains("already exists") {
                        "AlreadyExists".to_owned()
                    } else if e.message.contains("Transaction conflict")
                        || e.message.contains("can be retried")
                    {
                        // SurrealDB 4 reports a write conflict at COMMIT as a `Query` error
                        // whose message says it can be retried (found by the invite race test).
                        TRANSACTION_CONFLICT.to_owned()
                    } else if let Some(tag) = thrown_tag(&e.message).filter(|_| e.kind == "Thrown")
                    {
                        // Our own `THROW 'songbird:<tag>'`: the tag is ours, never data.
                        format!("Thrown:{tag}")
                    } else {
                        e.kind.clone()
                    };
                    if e.message.contains("not executed")
                        || e.message.contains("failed transaction")
                    {
                        cancelled.get_or_insert(kind);
                    } else {
                        cause.get_or_insert(kind);
                    }
                    out.push(Value::Null);
                }
            }
        }
        let failure = cause.or(cancelled);
        match failure {
            Some(kind) => Err(DbError::Statement(kind)),
            None => Ok(out),
        }
    }

    /// Installs repeatable schema definitions shared by service replicas.
    /// Only call this for idempotent migrations, as earlier statements may have committed.
    ///
    /// # Errors
    /// Returns the original database failure for a non-conflict or exhausted retry budget.
    pub async fn install_schema(&self, schema: &'static str) -> Result<(), DbError> {
        // A cold schema install can outlast the entire write retry budget.
        // Start that budget on the first explicit conflict, so even a slow
        // initial request gets a retry. Subsequent attempts share one clock.
        let mut retries = None;
        loop {
            match self.exec(schema, Vec::new()).await {
                Err(error) if crate::is_conflict(&error) => {
                    let backoff = retries.get_or_insert_with(crate::Backoff::new);
                    if backoff.conflicted().await.is_err() {
                        return Err(error);
                    }
                }
                result => return result,
            }
        }
    }

    /// Runs `SurrealQL` and returns the first statement's result.
    ///
    /// # Errors
    /// [`DbError`].
    pub async fn query1(&self, sql: &str, vars: Vec<(String, Value)>) -> Result<Value, DbError> {
        Ok(self
            .query(sql, vars)
            .await?
            .into_iter()
            .next()
            .unwrap_or(Value::Null))
    }

    /// Runs `SurrealQL`, ignoring results.
    ///
    /// # Errors
    /// [`DbError`].
    pub async fn exec(&self, sql: &str, vars: Vec<(String, Value)>) -> Result<(), DbError> {
        self.query(sql, vars).await.map(|_| ())
    }
}

#[cfg(test)]
mod publication_tests {
    use super::*;
    use crate::{KeysUpdate, Registry, RegistryError};
    use songbird_types::{AccountId, DeviceId};

    // Return the specified database errors in order, then succeed. Never connect.
    fn registry(failures: impl IntoIterator<Item = DbError>) -> Registry {
        let cfg = Config {
            addr: String::new(),
            host: String::new(),
            tls: None,
            user: String::new(),
            pass: String::new(),
            namespace: String::new(),
            database: String::new(),
            timeout: Duration::ZERO,
            max_message_bytes: 0,
        };
        Registry::over(Db {
            cfg,
            #[cfg(feature = "compio-rpc")]
            native: false,
            current: tokio::sync::Mutex::new(None),
            failures: Some(tokio::sync::Mutex::new(failures.into_iter().collect())),
        })
    }

    fn rpc_conflict() -> DbError {
        DbError::Rpc(RpcError::Server {
            code: songbird_surreal::CODE_TRANSACTION_CONFLICT,
            message: String::new(),
        })
    }

    #[tokio::test]
    async fn multipart_writes_retry_conflicts_but_never_ambiguous_failures() {
        let object = songbird_jobs::ObjectKey([7; 32]);
        let idle = Duration::from_secs(30);
        let conflict = || {
            registry([
                rpc_conflict(),
                DbError::Statement(TRANSACTION_CONFLICT.into()),
            ])
        };
        let timeout = || registry([DbError::Rpc(RpcError::Timeout)]);

        // A successful empty result models a grant that expired during backoff.
        let (opened, spent, touched) = tokio::join!(
            async { conflict().set_grant_upload(&object, "part").await },
            async { conflict().spend_part(&object, 4).await },
            async { conflict().touch_grant(&object, idle).await },
        );
        assert!(matches!(opened, Ok(None)), "{opened:?}");
        assert!(matches!(spent, Ok(false)), "{spent:?}");
        assert!(touched.is_ok(), "{touched:?}");

        // A timeout may already have consumed the write budget.
        assert!(timeout().set_grant_upload(&object, "part").await.is_err());
        assert!(timeout().spend_part(&object, 4).await.is_err());
        assert!(timeout().touch_grant(&object, idle).await.is_err());
    }

    #[tokio::test]
    async fn blocking_retries_only_explicit_conflicts_and_preserves_policy() {
        let owner = [1; 16];
        let pair = [2; 16];
        let account = AccountId::from_bytes(owner);
        let conflict = || {
            registry([
                rpc_conflict(),
                DbError::Statement(TRANSACTION_CONFLICT.into()),
            ])
        };
        assert!(matches!(
            conflict().add_block(&owner, &pair).await,
            Ok(false)
        ));
        assert!(conflict().remove_block(&owner, &pair).await.is_ok());
        assert!(conflict().set_requests_off(&account, true).await.is_ok());
        let denied =
            |tag: &str| registry([rpc_conflict(), DbError::Statement(format!("Thrown:{tag}"))]);
        assert!(matches!(
            denied("full").add_block(&owner, &pair).await,
            Err(RegistryError::Full)
        ));
        assert!(matches!(
            denied("supervised").set_requests_off(&account, false).await,
            Err(RegistryError::Supervised)
        ));
        let lost = registry([DbError::Rpc(RpcError::Disconnected)]);
        assert!(lost.add_block(&owner, &pair).await.is_err());
    }

    #[tokio::test]
    async fn slow_initial_schema_install_still_gets_a_conflict_retry() {
        let db = registry([DbError::Statement(TRANSACTION_CONFLICT.into())]).db;
        // Hold the first reply longer than the ordinary write retry window.
        // Poll the installer first so the simulated delay is entirely in the
        // initial request, before the first conflict is known.
        let reply = db.failures.as_ref().unwrap().lock().await;
        let (result, ()) = tokio::join!(
            biased;
            db.install_schema("DEFINE TABLE IF NOT EXISTS t"),
            async move {
                tokio::time::sleep(crate::CONFLICT_BUDGET).await;
                drop(reply);
            }
        );
        result.unwrap();
    }

    #[tokio::test]
    async fn concurrent_schema_setup_retries_only_explicit_write_conflicts() {
        let db = registry([
            rpc_conflict(),
            DbError::Statement(TRANSACTION_CONFLICT.into()),
        ])
        .db;
        assert!(
            db.install_schema("DEFINE TABLE IF NOT EXISTS t")
                .await
                .is_ok()
        );
        let denied = registry([
            rpc_conflict(),
            DbError::Statement("PermissionDenied".into()),
        ])
        .db;
        assert!(
            matches!(denied.install_schema("DEFINE TABLE IF NOT EXISTS t").await,
            Err(DbError::Statement(kind)) if kind == "PermissionDenied")
        );
        let ambiguous = registry([DbError::Rpc(RpcError::Disconnected)]).db;
        assert!(matches!(
            ambiguous
                .install_schema("DEFINE TABLE IF NOT EXISTS t")
                .await,
            Err(DbError::Rpc(RpcError::Disconnected))
        ));
        assert!(
            registry([rpc_conflict()])
                .db
                .exec("CREATE t", Vec::new())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn profile_contention_retries_but_policy_and_version_rejections_stand() {
        let account = AccountId::from_bytes([1; 16]);
        let put = async |r: Registry| {
            r.put_profile_as(&account, 1, b"profile", &[2; 16], false, true)
                .await
        };
        assert!(
            put(registry([
                DbError::Statement(TRANSACTION_CONFLICT.into()),
                rpc_conflict()
            ]))
            .await
            .is_ok()
        );
        let rejected =
            |tag: &str| registry([rpc_conflict(), DbError::Statement(format!("Thrown:{tag}"))]);
        assert!(matches!(
            put(rejected("rollback")).await,
            Err(RegistryError::Rollback)
        ));
        assert!(matches!(
            put(rejected("primary")).await,
            Err(RegistryError::NotPrimary)
        ));
        assert!(matches!(
            put(rejected("supervised")).await,
            Err(RegistryError::Supervised)
        ));
    }

    #[tokio::test]
    async fn prekey_uploads_retry_rpc_conflicts_but_preserve_identity_checks() {
        let device = DeviceId::from_bytes([2; 16]);
        let put = async |r: Registry| r.put_keys(&device, &KeysUpdate::default(), 10).await;
        assert!(put(registry([rpc_conflict()])).await.is_ok());
        assert!(matches!(
            put(registry([DbError::Statement("Thrown:identity".into())])).await,
            Err(RegistryError::IdentityMismatch)
        ));
    }

    #[tokio::test]
    async fn package_uploads_retry_rpc_conflicts_but_never_ambiguous_failures() {
        let device = DeviceId::from_bytes([2; 16]);
        let packages = async |r: Registry| r.put_key_packages(&device, &[], None, 10).await;
        assert!(packages(registry([rpc_conflict()])).await.is_ok());
        assert!(matches!(
            packages(registry([DbError::Statement("AlreadyExists".into())])).await,
            Err(RegistryError::Duplicate)
        ));
        assert!(matches!(
            packages(registry([DbError::Statement("Thrown:full".into())])).await,
            Err(RegistryError::Full)
        ));
        assert!(
            packages(registry([DbError::Rpc(RpcError::Timeout)]))
                .await
                .is_err()
        );
    }
}
