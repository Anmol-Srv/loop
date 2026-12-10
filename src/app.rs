use axum::Router;

use crate::db::AppState;
use crate::routes;

pub fn app(state: AppState) -> Router {
    Router::new()
        .merge(routes::health::routes())
        .merge(routes::downloads::routes())
        .merge(routes::auth::routes())
        .merge(routes::user::project::routes())
        .merge(routes::user::phase::routes())
        .merge(routes::user::task::routes())
        .merge(routes::user::artifact::routes())
        .merge(routes::user::change::routes())
        .merge(routes::user::me::routes())
        .merge(routes::user::agent::routes())
        .merge(routes::user::agent_overview::routes())
        .merge(routes::user::people::routes())
        .merge(routes::user::home::routes())
        .merge(routes::user::label::routes())
        .merge(routes::user::notification::routes())
        .merge(routes::user::inbox::routes())
        .merge(routes::user::autopilot::routes())
        .merge(routes::user::repo::routes())
        .merge(routes::user::folder::routes())
        .merge(routes::user::note::routes())
        .merge(routes::admin::people::routes())
        .merge(routes::user::run_log::routes())
        .merge(routes::services::mcp::routes())
        .merge(routes::agent::routes())
        .layer(axum::middleware::from_fn(crate::middleware::etag::etag))
        .with_state(state)
}
