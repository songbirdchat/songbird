//! Link previews (GAP-2, D-0222, PROTOCOL §1.4): the sender's device fetches the page of the
//! first `https` link in a text through Songbird's content relay, reads its title and description,
//! and sends them inside the end-to-end encrypted message (`Message.previews`). Recipients never
//! fetch anything.
//!
//! The device opens TLS to the relay, asks it to `CONNECT <host>:443`, then runs its own TLS with
//! the site inside, checked against Mozilla's roots: the relay sees the host name and nothing of
//! the page, and the site sees the relay's address, never the device's. Only `https` links on port
//! 443 to DNS names are fetched. Nothing is fetched when the "Link previews" setting is off, when
//! the endpoint names no relay, or while a censorship proxy is set (the relay isn't reached
//! through it).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt as _, Empty};
use hyper_util::rt::TokioIo;
use rustls::ClientConfig;
use rustls_pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpStream;

use crate::conversation::LinkCard;
use crate::core::{Core, CoreError};
use crate::endpoint::{Endpoint, host_of_addr};

/// The whole fetch, redirects included.
const DEADLINE: Duration = Duration::from_secs(10);
/// Redirects followed.
const MAX_REDIRECTS: usize = 3;
/// The page's bytes read: its head is near the start.
const MAX_PAGE: usize = 256 * 1024;
/// Longest link fetched.
const MAX_URL: usize = 2_048;
/// What a preview keeps (bytes): the schema's limits are 512 and 2,048; a card shows less.
const MAX_TITLE: usize = 300;
const MAX_DESCRIPTION: usize = 600;
/// Previews kept for the composer and the send that follows it.
const CACHE: usize = 16;
/// How long a send waits for a preview the composer didn't fetch first.
const SEND_WAIT: Duration = Duration::from_secs(4);

/// Why a page gave no preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PreviewError {
    /// Not an `https` link on port 443 to a DNS name.
    #[error("not a link that is previewed")]
    NotPreviewed,
    /// The relay or the site couldn't be reached, refused, or took too long.
    #[error("the page couldn't be fetched")]
    Unreachable,
    /// The site's certificate wasn't valid for it.
    #[error("the site's certificate isn't valid")]
    Tls,
    /// Not an HTML page with a title.
    #[error("the page has nothing to show")]
    Empty,
}

/// The relay to fetch through: its `host:port`, the name its certificate carries, and the TLS
/// to it.
#[derive(Clone)]
pub(crate) struct Relay {
    pub(crate) addr: String,
    pub(crate) name: String,
    pub(crate) tls: Arc<ClientConfig>,
}

impl Relay {
    /// `endpoint`'s relay, if it names one and no proxy is set.
    pub(crate) fn of(endpoint: &Endpoint) -> Option<Self> {
        if endpoint.proxy.is_some() {
            return None;
        }
        let relay = endpoint.content_relay.as_deref()?;
        let addr = if relay.starts_with('[')
            || relay.rsplit_once(':').is_none_or(|(h, _)| h.contains(':'))
        {
            if relay.contains("]:") {
                relay.to_owned()
            } else {
                format!("{relay}:443")
            }
        } else {
            relay.to_owned()
        };
        let name = host_of_addr(&addr).to_owned();
        let tls = crate::tls::client_tls(endpoint).ok()?;
        Some(Self { addr, name, tls })
    }
}

/// A page to fetch: its host (lowercase), and its path and query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) path: String,
}

/// The first `https` link in `text`, as written (trailing punctuation left out).
#[must_use]
pub(crate) fn first_link(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
        .find_map(|w| {
            let at = w.find("https://")?;
            let w = w.get(at..)?;
            let w = w.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', ')', ']', '}']);
            (w.len() > "https://".len()).then(|| w.to_owned())
        })
}

/// `url` as a page the device may fetch: `https`, port 443, a DNS name with a dot, no user
/// info.
pub(crate) fn target(url: &str) -> Result<Target, PreviewError> {
    if url.len() > MAX_URL {
        return Err(PreviewError::NotPreviewed);
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| {
            url.get(..8)
                .filter(|s| s.eq_ignore_ascii_case("https://"))
                .and_then(|_| url.get(8..))
        })
        .ok_or(PreviewError::NotPreviewed)?;
    let (authority, path) = match rest.find(['/', '?', '#']) {
        Some(i) => rest.split_at(i),
        None => (rest, "/"),
    };
    let path = path.split('#').next().unwrap_or("/");
    let path = if path.is_empty() {
        "/".to_owned()
    } else if path.starts_with('?') {
        format!("/{path}")
    } else {
        path.to_owned()
    };
    if authority.contains('@') || authority.starts_with('[') {
        return Err(PreviewError::NotPreviewed);
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| PreviewError::NotPreviewed)?),
        None => (authority, 443),
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let dns = !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host.parse::<std::net::IpAddr>().is_err()
        && host.split('.').all(|l| {
            (1..=63).contains(&l.len())
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        });
    if !dns || port != 443 || path.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return Err(PreviewError::NotPreviewed);
    }
    Ok(Target { host, port, path })
}

/// What a page's head says about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Meta {
    pub(crate) title: String,
    pub(crate) description: String,
}

/// The preview of `url`: its page fetched through `relay` with `site_tls` (Mozilla's roots), its
/// redirects followed.
pub(crate) async fn fetch(
    relay: &Relay,
    site_tls: &Arc<ClientConfig>,
    url: &str,
) -> Result<LinkCard, PreviewError> {
    let fetching = async {
        // The card keeps the link as the text has it (recipients show a card only for a link
        // the text has), whatever the redirects lead to.
        let written = url;
        let mut url = url.to_owned();
        for _ in 0..=MAX_REDIRECTS {
            let t = target(&url)?;
            match get(relay, site_tls, &t).await? {
                Page::Html(html) => {
                    let meta = parse(&html);
                    if meta.title.is_empty() {
                        return Err(PreviewError::Empty);
                    }
                    return Ok(LinkCard {
                        url: written.to_owned(),
                        title: meta.title,
                        description: meta.description,
                    });
                }
                Page::Redirect(to) => url = resolve(&t, &to),
                Page::Other => return Err(PreviewError::Empty),
            }
        }
        Err(PreviewError::Unreachable)
    };
    tokio::time::timeout(DEADLINE, fetching)
        .await
        .map_err(|_| PreviewError::Unreachable)?
}

/// A redirect's `Location` against the page it came from.
fn resolve(from: &Target, location: &str) -> String {
    if location.starts_with("https://") || location.starts_with("http://") {
        location.to_owned()
    } else if let Some(rest) = location.strip_prefix("//") {
        format!("https://{rest}")
    } else if location.starts_with('/') {
        format!("https://{}{location}", from.host)
    } else {
        let base = from.path.rsplit_once('/').map_or("", |(b, _)| b);
        format!("https://{}{base}/{location}", from.host)
    }
}

/// What a fetch answered.
pub(crate) enum Page {
    /// An HTML page's first bytes.
    Html(Vec<u8>),
    /// Somewhere else.
    Redirect(String),
    /// Anything else.
    Other,
}

/// One `GET` of `t` through `relay`.
pub(crate) async fn get(
    relay: &Relay,
    site_tls: &Arc<ClientConfig>,
    t: &Target,
) -> Result<Page, PreviewError> {
    let tcp = TcpStream::connect(relay.addr.as_str())
        .await
        .map_err(|_| PreviewError::Unreachable)?;
    tcp.set_nodelay(true)
        .map_err(|_| PreviewError::Unreachable)?;
    let relay_name =
        ServerName::try_from(relay.name.clone()).map_err(|_| PreviewError::Unreachable)?;
    let mut outer = tokio_rustls::TlsConnector::from(Arc::clone(&relay.tls))
        .connect(relay_name, tcp)
        .await
        .map_err(|_| PreviewError::Unreachable)?;
    let authority = format!("{}:{}", t.host, t.port);
    outer
        .write_all(format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n").as_bytes())
        .await
        .map_err(|_| PreviewError::Unreachable)?;
    outer.flush().await.map_err(|_| PreviewError::Unreachable)?;
    if !connected(&mut outer).await? {
        return Err(PreviewError::Unreachable);
    }
    let mut site = (**site_tls).clone();
    site.alpn_protocols = vec![b"http/1.1".to_vec()];
    let name = ServerName::try_from(t.host.clone()).map_err(|_| PreviewError::NotPreviewed)?;
    let inner = tokio_rustls::TlsConnector::from(Arc::new(site))
        .connect(name, outer)
        .await
        .map_err(|_| PreviewError::Tls)?;
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(inner))
        .await
        .map_err(|_| PreviewError::Unreachable)?;
    let driver = tokio::spawn(conn);
    let host = if t.port == 443 {
        t.host.clone()
    } else {
        authority.clone()
    };
    let request = hyper::Request::builder()
        .method("GET")
        .uri(t.path.as_str())
        .header(hyper::header::HOST, host)
        // A plain browser-like request: no cookies, no referrer, nothing of the device.
        .header(
            hyper::header::USER_AGENT,
            "Mozilla/5.0 (compatible; link preview)",
        )
        .header(hyper::header::ACCEPT, "text/html,application/xhtml+xml")
        .header(hyper::header::ACCEPT_ENCODING, "identity")
        .body(Empty::<Bytes>::new())
        .map_err(|_| PreviewError::NotPreviewed)?;
    let res = sender
        .send_request(request)
        .await
        .map_err(|_| PreviewError::Unreachable)?;
    let status = res.status().as_u16();
    let header = |n: hyper::header::HeaderName| {
        res.headers()
            .get(n)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let page = if (300..400).contains(&status) {
        header(hyper::header::LOCATION).map_or(Page::Other, Page::Redirect)
    } else if status == 200
        && header(hyper::header::CONTENT_TYPE).is_some_and(|c| {
            let c = c.to_ascii_lowercase();
            c.starts_with("text/html") || c.starts_with("application/xhtml+xml")
        })
    {
        let mut body = res.into_body();
        let mut html = Vec::new();
        while html.len() < MAX_PAGE {
            match body.frame().await {
                Some(Ok(frame)) => {
                    if let Some(data) = frame.data_ref() {
                        html.extend_from_slice(data);
                    }
                }
                Some(Err(_)) => return Err(PreviewError::Unreachable),
                None => break,
            }
        }
        html.truncate(MAX_PAGE);
        Page::Html(html)
    } else {
        Page::Other
    };
    driver.abort();
    Ok(page)
}

/// Reads the relay's answer to `CONNECT` up to its blank line: whether it is `200`.
async fn connected<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S) -> Result<bool, PreviewError> {
    let mut head = Vec::with_capacity(64);
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= 1024
            || s.read(&mut byte)
                .await
                .map_err(|_| PreviewError::Unreachable)?
                == 0
        {
            return Err(PreviewError::Unreachable);
        }
        head.extend_from_slice(&byte);
    }
    Ok(head.starts_with(b"HTTP/1.1 200 ") || head.starts_with(b"HTTP/1.0 200 "))
}

// ------------------------------------------------------------------ reading the page's head

/// The title and description a page's head gives: Open Graph first (`og:title`,
/// `og:description`), then Twitter's cards, then `<title>` and `description`.
#[must_use]
pub(crate) fn parse(html: &[u8]) -> Meta {
    let text = String::from_utf8_lossy(html);
    // The head alone (or what came of it).
    let lower = text.to_ascii_lowercase();
    let end = lower
        .find("</head")
        .or_else(|| lower.find("<body"))
        .unwrap_or(text.len());
    let (text, lower) = (
        text.get(..end).unwrap_or_default(),
        lower.get(..end).unwrap_or_default(),
    );
    let mut found: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while let Some(i) = lower.get(at..).and_then(|s| s.find("<meta")) {
        let start = at + i;
        let Some(close) = lower.get(start..).and_then(|s| s.find('>')) else {
            break;
        };
        let tag = text.get(start + 5..start + close).unwrap_or_default();
        let attrs = attributes(tag);
        let key = attrs
            .iter()
            .find(|(k, _)| k == "property" || k == "name")
            .map(|(_, v)| v.to_ascii_lowercase());
        let content = attrs
            .iter()
            .find(|(k, _)| k == "content")
            .map(|(_, v)| v.clone());
        if let (Some(k), Some(v)) = (key, content) {
            found.push((k, v));
        }
        at = start + close + 1;
    }
    let get = |keys: &[&str]| {
        keys.iter().find_map(|k| {
            found
                .iter()
                .find(|(n, v)| n == k && !clean(v).is_empty())
                .map(|(_, v)| clean(v))
        })
    };
    let title = get(&["og:title", "twitter:title"]).or_else(|| {
        let s = lower.find("<title")?;
        let open = s + lower.get(s..)?.find('>')? + 1;
        let close = open + lower.get(open..)?.find("</title")?;
        Some(clean(text.get(open..close)?)).filter(|t| !t.is_empty())
    });
    let description = get(&["og:description", "twitter:description", "description"]);
    Meta {
        title: clip(&title.unwrap_or_default(), MAX_TITLE),
        description: clip(&description.unwrap_or_default(), MAX_DESCRIPTION),
    }
}

/// A tag's attributes (names lowercase, values with entities decoded).
fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag.trim_end_matches('/');
    loop {
        rest = rest.trim_start();
        let Some(eq) = rest.find('=') else { break };
        let name = rest
            .get(..eq)
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let after = rest.get(eq + 1..).unwrap_or_default().trim_start();
        let (value, next) = if let Some(q @ ('"' | '\'')) = after.chars().next() {
            let body = after.get(1..).unwrap_or_default();
            body.find(q).map_or((body, ""), |end| {
                (
                    body.get(..end).unwrap_or_default(),
                    body.get(end + 1..).unwrap_or_default(),
                )
            })
        } else {
            let end = after.find(char::is_whitespace).unwrap_or(after.len());
            (
                after.get(..end).unwrap_or_default(),
                after.get(end..).unwrap_or_default(),
            )
        };
        // A name may follow other bare words (`<meta charset=… name=…>` or boolean attributes).
        let name = name
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default()
            .to_owned();
        out.push((name, decode(value)));
        rest = next;
    }
    out
}

/// HTML's character references, the common named ones and numeric ones.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(rest.get(..i).unwrap_or_default());
        let after = rest.get(i + 1..).unwrap_or_default();
        let entity = after.find(';').filter(|e| *e <= 10).and_then(|e| {
            let name = after.get(..e)?;
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" | "#39" => '\'',
                "nbsp" => ' ',
                "mdash" => '—',
                "ndash" => '–',
                "hellip" => '…',
                "rsquo" => '\u{2019}',
                "lsquo" => '\u{2018}',
                "rdquo" => '\u{201d}',
                "ldquo" => '\u{201c}',
                _ => {
                    let n = name.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code).filter(|c| !c.is_control())?
                }
            };
            Some((c, e))
        });
        if let Some((c, e)) = entity {
            out.push(c);
            rest = after.get(e + 1..).unwrap_or_default();
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Entities decoded, tags dropped, whitespace and control characters folded to single spaces.
fn clean(s: &str) -> String {
    let decoded = decode(s);
    let mut out = String::with_capacity(decoded.len());
    let mut in_tag = false;
    for c in decoded.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            c if c.is_whitespace() || c.is_control() => {
                if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out.trim_end().to_owned()
}

/// `s` cut to at most `max` bytes on a character boundary, with an ellipsis when cut.
fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max.saturating_sub('…'.len_utf8());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", s.get(..end).unwrap_or_default().trim_end())
}

/// What a link gave when it was last fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fetched {
    /// Its preview.
    Card(LinkCard),
    /// Nothing to show (not a page, no title, a bad certificate).
    Nothing,
}

impl Fetched {
    fn card(self) -> Option<LinkCard> {
        match self {
            Self::Card(c) => Some(c),
            Self::Nothing => None,
        }
    }
}

/// Previews already fetched: the composer's, which the send then uses.
#[derive(Debug, Default)]
pub(crate) struct Cache(Mutex<Vec<(String, Fetched)>>);

impl Cache {
    pub(crate) fn get(&self, url: &str) -> Option<Fetched> {
        let list = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        list.iter().find(|(u, _)| u == url).map(|(_, c)| c.clone())
    }

    pub(crate) fn put(&self, url: String, card: Fetched) {
        let mut list = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        list.retain(|(u, _)| *u != url);
        if list.len() >= CACHE {
            list.remove(0);
        }
        list.push((url, card));
    }
}

impl Core {
    /// The preview of the first `https` link in `text`, for the composer to show before the
    /// text is sent; the send then carries the same one. `None` when "Link previews" is off,
    /// there is no such link, the page has nothing to show or can't be fetched, or no content
    /// relay is reachable (no relay named, or a proxy set).
    ///
    /// # Errors
    /// None today; a `Result` so screens treat it as every other call.
    pub async fn link_preview(&self, text: String) -> Result<Option<LinkCard>, CoreError> {
        Ok(self.preview_for(&text).await)
    }

    /// The preview a send carries: the composer's, or one fetched now within a few seconds.
    pub(crate) async fn preview_to_send(&self, text: &str) -> Option<LinkCard> {
        tokio::time::timeout(SEND_WAIT, self.preview_for(text))
            .await
            .ok()
            .flatten()
    }

    async fn preview_for(&self, text: &str) -> Option<LinkCard> {
        if !self.settings().get().link_previews {
            return None;
        }
        let url = first_link(text)?;
        if let Some(fetched) = self.shared().previews.get(&url) {
            return fetched.card();
        }
        let relay = Relay::of(self.shared().endpoint())?;
        let site = songbird_client::web_tls()?;
        match fetch(&relay, &site, &url).await {
            Ok(card) => {
                self.shared().previews.put(url, Fetched::Card(card.clone()));
                Some(card)
            }
            // A page that can't be fetched now may be later: not remembered.
            Err(PreviewError::Unreachable) => None,
            Err(e) => {
                log::info!("no link preview: {e}");
                self.shared().previews.put(url, Fetched::Nothing);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_https_link_is_the_one() {
        assert_eq!(
            first_link("see https://example.com/a?b=1, and https://other.org").as_deref(),
            Some("https://example.com/a?b=1")
        );
        assert_eq!(
            first_link("(https://example.com/x).").as_deref(),
            Some("https://example.com/x")
        );
        assert_eq!(first_link("http://example.com only"), None);
        assert_eq!(first_link("https:// nothing"), None);
    }

    #[test]
    fn only_https_pages_on_443_by_name_are_fetched() {
        assert_eq!(
            target("https://News.Example.com/path/a?q=1#frag"),
            Ok(Target {
                host: "news.example.com".into(),
                port: 443,
                path: "/path/a?q=1".into()
            })
        );
        assert_eq!(target("https://example.com").unwrap().path, "/");
        assert_eq!(target("https://example.com?x").unwrap().path, "/?x");
        for bad in [
            "http://example.com/",
            "https://192.168.1.1/",
            "https://[::1]/",
            "https://localhost/",
            "https://example.com:8443/",
            "https://user@example.com/",
            "https://exa mple.com/",
            "https://ex_ample.com/",
            "ftp://example.com/",
        ] {
            assert_eq!(target(bad), Err(PreviewError::NotPreviewed), "{bad}");
        }
        assert_eq!(
            target(&format!("https://example.com/{}", "a".repeat(3000))),
            Err(PreviewError::NotPreviewed)
        );
    }

    #[test]
    fn a_pages_head_gives_its_title_and_description() {
        let html = br#"<!doctype html><html><head>
            <meta charset="utf-8"><title>Fallback &amp; title</title>
            <meta property="og:title" content="The &quot;real&quot; title">
            <meta name='description' content='Plain description'>
            <meta property=og:description content="Open &#x47;raph&#39;s
               description">
            </head><body><meta property="og:title" content="not this"></body></html>"#;
        assert_eq!(
            parse(html),
            Meta {
                title: "The \"real\" title".into(),
                description: "Open Graph's description".into(),
            }
        );
        let plain = b"<html><head><TITLE>\n  Just   a <b>title</b>\n</TITLE></head>";
        assert_eq!(parse(plain).title, "Just a title");
        assert_eq!(parse(plain).description, "");
        assert_eq!(parse(b"no html at all").title, "");
        let long = format!(
            "<head><meta property=\"og:title\" content=\"{}\"></head>",
            "é".repeat(400)
        );
        let t = parse(long.as_bytes()).title;
        assert!(t.len() <= MAX_TITLE && t.ends_with('…'), "{t}");
    }

    #[test]
    fn redirects_resolve_against_the_page() {
        let from = target("https://example.com/news/today").unwrap();
        assert_eq!(resolve(&from, "/b"), "https://example.com/b");
        assert_eq!(resolve(&from, "c"), "https://example.com/news/c");
        assert_eq!(
            resolve(&from, "//cdn.example.org/x"),
            "https://cdn.example.org/x"
        );
        assert_eq!(resolve(&from, "https://other.org/"), "https://other.org/");
        // A redirect to plain HTTP isn't followed.
        assert_eq!(
            target(&resolve(&from, "http://example.com/")),
            Err(PreviewError::NotPreviewed)
        );
    }

    #[test]
    fn the_cache_keeps_the_latest() {
        let c = Cache::default();
        for i in 0..20 {
            c.put(format!("u{i}"), Fetched::Nothing);
        }
        assert_eq!(c.get("u0"), None);
        assert_eq!(c.get("u19"), Some(Fetched::Nothing));
    }

    /// A site on this machine answering `page` (an HTTP response) to every request, under a
    /// certificate for 127.0.0.1; and the TLS that trusts it.
    async fn site(page: &'static [u8]) -> (std::net::SocketAddr, Arc<ClientConfig>) {
        let ck = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
        let key = rustls_pki_types::PrivateKeyDer::Pkcs8(ck.signing_key.serialize_der().into());
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let server = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![ck.cert.der().clone()], key)
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (tcp, _) = listener.accept().await.unwrap();
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(mut tls) = acceptor.accept(tcp).await else {
                        return;
                    };
                    let mut req = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !req.ends_with(b"\r\n\r\n") {
                        match tls.read(&mut buf).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => req.extend_from_slice(&buf[..n]),
                        }
                    }
                    assert!(req.starts_with(b"GET /page HTTP/1.1\r\n"));
                    let _ = tls.write_all(page).await;
                    let _ = tls.shutdown().await;
                });
            }
        });
        let mut roots = rustls::RootCertStore::empty();
        roots.add(ck.cert.der().clone()).unwrap();
        let client = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        (addr, Arc::new(client))
    }

    /// A content relay on this machine (songbird-proxy's, reaching this machine for the test).
    async fn relay() -> (Relay, tempfile::TempDir) {
        use songbird_proxy::config::{ContentLimits, Limits, Mode, ProxyConfig, TlsConfig};
        let dir = tempfile::tempdir().unwrap();
        let ck = rcgen::generate_simple_self_signed(vec!["content.test".to_owned()]).unwrap();
        let (cert, key) = (dir.path().join("cert.pem"), dir.path().join("key.pem"));
        std::fs::write(&cert, ck.cert.pem()).unwrap();
        std::fs::write(&key, ck.signing_key.serialize_pem()).unwrap();
        std::fs::set_permissions(&key, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let config = ProxyConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            tls: TlsConfig {
                cert,
                key: songbird_types::SecretRef::File(key),
            },
            mode: Mode::Content,
            upstream: Vec::new(),
            limits: Limits::default(),
            content: ContentLimits::default(),
        };
        let acceptor = songbird_proxy::relay::tls_acceptor(&config.tls).unwrap();
        let listener = tokio::net::TcpListener::bind(config.listen).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let relay = songbird_proxy::content::ContentRelay::new(config, acceptor)
            .reaching_private_addresses_for_tests();
        tokio::spawn(Arc::new(relay).serve(
            listener,
            std::future::pending(),
            Duration::from_secs(1),
        ));
        let mut roots = rustls::RootCertStore::empty();
        roots.add(ck.cert.der().clone()).unwrap();
        let tls = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
        (
            Relay {
                addr: addr.to_string(),
                name: "content.test".into(),
                tls: Arc::new(tls),
            },
            dir,
        )
    }

    fn at(addr: std::net::SocketAddr) -> Target {
        Target {
            host: "127.0.0.1".into(),
            port: addr.port(),
            path: "/page".into(),
        }
    }

    #[tokio::test]
    async fn a_page_is_read_through_the_content_relay() {
        let (relay, _dir) = relay().await;
        let (addr, site_tls) = site(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n\
              <html><head><meta property=\"og:title\" content=\"Songbird ships\">\
              <meta property=\"og:description\" content=\"End to end.\"></head></html>",
        )
        .await;
        let Page::Html(html) = get(&relay, &site_tls, &at(addr)).await.unwrap() else {
            panic!("not the page");
        };
        assert_eq!(
            parse(&html),
            Meta {
                title: "Songbird ships".into(),
                description: "End to end.".into()
            }
        );
    }

    #[tokio::test]
    async fn redirects_and_other_answers_come_back_as_such() {
        let (relay, _dir) = relay().await;
        let (addr, site_tls) = site(
            b"HTTP/1.1 301 Moved\r\nLocation: /elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(matches!(
            get(&relay, &site_tls, &at(addr)).await,
            Ok(Page::Redirect(to)) if to == "/elsewhere"
        ));
        let (addr, site_tls) = site(
            b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(matches!(
            get(&relay, &site_tls, &at(addr)).await,
            Ok(Page::Other)
        ));
        // A site whose certificate the device doesn't trust.
        let (addr, _) = site(b"HTTP/1.1 200 OK\r\n\r\n").await;
        let (_, stranger) = site(b"").await;
        assert_eq!(
            get(&relay, &stranger, &at(addr)).await.err(),
            Some(PreviewError::Tls)
        );
    }
}
