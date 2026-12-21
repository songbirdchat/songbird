//! Route on the original URI. In particular, never strip a prefix or decode a path
//! before checking a device signature. Each family owns its auth and byte budgets.
mod anonymous;
mod operations;
pub(super) use anonymous::{Family, Support, Vault, VaultRead};
#[cfg(feature = "legacy-groups")]
mod legacy;
#[cfg(feature = "legacy-groups")]
pub(super) use legacy::GroupAction;
pub(super) use operations::{
    Call, ContactRequest, Device, Directory, Factor, Key, Profile, Setting, Storage, Username,
};

use std::sync::Arc;

use axum::Router;
use axum::extract::{FromRequest, Request, State};
use axum::routing::{delete, get, post, put};
use bytes::Bytes;
use hyper::StatusCode;
use songbird_types::DeviceId;

use crate::{App, empty, gifs, links, maps, media, packs, places};

type Reply = hyper::Response<crate::Body>;

// Take the untouched, streaming body. Extractors that consume it here would buffer
// uploads or change the bytes covered by the signature.
macro_rules! handler {
    ($method:ident) => {
        |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.$method(req).await)
        }
    };
    ($module:ident :: $method:ident) => {
        |State(app): State<Arc<App>>, req: Request| async move {
            app.finish($module::$method(&app, req).await)
        }
    };
}

pub(crate) fn peer(req: &Request) -> Result<std::net::IpAddr, crate::Refusal> {
    req.extensions()
        .get::<crate::registration::Peer>()
        .map(|p| p.0)
        .ok_or(crate::Refusal::Status(StatusCode::SERVICE_UNAVAILABLE))
}

impl axum::extract::FromRequestParts<Arc<App>> for crate::registration::Peer {
    type Rejection = Reply;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        app: &Arc<App>,
    ) -> Result<Self, Reply> {
        axum::Extension::<Self>::from_request_parts(parts, app)
            .await
            .map(|axum::Extension(peer)| peer)
            .map_err(|_| app.finish(Err(crate::Refusal::Status(StatusCode::SERVICE_UNAVAILABLE))))
    }
}

// Protocol identifiers must be literal. Axum's Path normally accepts percent
// escapes and reports malformed input with a descriptive 400. Preserve the
// empty 404 contract and keep all path data out of errors.
pub(super) struct Literal<T>(pub T);

impl<T: serde::de::DeserializeOwned + Send> axum::extract::FromRequestParts<Arc<App>>
    for Literal<T>
{
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        app: &Arc<App>,
    ) -> Result<Self, StatusCode> {
        if parts.uri.path().contains('%') {
            return Err(StatusCode::NOT_FOUND);
        }
        axum::extract::Path::<T>::from_request_parts(parts, app)
            .await
            .map(|axum::extract::Path(value)| Self(value))
            .map_err(|_| StatusCode::NOT_FOUND)
    }
}

// Use only where authentication is the first step. Feature checks, admission
// budgets and streaming endpoints that precede authentication stay local.
struct Signed {
    device: DeviceId,
    body: Bytes,
}

impl FromRequest<Arc<App>> for Signed {
    type Rejection = Reply;

    async fn from_request(req: Request, app: &Arc<App>) -> Result<Self, Reply> {
        app.authenticate_json(req)
            .await
            .map(|(device, body)| Self { device, body })
            .map_err(|error| app.finish(Err(error)))
    }
}

async fn push_register(State(app): State<Arc<App>>, signed: Signed) -> Reply {
    app.finish(app.put_push(signed.device, &signed.body).await)
}

async fn push_delete(State(app): State<Arc<App>>, signed: Signed) -> Reply {
    app.finish(app.push_delete(signed.device).await)
}

async fn entitlements(State(app): State<Arc<App>>, signed: Signed) -> Reply {
    app.finish(app.entitlements(signed.device).await)
}

async fn remove_account(State(app): State<Arc<App>>, signed: Signed) -> Reply {
    app.finish(app.delete_account(signed.device).await)
}

pub(super) async fn missing() -> hyper::Response<crate::Body> {
    empty(StatusCode::NOT_FOUND)
}

async fn token_keys(State(app): State<Arc<App>>) -> hyper::Response<crate::Body> {
    match &app.plans.redeemer {
        Some(r) => crate::json(StatusCode::OK, &r.public_keys()),
        None => empty(StatusCode::SERVICE_UNAVAILABLE),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Invite {
    Allowance,
    Create,
    Revoke,
}

/// Build the HTTP routes once per listener. The caller supplies
/// [`crate::registration::Peer`] from the accepted socket in request extensions.
/// Never derive this address from an HTTP header.
pub fn router(app: Arc<App>) -> Router {
    let invites = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.invites(op, req).await)
        }
    };
    let routes = Router::new()
        .merge(operations::routes())
        .merge(links::routes())
        .merge(media::routes())
        .merge(gifs::routes())
        .merge(anonymous::routes())
        .route("/v1/media/", get(handler!(media::serve)).head(missing))
        .route("/v1/media/{*id}", get(handler!(media::serve)).head(missing))
        .merge(packs::routes(app.media.is_some()))
        .route(
            "/v1/maps/v1/{z}/{x}/{y}",
            get(handler!(maps::route)).head(missing),
        )
        .route(
            "/v1/places/search",
            get(handler!(places::route)).head(missing),
        )
        .route("/v1/push", put(push_register).delete(push_delete))
        .route("/v1/account", delete(remove_account))
        .route("/v1/messages", put(handler!(put_message)))
        .route("/v1/entitlements", get(entitlements).head(missing))
        .route("/v1/entitlements/redeem", post(handler!(redeem)))
        .route("/v1/tokens/keys", get(token_keys).head(missing))
        .route("/v1/registration", post(handler!(register_account)))
        .route("/v1/registration/challenge", post(handler!(challenge)))
        .route("/v1/invites/status", post(handler!(invite_status)))
        .route(
            "/v1/invites",
            get(invites(Invite::Allowance))
                .head(missing)
                .post(invites(Invite::Create))
                .delete(invites(Invite::Revoke)),
        )
        .route("/v1/reports", post(handler!(report)))
        .route(
            "/v1/supervision/update",
            put(handler!(supervision_update)).fallback(async || StatusCode::METHOD_NOT_ALLOWED),
        );

    group_routes(routes)
        .fallback(missing)
        .method_not_allowed_fallback(missing)
        .with_state(app)
}

fn group_routes(mut routes: Router<Arc<App>>) -> Router<Arc<App>> {
    #[cfg(feature = "private-groups")]
    {
        routes = routes.route(
            songbird_proto::private_group::rpc::PATH,
            post(handler!(private_log)),
        );
    }
    #[cfg(feature = "legacy-groups")]
    {
        routes = routes.merge(legacy::routes());
    }
    routes
}
