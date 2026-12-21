//! Route before decoding mailbox capabilities. Unknown paths still pass
//! through the family's availability checks and request budgets.
use crate::App;
use axum::{
    Router,
    extract::{Request, State},
    routing::{any, delete, get, post},
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(crate) enum Family {
    Create,
    Delete,
    Put,
    Get,
    Remove,
    Unknown,
}

fn family() -> Router<Arc<App>> {
    use Family as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.family(op, req).await)
        }
    };
    Router::new()
        .route("/v1/family", post(handle(Op::Create)))
        .route("/v1/family/{id}", delete(handle(Op::Delete)))
        .route("/v1/family/{id}/", delete(handle(Op::Delete)))
        .route(
            "/v1/family/{id}/slots/{slot}",
            get(handle(Op::Get))
                .head(handle(Op::Unknown))
                .put(handle(Op::Put))
                .delete(handle(Op::Remove)),
        )
        .route("/v1/family/", any(handle(Op::Unknown)))
        .route("/v1/family/{id}/{*rest}", any(handle(Op::Unknown)))
        .route("/v1/family//", any(handle(Op::Unknown)))
        .route("/v1/family//{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum Support {
    Key,
    Open,
    Read,
    Close,
    Post,
    Unknown,
}

fn support() -> Router<Arc<App>> {
    use Support as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.support(op, req).await)
        }
    };
    Router::new()
        .route(
            "/v1/support/key",
            get(handle(Op::Key)).head(handle(Op::Unknown)),
        )
        .route("/v1/support/tickets", post(handle(Op::Open)))
        .route(
            "/v1/support/tickets/{id}",
            get(handle(Op::Read))
                .head(handle(Op::Unknown))
                .delete(handle(Op::Close)),
        )
        .route("/v1/support/tickets/{id}/messages", post(handle(Op::Post)))
        .route("/v1/support/", any(handle(Op::Unknown)))
        .route("/v1/support/{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

#[derive(Clone, Copy)]
pub(crate) enum VaultRead {
    Stats,
    Manifest,
    List,
    Chunk,
}
#[derive(Clone, Copy)]
pub(crate) enum Vault {
    Tokens,
    Create,
    Day,
    Delete,
    DeleteChunks,
    PutChunk,
    PutManifest,
    Read(VaultRead),
    Unknown,
}

fn vault() -> Router<Arc<App>> {
    use Vault as Op;
    let handle = |op| {
        move |State(app): State<Arc<App>>, req: Request| async move {
            app.finish(app.vault(op, req).await)
        }
    };
    let read = |action| get(handle(Op::Read(action))).head(handle(Op::Unknown));
    let chunk = read(VaultRead::Chunk).put(handle(Op::PutChunk));
    Router::new()
        .route(
            "/v1/vault",
            read(VaultRead::Stats)
                .post(handle(Op::Create))
                .delete(handle(Op::Delete)),
        )
        .route("/v1/vault/tokens", post(handle(Op::Tokens)))
        .route("/v1/vault/day", post(handle(Op::Day)))
        .route(
            "/v1/vault/manifest",
            read(VaultRead::Manifest).put(handle(Op::PutManifest)),
        )
        .route("/v1/vault/chunks", read(VaultRead::List))
        .route(
            "/v1/vault/chunks/delete",
            chunk.clone().post(handle(Op::DeleteChunks)),
        )
        .route("/v1/vault/chunks/", chunk.clone())
        .route("/v1/vault/chunks/{*id}", chunk)
        .route("/v1/vault/", any(handle(Op::Unknown)))
        .route("/v1/vault/{*rest}", any(handle(Op::Unknown)))
        .method_not_allowed_fallback(handle(Op::Unknown))
}

pub(super) fn routes() -> Router<Arc<App>> {
    family().merge(support()).merge(vault())
}
