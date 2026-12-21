//! Resolve each method and path once. Each operation stays in its own
//! authorization domain, including unsupported requests. In particular,
//! never route a failed signed read to the public reader.

use crate::App;
use axum::{
    Router,
    extract::{Request, State},
    routing::{any, delete, get, post, put},
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(crate) enum ContactRequest {
    Block,
    Unblock,
    Policy,
    SetPolicy,
    Unknown,
}
fn requests() -> Router<Arc<App>> {
    use ContactRequest as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.requests(op, req).await)
        }
    };
    Router::new()
        .route(
            "/v1/blocks",
            put(handle(Op::Block)).delete(handle(Op::Unblock)),
        )
        .route(
            "/v1/account/requests",
            get(handle(Op::Policy))
                .head(handle(Op::Unknown))
                .put(handle(Op::SetPolicy)),
        )
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Setting {
    Read,
    Discoverability,
    Groups,
    SetSupervision,
    Supervision,
    Unknown,
}
fn account_settings() -> Router<Arc<App>> {
    use Setting as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.account_settings(op, req).await)
        }
    };
    Router::new()
        .route(
            "/v1/account/settings",
            get(handle(Op::Read)).head(handle(Op::Unknown)),
        )
        .route("/v1/account/discoverable", put(handle(Op::Discoverability)))
        .route("/v1/account/groups", put(handle(Op::Groups)))
        .route(
            "/v1/supervision",
            put(handle(Op::SetSupervision))
                .get(handle(Op::Supervision))
                .head(handle(Op::Unknown)),
        )
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Factor {
    SetPin,
    ClearPin,
    Challenge,
    AddPasskey,
    DeletePasskey,
    List,
    Handover,
    Export,
    Inactivity,
    Unknown,
}
fn factors() -> Router<Arc<App>> {
    use Factor as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.factors(op, req).await)
        }
    };
    Router::new()
        .route(
            "/v1/account/pin",
            put(handle(Op::SetPin)).delete(handle(Op::ClearPin)),
        )
        .route(
            "/v1/account/passkeys/challenge",
            post(handle(Op::Challenge)),
        )
        .route(
            "/v1/account/passkeys",
            put(handle(Op::AddPasskey)).delete(handle(Op::DeletePasskey)),
        )
        .route(
            "/v1/account/factors",
            get(handle(Op::List)).head(handle(Op::Unknown)),
        )
        .route("/v1/account/handover", post(handle(Op::Handover)))
        .route(
            "/v1/account/export",
            get(handle(Op::Export)).head(handle(Op::Unknown)),
        )
        .route("/v1/account/inactivity", put(handle(Op::Inactivity)))
        .route(
            "/v1/account/recover",
            post(async |State(app): State<Arc<App>>, req| app.finish(app.recovery(req).await)),
        )
        .route(
            "/v1/account/recover/token",
            post(async |State(app): State<Arc<App>>, req| {
                app.finish(app.recovery_token(req).await)
            }),
        )
        .route("/v1/account/", any(handle(Op::Unknown)))
        .route("/v1/account/{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Call {
    Join,
    CreateLink,
    JoinLink,
    Lobby,
    Admit,
    Revoke,
    Start,
    Group,
    Unknown,
}
fn calls() -> Router<Arc<App>> {
    use Call as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.calls(op, req).await)
        }
    };
    Router::new()
        .route("/v1/calls/join", post(handle(Op::Join)))
        .route("/v1/calls/links", post(handle(Op::CreateLink)))
        .route("/v1/calls/links/join", post(handle(Op::JoinLink)))
        .route("/v1/calls/links/lobby", post(handle(Op::Lobby)))
        .route("/v1/calls/links/admit", post(handle(Op::Admit)))
        .route("/v1/calls/links/revoke", post(handle(Op::Revoke)))
        .route("/v1/calls", post(handle(Op::Start)))
        .route("/v1/calls/group", post(handle(Op::Group)))
        .route("/v1/calls/", post(handle(Op::Unknown)))
        .route("/v1/calls/{*rest}", post(handle(Op::Unknown)))
}

#[derive(Clone, Copy)]
pub(crate) enum Key {
    Upload,
    Count,
    UploadPackages,
    CountPackages,
    FetchPackages,
    Fetch,
    Unknown,
}
fn keys() -> Router<Arc<App>> {
    use Key as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.keys(op, req).await)
        }
    };
    Router::new()
        .route(
            "/v1/keys",
            put(handle(Op::Upload))
                .get(handle(Op::Count))
                .head(handle(Op::Unknown)),
        )
        .route(
            "/v1/keypackages",
            put(handle(Op::UploadPackages))
                .get(handle(Op::CountPackages))
                .head(handle(Op::Unknown)),
        )
        .route("/v1/keypackages/fetch", post(handle(Op::FetchPackages)))
        .route("/v1/keys/fetch", post(handle(Op::Fetch)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Directory {
    Keys,
    Head,
    Lookup,
    History,
    Audit,
    Roots,
    Unknown,
}
fn kt() -> Router<Arc<App>> {
    use Directory as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move { app.finish(app.kt(op, req).await) }
    };
    Router::new()
        .route(
            "/v1/kt/keys",
            get(handle(Op::Keys)).head(handle(Op::Unknown)),
        )
        .route(
            "/v1/kt/head",
            get(handle(Op::Head)).head(handle(Op::Unknown)),
        )
        .route("/v1/kt/lookup", post(handle(Op::Lookup)))
        .route("/v1/kt/history", post(handle(Op::History)))
        .route("/v1/kt/audit", post(handle(Op::Audit)))
        .route("/v1/kt/roots", post(handle(Op::Roots)))
        .route("/v1/kt/", any(handle(Op::Unknown)))
        .route("/v1/kt/{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Device {
    Open,
    LinkToken,
    Link,
    List,
    Publish,
    Fetch,
    Identity,
    Remove,
    Take,
    Send,
    Unknown,
}
fn devices() -> Router<Arc<App>> {
    use Device as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.devices(op, req).await)
        }
    };
    Router::new()
        .route("/v1/provisioning", post(handle(Op::Open)))
        .route("/v1/devices/link-token", post(handle(Op::LinkToken)))
        .route("/v1/devices/link", post(handle(Op::Link)))
        .route(
            "/v1/devices",
            get(handle(Op::List)).head(handle(Op::Unknown)),
        )
        .route("/v1/devices/list", put(handle(Op::Publish)))
        .route("/v1/devices/list/fetch", post(handle(Op::Fetch)))
        .route("/v1/devices/identity", post(handle(Op::Identity)))
        .route("/v1/devices/self", delete(handle(Op::Remove)))
        .route(
            "/v1/provisioning/",
            get(handle(Op::Take))
                .head(handle(Op::Unknown))
                .put(handle(Op::Send)),
        )
        .route(
            "/v1/provisioning/{*channel}",
            get(handle(Op::Take))
                .head(handle(Op::Unknown))
                .put(handle(Op::Send)),
        )
        .route("/v1/devices/", any(handle(Op::Unknown)))
        .route("/v1/devices/{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Profile {
    Sealed,
    Ephemeral,
    Certificate,
    Write,
    Fetch,
    UploadAvatar,
    Avatar,
    Unknown,
}
fn profiles() -> Router<Arc<App>> {
    use Profile as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.profiles(op, req).await)
        }
    };
    Router::new()
        .route("/v1/messages/sealed", put(handle(Op::Sealed)))
        .route("/v1/ephemeral/sealed", put(handle(Op::Ephemeral)))
        .route(
            "/v1/certificate",
            get(handle(Op::Certificate)).head(handle(Op::Unknown)),
        )
        .route("/v1/profile", put(handle(Op::Write)))
        .route("/v1/profile/fetch", post(handle(Op::Fetch)))
        .route("/v1/profile/avatar", put(handle(Op::UploadAvatar)))
        .route(
            "/v1/profile/avatar/{id}",
            get(handle(Op::Avatar)).head(handle(Op::Unknown)),
        )
        .route("/v1/profile/", any(handle(Op::Unknown)))
        .route("/v1/profile/{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Storage {
    Write,
    PutObject,
    Read,
    Head,
    Ids,
    GetObject,
    DeleteObject,
    Unknown,
}
fn storage() -> Router<Arc<App>> {
    use Storage as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.storage(op, req).await)
        }
    };
    Router::new()
        .route(
            "/v1/storage",
            put(handle(Op::Write))
                .get(handle(Op::Head))
                .head(handle(Op::Unknown)),
        )
        .route("/v1/storage/object", put(handle(Op::PutObject)))
        .route("/v1/storage/read", post(handle(Op::Read)))
        .route(
            "/v1/storage/ids",
            get(handle(Op::Ids)).head(handle(Op::Unknown)),
        )
        .route(
            "/v1/storage/object/",
            get(handle(Op::GetObject))
                .head(handle(Op::Unknown))
                .delete(handle(Op::DeleteObject)),
        )
        .route(
            "/v1/storage/object/{*id}",
            get(handle(Op::GetObject))
                .head(handle(Op::Unknown))
                .delete(handle(Op::DeleteObject)),
        )
        .route("/v1/storage/", any(handle(Op::Unknown)))
        .route("/v1/storage/{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Username {
    Claim,
    Delete,
    Lookup,
    SetKey,
    ClearKey,
    PutLink,
    DeleteLink,
    GetLink,
    Unknown,
}
fn usernames() -> Router<Arc<App>> {
    use Username as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.usernames(op, req).await)
        }
    };
    Router::new()
        .route(
            "/v1/username",
            put(handle(Op::Claim)).delete(handle(Op::Delete)),
        )
        .route("/v1/username/lookup", post(handle(Op::Lookup)))
        .route(
            "/v1/username/key",
            put(handle(Op::SetKey)).delete(handle(Op::ClearKey)),
        )
        .route(
            "/v1/username/link",
            put(handle(Op::PutLink)).delete(handle(Op::DeleteLink)),
        )
        .route(
            "/v1/username/link/{handle}",
            get(handle(Op::GetLink)).head(handle(Op::Unknown)),
        )
        .route("/v1/username/", any(handle(Op::Unknown)))
        .route("/v1/username/{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

pub(super) fn routes() -> Router<Arc<App>> {
    Router::new()
        .merge(requests())
        .merge(account_settings())
        .merge(factors())
        .merge(calls())
        .merge(keys())
        .merge(kt())
        .merge(devices())
        .merge(profiles())
        .merge(storage())
        .merge(usernames())
}
