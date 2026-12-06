//! Where the backend is: the api, delivery and billing, and an optional proxy.

use serde_json::{Value, json};

/// The backend this core talks to. An account belongs to the endpoint it registered on, so the
/// vault keeps it from registration on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The api's base URL (`https://api.<domain>`; `http://` only to this machine).
    pub api: String,
    /// The api's configured `server_name`, which request signatures bind.
    pub api_name: String,
    /// Delivery's `host:port`.
    pub ws_addr: String,
    /// Delivery's configured `server_name`.
    pub ws_name: String,
    /// Billing's base URL (Prompt 11): a service of its own, never told the account.
    pub billing: String,
    /// A Songbird proxy (`host` or `host:port`, PROTOCOL §1.1) every request to these hosts and
    /// the delivery connection go through; `None` for direct connections.
    pub proxy: Option<String>,
}

/// Why an endpoint can't be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndpointError {
    /// An address isn't one.
    #[error("the server address isn't valid: {0}")]
    Invalid(&'static str),
    /// Plain HTTP or TCP to another machine: only this machine may be reached without TLS.
    #[error("only this computer may be reached without TLS")]
    PlainRefused,
}

/// Whether `host` (no port, brackets allowed) is this machine.
#[must_use]
pub(crate) fn is_loopback(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// The host of `host:port` (IPv6 in brackets).
#[must_use]
pub(crate) fn host_of_addr(addr: &str) -> &str {
    if let Some(rest) = addr.strip_prefix('[') {
        return rest.split(']').next().unwrap_or_default();
    }
    addr.rsplit_once(':').map_or(addr, |(h, _)| h)
}

/// (TLS, host, port, path-and-query) of an `http(s)://` URL. No user info, no fragments.
pub(crate) fn parse_url(url: &str) -> Result<(bool, String, u16, String), EndpointError> {
    let (tls, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(EndpointError::Invalid("not an http(s) URL"));
    };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) => rest.split_at(i),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || path.contains('#') {
        return Err(EndpointError::Invalid("URL"));
    }
    let path = if path.starts_with('?') {
        format!("/{path}")
    } else {
        path.to_owned()
    };
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (h, after) = rest
            .split_once(']')
            .ok_or(EndpointError::Invalid("IPv6 address"))?;
        let port = match after.strip_prefix(':') {
            Some(p) => p.parse().map_err(|_| EndpointError::Invalid("port"))?,
            None if after.is_empty() => default_port(tls),
            None => return Err(EndpointError::Invalid("URL")),
        };
        (h.to_owned(), port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (
                h.to_owned(),
                p.parse().map_err(|_| EndpointError::Invalid("port"))?,
            ),
            None => (authority.to_owned(), default_port(tls)),
        }
    };
    if host.is_empty() {
        return Err(EndpointError::Invalid("host"));
    }
    if !tls && !is_loopback(&host) {
        return Err(EndpointError::PlainRefused);
    }
    Ok((tls, host.to_ascii_lowercase(), port, path))
}

fn default_port(tls: bool) -> u16 {
    if tls { 443 } else { 80 }
}

impl Endpoint {
    /// Songbird's public servers under `domain`: `api.<domain>` over HTTPS and
    /// `ws.<domain>:443` for delivery.
    #[must_use]
    pub fn public(domain: &str) -> Self {
        Self {
            api: format!("https://api.{domain}"),
            api_name: format!("api.{domain}"),
            ws_addr: format!("ws.{domain}:443"),
            ws_name: format!("ws.{domain}"),
            billing: format!("https://billing.{domain}"),
            proxy: None,
        }
    }

    /// Checks every address: URLs parse, plain connections go only to this machine, and a
    /// proxy carries only TLS.
    ///
    /// # Errors
    /// [`EndpointError`] naming what is wrong.
    pub fn validate(&self) -> Result<(), EndpointError> {
        let (api_tls, ..) = parse_url(&self.api)?;
        let (billing_tls, ..) = parse_url(&self.billing)?;
        if self.api_name.is_empty() || self.ws_name.is_empty() {
            return Err(EndpointError::Invalid("server name"));
        }
        let ws_host = host_of_addr(&self.ws_addr);
        if ws_host.is_empty() || !self.ws_addr.contains(':') {
            return Err(EndpointError::Invalid("delivery address"));
        }
        if self.proxy.is_some() && !(api_tls && billing_tls) {
            // A proxy carries only TLS sessions.
            return Err(EndpointError::Invalid("a proxy needs https addresses"));
        }
        Ok(())
    }

    /// Whether delivery is reached over TLS: always, except plain TCP to this machine.
    #[must_use]
    pub fn delivery_tls(&self) -> bool {
        self.proxy.is_some() || !is_loopback(host_of_addr(&self.ws_addr))
    }

    /// Songbird's own hosts (lowercase), which the proxy carries when one is set.
    #[must_use]
    pub fn own_hosts(&self) -> Vec<String> {
        [&self.api, &self.billing]
            .into_iter()
            .filter_map(|u| parse_url(u).ok().map(|(_, h, ..)| h))
            .collect()
    }

    /// As kept in the vault.
    #[must_use]
    pub fn to_json(&self) -> Vec<u8> {
        json!({
            "api": self.api, "api_name": self.api_name,
            "ws_addr": self.ws_addr, "ws_name": self.ws_name,
            "billing": self.billing, "proxy": self.proxy,
        })
        .to_string()
        .into_bytes()
    }

    /// From the vault.
    #[must_use]
    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            api: s("api")?,
            api_name: s("api_name")?,
            ws_addr: s("ws_addr")?,
            ws_name: s("ws_name")?,
            billing: s("billing")?,
            proxy: s("proxy"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_connections_only_to_this_machine() {
        for h in ["127.0.0.1", "localhost", "LOCALHOST", "[::1]", "127.9.9.9"] {
            assert!(is_loopback(h), "{h}");
        }
        for h in [
            "ws.songbird.chat",
            "10.0.0.1",
            "localhost.evil.com",
            "[2a01::1]",
        ] {
            assert!(!is_loopback(h), "{h}");
        }
        assert_eq!(
            parse_url("http://10.0.0.1:8443/v1"),
            Err(EndpointError::PlainRefused)
        );
        assert!(parse_url("http://127.0.0.1:8443/v1").is_ok());
    }

    #[test]
    fn urls_split_strictly() {
        assert_eq!(
            parse_url("https://API.example.org:8443/v1/x?y=1").unwrap(),
            (true, "api.example.org".into(), 8443, "/v1/x?y=1".into())
        );
        assert_eq!(
            parse_url("https://example.org").unwrap(),
            (true, "example.org".into(), 443, "/".into())
        );
        assert_eq!(
            parse_url("http://[::1]:80/a").unwrap(),
            (false, "::1".into(), 80, "/a".into())
        );
        for bad in [
            "ftp://x",
            "https://user@x/",
            "https://:443/",
            "https://x:port/",
            "https://x/#frag",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn endpoints_round_trip_and_validate() {
        let mut e = Endpoint::public("songbird.chat");
        assert!(e.validate().is_ok());
        assert!(e.delivery_tls());
        assert_eq!(
            e.own_hosts(),
            ["api.songbird.chat", "billing.songbird.chat"]
        );
        e.proxy = Some("proxy.example:443".into());
        assert_eq!(Endpoint::from_json(&e.to_json()), Some(e.clone()));
        e.api = "http://127.0.0.1:8443".into();
        assert!(e.validate().is_err(), "a proxy carries TLS only");
        e.proxy = None;
        e.ws_addr = "127.0.0.1:9201".into();
        assert!(e.validate().is_ok());
        assert!(!e.delivery_tls());
    }
}
