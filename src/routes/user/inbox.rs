use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::controllers::inbox::{self, View};
use crate::db::AppState;
use crate::errors::AppResult;
use crate::middleware::auth::Caller;
use crate::response::ApiResponse;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/user/inbox", get(list))
        .route("/api/user/inbox/read", post(read))
        .route("/api/user/inbox/settle", post(settle))
        .route("/api/user/inbox/snooze", post(snooze))
        .route("/api/user/inbox/restore", post(restore))
}

#[derive(Deserialize)]
pub struct ListQuery {
    pub view: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksBody {
    pub task_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnoozeBody {
    pub task_ids: Vec<Uuid>,
    pub until: DateTime<Utc>,
}

async fn list(State(state): State<AppState>, caller: Caller, Query(q): Query<ListQuery>) -> AppResult<ApiResponse<Value>> {
    caller.require("read")?;
    let view = View::parse(q.view.as_deref())?;
    Ok(ApiResponse::ok(inbox::list(&state, caller.person_id()?, view).await?))
}

async fn read(State(state): State<AppState>, caller: Caller, Json(b): Json<TasksBody>) -> AppResult<ApiResponse<Value>> {
    caller.require("read")?;
    let n = inbox::read(&state, caller.person_id()?, &b.task_ids).await?;
    Ok(ApiResponse::ok(json!({ "taskIds": b.task_ids, "marked": n })))
}

async fn settle(State(state): State<AppState>, caller: Caller, Json(b): Json<TasksBody>) -> AppResult<ApiResponse<Value>> {
    caller.require("read")?;
    inbox::settle(&state, caller.person_id()?, &b.task_ids).await?;
    Ok(ApiResponse::ok(json!({ "taskIds": b.task_ids, "place": "settled" })))
}

async fn snooze(State(state): State<AppState>, caller: Caller, Json(b): Json<SnoozeBody>) -> AppResult<ApiResponse<Value>> {
    caller.require("read")?;
    inbox::snooze(&state, caller.person_id()?, &b.task_ids, b.until).await?;
    Ok(ApiResponse::ok(json!({ "taskIds": b.task_ids, "place": "snoozed", "until": b.until })))
}

async fn restore(State(state): State<AppState>, caller: Caller, Json(b): Json<TasksBody>) -> AppResult<ApiResponse<Value>> {
    caller.require("read")?;
    inbox::restore(&state, caller.person_id()?, &b.task_ids).await?;
    Ok(ApiResponse::ok(json!({ "taskIds": b.task_ids, "place": "inbox" })))
}
