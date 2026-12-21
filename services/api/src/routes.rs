//! Route on the original URI. In particular, never strip a prefix or decode a path
//! before checking a device signature. Each family owns its auth and byte budgets.
use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::routing::{any, delete, get, post, put};
use hyper::{Method, StatusCode};

use crate::{App, empty, gifs, links, maps, media, packs, places};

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

async fn missing() -> hyper::Response<crate::Body> {
    empty(StatusCode::NOT_FOUND)
}

async fn token_keys(State(app): State<Arc<App>>) -> hyper::Response<crate::Body> {
    match &app.plans.redeemer {
        Some(r) => crate::json(StatusCode::OK, &r.public_keys()),
        None => empty(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// Build the HTTP routes once per listener. The caller supplies
/// [`crate::registration::Peer`] from the accepted socket in request extensions.
/// Never derive this address from an HTTP header.
pub fn router(app: Arc<App>) -> Router {
    let mut routes = Router::new()
        .route(
            "/v1/push",
            put(handler!(push_register)).delete(handler!(push_delete)),
        )
        .route("/v1/account", delete(handler!(remove_account)))
        .route("/v1/messages", put(handler!(put_message)))
        .route(
            "/v1/entitlements",
            get(handler!(entitlements)).head(missing),
        )
        .route("/v1/entitlements/redeem", post(handler!(redeem)))
        .route("/v1/tokens/keys", get(token_keys).head(missing))
        .route("/v1/registration", post(handler!(register_account)))
        .route("/v1/registration/challenge", post(handler!(challenge)))
        .route("/v1/invites/status", post(handler!(invite_status)))
        .route(
            "/v1/invites",
            get(handler!(invites))
                .head(missing)
                .post(handler!(invites))
                .delete(handler!(invites)),
        )
        .route("/v1/reports", post(handler!(report)))
        .route("/v1/supervision/update", any(handler!(supervision_update)))
        .route("/v1/calls", post(handler!(calls)))
        .route("/v1/calls/", post(handler!(calls)))
        .route("/v1/calls/{*rest}", post(handler!(calls)));

    // A catch-all needs at least one byte after '/'. Register the empty suffix
    // explicitly so each handler keeps its original rejection semantics.
    for (root, include_root, handler) in [
        ("/v1/attachments", true, any(handler!(media::route))),
        ("/v1/media", false, any(handler!(media::serve))),
        ("/v1/packs", true, any(handler!(packs::route))),
        ("/v1/gifs", false, any(handler!(gifs::route))),
        ("/v1/maps", false, any(handler!(maps::route))),
        ("/v1/places", false, any(handler!(places::route))),
        ("/v1/family", true, any(handler!(family))),
        ("/v1/support", false, any(handler!(support))),
        ("/v1/storage", true, any(handler!(storage))),
        ("/v1/vault", true, any(handler!(vault))),
        ("/v1/profile", true, any(handler!(profiles))),
        ("/v1/username", true, any(handler!(usernames))),
        ("/v1/kt", false, any(handler!(kt))),
        ("/v1/provisioning", true, any(handler!(devices))),
        ("/v1/devices", true, any(handler!(devices))),
        ("/v1/account", false, any(handler!(factors))),
    ] {
        if include_root {
            routes = routes.route(root, handler.clone());
        }
        routes = routes
            .route(&format!("{root}/"), handler.clone())
            .route(&format!("{root}/{{*rest}}"), handler);
    }
    for path in [
        "/v1/messages/sealed",
        "/v1/ephemeral/sealed",
        "/v1/certificate",
    ] {
        routes = routes.route(path, any(handler!(profiles)));
    }
    for path in [
        "/v1/keys",
        "/v1/keys/fetch",
        "/v1/keypackages",
        "/v1/keypackages/fetch",
    ] {
        routes = routes.route(path, any(handler!(keys)));
    }
    for path in ["/v1/blocks", "/v1/account/requests"] {
        routes = routes.route(path, any(handler!(requests)));
    }
    for path in [
        "/v1/account/settings",
        "/v1/account/discoverable",
        "/v1/account/groups",
        "/v1/supervision",
    ] {
        routes = routes.route(path, any(handler!(account_settings)));
    }
    for path in ["/v1/account/recover", "/v1/account/recover/token"] {
        routes = routes.route(path, post(handler!(recovery)).fallback(handler!(factors)));
    }
    group_routes(routes)
        .fallback(|req: Request| async move {
            if req.method() == Method::GET
                && let Some(page) = links::route(req.uri().path())
            {
                return page;
            }
            missing().await
        })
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
    for path in GROUP_PATHS {
        routes = routes.route(path, post(handler!(groups)));
    }
    routes
}

#[cfg(feature = "legacy-groups")]
const GROUP_PATHS: &[&str] = &[
    "/v1/groups",
    "/v1/groups/commit",
    "/v1/groups/state",
    "/v1/groups/access",
    "/v1/groups/propose",
    "/v1/groups/meta",
    "/v1/groups/log",
    "/v1/groups/avatar",
    "/v1/groups/avatar/fetch",
    "/v1/groups/links",
    "/v1/groups/links/revoke",
    "/v1/groups/links/open",
    "/v1/groups/join",
    "/v1/groups/requests",
    "/v1/groups/requests/list",
    "/v1/groups/requests/decline",
    "/v1/groups/ds",
    "/v1/communities",
    "/v1/communities/groups/add",
    "/v1/communities/groups/remove",
    "/v1/communities/meta",
    "/v1/communities/state",
    "/v1/communities/delete",
];
