use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};

use crate::controllers::autopilot::{self, Autopilot};
use crate::db::AppState;
use crate::errors::AppResult;
use crate::middleware::auth::Caller;
use crate::response::ApiResponse;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/user/autopilot", get(read).put(write))
}

async fn read(State(state): State<AppState>, caller: Caller) -> AppResult<ApiResponse<Autopilot>> {
    caller.person_id()?;
    Ok(ApiResponse::ok(autopilot::get(&state.db).await?))
}

async fn write(
    State(state): State<AppState>,
    caller: Caller,
    Json(body): Json<Autopilot>,
) -> AppResult<ApiResponse<Autopilot>> {
    caller.require("admin")?;
    Ok(ApiResponse::ok(autopilot::set(&state, &body).await?))
}
