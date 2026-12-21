//! What the bare domain serves so pack links (`https://<domain>/pack#…`) open the app:
//! Apple's and Google's association files, and a page for a phone without Songbird.
//!
//! The pack's key is in the link's fragment, which a browser never sends: this page learns only
//! that a pack link was opened, and keeps no log of it.

use bytes::Bytes;
use http_body_util::{BodyExt as _, Full};
use hyper::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HeaderValue};
use hyper::{Response, StatusCode};

use crate::Body;

/// The iOS app: its team and bundle identifier.
const APPLE_APP: &str = "69QGT49729.chat.songbird.app";

/// The Android app's package.
const ANDROID_PACKAGE: &str = "chat.songbird.app";

/// The SHA-256 of each certificate the Android app is signed with: the release key.
const ANDROID_CERTS: &[&str] = &[
    "60:82:F3:47:E3:FC:7E:78:E0:35:26:9F:04:97:0C:55:9F:73:C2:AC:52:B5:D4:11:7A:88:5A:87:79:3A:21:6C",
];

/// The page a pack link shows where Songbird isn't installed.
const PACK_PAGE: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>A sticker pack for Songbird</title>
<style>
  body { font: 17px/1.5 -apple-system, system-ui, sans-serif; margin: 0; display: grid;
         place-items: center; min-height: 100vh; background: #f4f3f8; color: #1b1a22; }
  main { max-width: 22rem; padding: 2rem; text-align: center; }
  h1 { font-size: 1.4rem; margin: 0 0 .5rem; }
  p { margin: .5rem 0; color: #5d5a6b; }
  @media (prefers-color-scheme: dark) {
    body { background: #0c0b10; color: #eceaf3; }
    p { color: #a29fb3; }
  }
</style>
</head>
<body>
<main>
<h1>A sticker pack for Songbird</h1>
<p>Open this link on a phone with Songbird installed to see the pack and add it.</p>
<p>Songbird is in testing: ask the person who sent it how to join.</p>
</main>
</body>
</html>
"#;

pub(super) fn routes<S: Clone + Send + Sync + 'static>() -> axum::Router<S> {
    use crate::routes::missing;
    use axum::routing::get;
    axum::Router::new()
        .route(
            "/.well-known/apple-app-site-association",
            get(async || json(&apple())).head(missing),
        )
        .route(
            "/.well-known/assetlinks.json",
            get(async || json(&android())).head(missing),
        )
        .route("/pack", get(async || page()).head(missing))
        .route("/pack/", get(async || page()).head(missing))
}

/// Apple's association: pack links open the iOS app.
fn apple() -> serde_json::Value {
    serde_json::json!({
        "applinks": {
            "details": [{
                "appIDs": [APPLE_APP],
                "components": [{ "/": "/pack", "comment": "Sticker pack links" }],
            }],
        },
    })
}

/// Google's association: the Android app may open this domain's links without asking.
fn android() -> serde_json::Value {
    serde_json::json!([{
        "relation": ["delegate_permission/common.handle_all_urls"],
        "target": {
            "namespace": "android_app",
            "package_name": ANDROID_PACKAGE,
            "sha256_cert_fingerprints": ANDROID_CERTS,
        },
    }])
}

fn json(v: &serde_json::Value) -> Response<Body> {
    let mut r = full(serde_json::to_vec(v).unwrap_or_default());
    let h = r.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    h.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    r
}

fn page() -> Response<Body> {
    let mut r = full(PACK_PAGE.as_bytes().to_vec());
    let h = r.headers_mut();
    h.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    h.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
    );
    h.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    r
}

fn full(body: Vec<u8>) -> Response<Body> {
    let mut r = Response::new(
        Full::new(Bytes::from(body))
            .map_err(|e| match e {})
            .boxed_unsync(),
    );
    *r.status_mut() = StatusCode::OK;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_association_files_name_the_apps() {
        let a = apple();
        assert_eq!(
            a["applinks"]["details"][0]["appIDs"][0],
            "69QGT49729.chat.songbird.app"
        );
        assert_eq!(a["applinks"]["details"][0]["components"][0]["/"], "/pack");
        let g = android();
        assert_eq!(g[0]["target"]["package_name"], "chat.songbird.app");
        let cert = g[0]["target"]["sha256_cert_fingerprints"][0]
            .as_str()
            .unwrap();
        assert_eq!(cert.split(':').count(), 32);
    }

    #[tokio::test]
    async fn only_these_paths_are_answered() {
        use tower_service::Service as _;
        let mut router = routes::<()>();
        for (path, status) in [
            ("/.well-known/apple-app-site-association", 200),
            ("/.well-known/assetlinks.json", 200),
            ("/pack", 200),
            ("/pack/", 200),
            ("/", 404),
            ("/packs", 404),
            ("/.well-known/other", 404),
            ("/v1/packs", 404),
        ] {
            let req = hyper::Request::get(path)
                .body(axum::body::Body::empty())
                .unwrap();
            assert_eq!(router.call(req).await.unwrap().status(), status, "{path}");
        }
    }
}
