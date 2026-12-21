//! Explicit opt-in for selected successful HTTP reads. Errors retain their existing formats.
use super::{Body, json};
use bytes::Bytes;
use http_body_util::{BodyExt as _, Full};
use hyper::{
    HeaderMap, Response, StatusCode,
    header::{ACCEPT, CACHE_CONTROL, CONTENT_TYPE, HeaderValue, VARY},
};
use songbird_proto::compact::{Devices, Lookup, Read};

// This is an allowlist for the two exact client offers, not a general Accept parser.
pub(super) fn wants(headers: &HeaderMap, read: Read) -> bool {
    let mut values = headers.get_all(ACCEPT).iter();
    let Some(value) = values.next().and_then(|v| v.to_str().ok()) else {
        return false;
    };
    values.next().is_none()
        && (value.eq_ignore_ascii_case(read.accept()) || value.eq_ignore_ascii_case(read.mime()))
}

fn response(mut r: Response<Body>) -> Response<Body> {
    r.headers_mut()
        .append(VARY, HeaderValue::from_static("Accept"));
    r.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

fn binary(read: Read, b: Bytes) -> Response<Body> {
    let mut r = Response::new(Full::new(b).map_err(|e| match e {}).boxed_unsync());
    r.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(read.mime()));
    response(r)
}

pub(super) fn lookup(v: Lookup, compact: bool) -> Response<Body> {
    if compact {
        return binary(Read::Lookup, v.encode_body());
    }
    response(json(
        StatusCode::OK,
        &serde_json::json!({
            "salt":hex::encode(v.salt),"head":hex::encode(v.head),"proof":hex::encode(v.proof)
        }),
    ))
}

pub(super) fn audit(proof: Vec<u8>, compact: bool) -> Response<Body> {
    if compact {
        return binary(Read::Audit, proof.into());
    }
    response(json(
        StatusCode::OK,
        &serde_json::json!({"proof":hex::encode(proof)}),
    ))
}

pub(super) fn roots(v: Vec<[u8; 32]>, compact: bool) -> Response<Body> {
    if compact {
        return binary(Read::Roots, v.into_flattened().into());
    }
    response(json(
        StatusCode::OK,
        &serde_json::json!({"roots":v.iter().map(hex::encode).collect::<Vec<_>>()}),
    ))
}

pub(super) fn devices(v: Devices, compact: bool) -> Response<Body> {
    if compact {
        return binary(Read::Devices, v.encode_body());
    }
    let devices:Vec<_>=v.devices.into_iter().map(|d|serde_json::json!({
        "device":hex::encode(d.device), "auth_key":hex::encode(d.auth_key),
        "identity_key":d.identity_key.map(hex::encode), "primary":d.primary, "pending":d.pending,
        "confirm":d.confirm.map(hex::encode)
    })).collect();
    response(json(
        StatusCode::OK,
        &serde_json::json!({"devices":devices,"list_version":v.list_version}),
    ))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        reason = "test fixtures"
    )]
    use super::*;
    #[test]
    fn only_explicit_matching_accept_selects_binary() {
        let bytes = vec![0xab; 4];
        let mut h = HeaderMap::new();
        for value in [
            "*/*",
            "application/json",
            "application/octet-stream;q=0",
            "application/protobuf",
        ] {
            h.insert(ACCEPT, HeaderValue::from_static(value));
            assert!(!wants(&h, Read::Audit));
        }
        h.insert(ACCEPT, HeaderValue::from_static(Read::Audit.accept()));
        assert!(wants(&h, Read::Audit));
        assert!(!wants(&h, Read::Devices));
        h.append(ACCEPT, HeaderValue::from_static("application/json"));
        assert!(!wants(&h, Read::Audit));
        let r = audit(bytes, false);
        assert_eq!(r.headers()[CONTENT_TYPE], "application/json");
        assert_eq!(r.headers()[VARY], "Accept");
        assert_eq!(r.headers()[CACHE_CONTROL], "no-store");
    }

    #[tokio::test]
    async fn lookup_and_raw_responses_retain_original_bytes() {
        use http_body_util::BodyExt as _;
        let input = Lookup {
            salt: vec![1; 32].into(),
            head: vec![2; 113].into(),
            proof: vec![3; 1024].into(),
        };
        let r = lookup(input.clone(), true);
        assert_eq!(r.headers()[CONTENT_TYPE], Read::Lookup.mime());
        assert_eq!(r.headers()[VARY], "Accept");
        let body =
            |r: Response<Body>| async move { r.into_body().collect().await.unwrap().to_bytes() };
        assert_eq!(Lookup::parse(body(r).await), Some(input.clone()));
        let json: serde_json::Value =
            serde_json::from_slice(&body(lookup(input.clone(), false)).await).unwrap();
        assert_eq!(json["proof"], hex::encode(input.proof));
        assert_eq!(body(audit(vec![0, 255], true)).await.as_ref(), &[0, 255]);
        assert_eq!(
            body(roots(vec![[1; 32], [2; 32]], true)).await.as_ref(),
            [[1; 32], [2; 32]].concat()
        );
    }
}
