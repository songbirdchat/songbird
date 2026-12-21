//! Legacy group operations share a single signed-body gate and budget policy.
use crate::App;
use axum::{
    Router,
    extract::{Request, State},
    routing::post,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(crate) enum GroupAction {
    Create,
    Commit,
    State,
    Access,
    Propose,
    Meta,
    Log,
    PutAvatar,
    FetchAvatar,
    Link,
    Revoke,
    Open,
    Join,
    Request,
    List,
    Decline,
    DistributionKey,
    CreateCommunity,
    AddGroup,
    RemoveGroup,
    CommunityMeta,
    CommunityState,
    DeleteCommunity,
}
pub(super) fn routes() -> Router<Arc<App>> {
    let mut routes = Router::new();
    for (path, op) in [
        ("/v1/groups", GroupAction::Create),
        ("/v1/groups/commit", GroupAction::Commit),
        ("/v1/groups/state", GroupAction::State),
        ("/v1/groups/access", GroupAction::Access),
        ("/v1/groups/propose", GroupAction::Propose),
        ("/v1/groups/meta", GroupAction::Meta),
        ("/v1/groups/log", GroupAction::Log),
        ("/v1/groups/avatar", GroupAction::PutAvatar),
        ("/v1/groups/avatar/fetch", GroupAction::FetchAvatar),
        ("/v1/groups/links", GroupAction::Link),
        ("/v1/groups/links/revoke", GroupAction::Revoke),
        ("/v1/groups/links/open", GroupAction::Open),
        ("/v1/groups/join", GroupAction::Join),
        ("/v1/groups/requests", GroupAction::Request),
        ("/v1/groups/requests/list", GroupAction::List),
        ("/v1/groups/requests/decline", GroupAction::Decline),
        ("/v1/groups/ds", GroupAction::DistributionKey),
        ("/v1/communities", GroupAction::CreateCommunity),
        ("/v1/communities/groups/add", GroupAction::AddGroup),
        ("/v1/communities/groups/remove", GroupAction::RemoveGroup),
        ("/v1/communities/meta", GroupAction::CommunityMeta),
        ("/v1/communities/state", GroupAction::CommunityState),
        ("/v1/communities/delete", GroupAction::DeleteCommunity),
    ] {
        routes = routes.route(
            path,
            post(
                move |State(app): State<Arc<App>>, req: Request| async move {
                    app.finish(app.groups(op, req).await)
                },
            ),
        );
    }
    routes
}
