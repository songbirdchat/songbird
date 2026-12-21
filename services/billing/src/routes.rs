//! Billing accepts opaque provider payloads. Enforce the budget before parsing
//! any JSON, form or signature, even on an unknown POST.
use super::{Billing, Body, MAX_BODY};
use axum::{
    Extension, Router,
    body::{Bytes, to_bytes},
    extract::{FromRequest, Request, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    routing::post,
};
use std::{net::IpAddr, sync::Arc};

type Reply = hyper::Response<Body>;
struct Payload(Bytes);

impl FromRequest<Arc<Billing>> for Payload {
    type Rejection = StatusCode;

    async fn from_request(req: Request, _: &Arc<Billing>) -> Result<Self, Self::Rejection> {
        to_bytes(req.into_body(), MAX_BODY)
            .await
            .map(Self)
            .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)
    }
}

pub(super) fn router(billing: Arc<Billing>) -> Router {
    Router::new()
        .route("/v1/billing/tokens", post(tokens))
        .route("/v1/billing/apple", post(apple))
        .route("/v1/billing/google", post(google))
        .route("/v1/billing/mollie/checkout", post(checkout))
        .route("/v1/billing/mollie/webhook", post(webhook))
        .route("/v1/billing/mollie/state", post(state))
        .route("/v1/billing/mollie/cancel", post(cancel))
        .route("/v1/billing/mollie/resume", post(resume))
        .fallback(post(async |_: Payload| StatusCode::NOT_FOUND).fallback(missing))
        .method_not_allowed_fallback(missing)
        .with_state(billing)
}

async fn missing() -> StatusCode {
    StatusCode::NOT_FOUND
}

async fn tokens(
    State(app): State<Arc<Billing>>,
    Extension(ip): Extension<IpAddr>,
    Payload(body): Payload,
) -> Reply {
    app.tokens(&body, ip).await
}

async fn apple(State(app): State<Arc<Billing>>, Payload(body): Payload) -> Reply {
    app.apple_notification(&body).await
}

async fn google(
    State(app): State<Arc<Billing>>,
    headers: HeaderMap,
    Payload(body): Payload,
) -> Reply {
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    app.google_notification(bearer, &body).await
}

async fn checkout(
    State(app): State<Arc<Billing>>,
    Extension(ip): Extension<IpAddr>,
    Payload(body): Payload,
) -> Reply {
    app.checkout(&body, ip).await
}

async fn webhook(State(app): State<Arc<Billing>>, Payload(body): Payload) -> Reply {
    app.mollie_webhook(&body).await
}

async fn state(
    State(app): State<Arc<Billing>>,
    Extension(ip): Extension<IpAddr>,
    Payload(body): Payload,
) -> Reply {
    app.mollie_state(&body, ip, false).await
}

async fn cancel(
    State(app): State<Arc<Billing>>,
    Extension(ip): Extension<IpAddr>,
    Payload(body): Payload,
) -> Reply {
    app.mollie_state(&body, ip, true).await
}

async fn resume(
    State(app): State<Arc<Billing>>,
    Extension(ip): Extension<IpAddr>,
    Payload(body): Payload,
) -> Reply {
    app.mollie_resume(&body, ip).await
}
