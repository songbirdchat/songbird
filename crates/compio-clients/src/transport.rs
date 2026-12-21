use compio::{
    buf::{BufResult, IoBuf},
    io::{AsyncWrite as _, AsyncWriteExt as _},
    net::TcpStream,
};
use compio_tls::{TlsConnector, TlsStream};
use std::{net::SocketAddr, sync::Arc, time::Duration};

pub type Result<T> = std::result::Result<T, Error>;

/// Do not carry payloads, endpoints or remote error strings in diagnostic output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("invalid client configuration or command")]
    Invalid,
    #[error("wire limit exceeded")]
    Limit,
    #[error("invalid response")]
    Protocol,
    #[error("transport failed, operation outcome unknown")]
    Transport,
    #[error("deadline expired, operation outcome unknown")]
    Timeout,
    #[error("queue full")]
    Busy,
    #[error("worker stopped")]
    Closed,
    #[error("server refused authentication")]
    Auth,
    #[error("Redis command failed")]
    Redis,
    #[error("Redis redirect refused")]
    Redirect,
    #[error("Iggy status {0}")]
    Iggy(u32),
    #[error("Iggy partition incarnation changed")]
    Fenced,
}

impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Transport
    }
}
impl From<iggy_binary_protocol::error::WireError> for Error {
    fn from(_: iggy_binary_protocol::error::WireError) -> Self {
        Self::Protocol
    }
}

/// A fixed destination. Plain TCP is restricted to local development.
#[derive(Clone)]
pub struct Endpoint {
    pub(crate) addr: SocketAddr,
    tls: Option<(String, Arc<rustls::ClientConfig>)>,
    pub(crate) timeout: Duration,
}
impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("tls", &self.tls.is_some())
            .finish_non_exhaustive()
    }
}
impl Endpoint {
    pub fn loopback(addr: SocketAddr) -> Result<Self> {
        if !addr.ip().is_loopback() || addr.port() == 0 {
            return Err(Error::Invalid);
        }
        Ok(Self {
            addr,
            tls: None,
            timeout: Duration::from_secs(5),
        })
    }
    pub fn tls(
        addr: SocketAddr,
        domain: String,
        config: Arc<rustls::ClientConfig>,
    ) -> Result<Self> {
        if addr.port() == 0
            || config.enable_early_data
            || rustls::pki_types::ServerName::try_from(domain.as_str()).is_err()
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            addr,
            tls: Some((domain, config)),
            timeout: Duration::from_secs(5),
        })
    }
    pub fn with_timeout(mut self, d: Duration) -> Result<Self> {
        if d.is_zero() || d > Duration::from_secs(120) {
            return Err(Error::Invalid);
        }
        self.timeout = d;
        Ok(self)
    }
    pub(crate) async fn open(&self) -> Result<Socket> {
        let tcp = TcpStream::connect(self.addr).await?;
        tcp.set_nodelay(true)?;
        Ok(if let Some((name, config)) = &self.tls {
            Socket::Tls(Box::new(
                TlsConnector::from(config.clone())
                    .connect(name, tcp)
                    .await?,
            ))
        } else {
            Socket::Plain(tcp)
        })
    }
}

pub(crate) enum Socket {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}
impl Socket {
    pub(crate) async fn write<B: IoBuf>(&mut self, buf: B) -> Result<B> {
        let BufResult(result, buf) = match self {
            Self::Plain(s) => s.write_all(buf).await,
            Self::Tls(s) => s.write_all(buf).await,
        };
        result?;
        if let Self::Tls(s) = self {
            s.flush().await?;
        }
        Ok(buf)
    }
    pub(crate) async fn read<B: compio::buf::IoBufMut>(&mut self, buf: B) -> Result<B> {
        use compio::io::AsyncRead as _;
        let BufResult(result, buf) = match self {
            Self::Plain(s) => s.read(buf).await,
            Self::Tls(s) => s.read(buf).await,
        };
        if result? == 0 {
            return Err(Error::Transport);
        }
        Ok(buf)
    }
}
pub(crate) async fn deadline<T>(
    duration: Duration,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    compio::time::timeout(duration, work)
        .await
        .map_err(|_| Error::Timeout)?
}
