//! `songbird-proxy`: a censorship-resistant TLS relay for Songbird traffic.
//!
//! Anyone can run it (one container, one TLS certificate) to relay Songbird traffic in countries
//! that block Songbird's servers, in the style of the proxy support in Signal and WhatsApp. A client
//! opens TLS to the proxy's own domain and, inside that session, opens its normal TLS session to the
//! Songbird server. The proxy reads only the inner `ClientHello`'s SNI to pick an allowed upstream,
//! then forwards encrypted bytes. It logs nothing and stores nothing. See `deploy/proxy/README.md`.
//!
//! In `content` mode (D-0222, PROTOCOL §1.4) the same binary is instead the content relay apps
//! fetch link previews through: `CONNECT` to a public site on port 443, TLS end to end with the
//! site, so the site never sees the app's address and the relay sees only the host name.
#![forbid(unsafe_code)]

pub mod config;
pub mod content;
pub mod link;
pub mod relay;
pub mod sni;
