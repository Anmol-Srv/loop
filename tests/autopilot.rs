use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use acp_server::controllers::{autopilot, token};
use acp_server::db::AppState;

fn state(pool: &PgPool) -> AppState {
    AppState { db: pool.clone() }
}

async fn person(pool: &PgPool, email: &str, role: &str) -> (String, Uuid) {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO person (email, name, department, role)
         VALUES ($1, initcap(split_part($1, '@', 1)), 'backend', $2) RETURNING id",
    )
    .bind(email)
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap();
    let (raw, _) = token::mint_session(&state(pool), email).await.unwrap();
    (raw, id)
}

async fn send(pool: &PgPool, method: &str, uri: &str, token: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("host", "acp.test")
        .header("authorization", format!("Bearer {token}"))
        .body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) })
        .unwrap();
    let response = acp_server::app::app(state(pool)).oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn ok(pool: &PgPool, method: &str, uri: &str, token: &str, body: Value) -> Value {
    let (status, v) = send(pool, method, uri, token, body).await;
    assert_eq!(status, StatusCode::OK, "{method} {uri}: {v}");
    v["data"].clone()
}

struct World {
    owner: String,
    owner_id: Uuid,
    admin: String,
    worker: String,
    worker_id: Uuid,
    intake: String,
}

async fn world(pool: &PgPool) -> World {
    let (owner, owner_id) = person(pool, "anmol@airtribe.live", "member").await;
    let (admin, _) = person(pool, "root@airtribe.live", "admin").await;
    let worker = ok(pool, "POST", "/api/user/agents", &owner,
        json!({ "handle": "claude", "name": "Claude", "runtime": "claude-code" })).await;
    let intake = ok(pool, "POST", "/api/user/agents", &owner,
        json!({ "handle": "slack", "name": "Slack", "runtime": "other", "canWork": false, "canIntake": true })).await;
    World {
        owner,
        owner_id,
        admin,
        worker: worker["token"].as_str().unwrap().to_owned(),
        worker_id: worker["agent"]["id"].as_str().unwrap().parse().unwrap(),
        intake: intake["token"].as_str().unwrap().to_owned(),
    }
}

async fn configure(pool: &PgPool, w: &World, patch: Value) {
    let mut settings = ok(pool, "GET", "/api/user/autopilot", &w.owner, Value::Null).await;
    for (k, v) in patch.as_object().unwrap() {
        settings[k] = v.clone();
    }
    ok(pool, "PUT", "/api/user/autopilot", &w.admin, settings).await;
}

async fn task(pool: &PgPool, owner: Uuid, priority: i32) -> Uuid {
    sqlx::query_scalar(
        "WITH pr AS (INSERT INTO project (key, name) VALUES (upper(left(md5(random()::text), 4)), 'Payments') RETURNING id),
              ph AS (INSERT INTO phase (project_id, name, position) SELECT id, 'Build', 0 FROM pr RETURNING id)
         INSERT INTO task (phase_id, title, status, priority, assignee_kind, assignee_person_id)
         SELECT id, 'Cart totals', 'open', $2, 'human', $1 FROM ph RETURNING id",
    )
    .bind(owner)
    .bind(priority)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn hand_off(pool: &PgPool, w: &World, id: Uuid) {
    ok(pool, "POST", &format!("/api/user/tasks/{id}/handoff"), &w.owner, json!({ "agentId": w.worker_id })).await;
}

async fn agent_state(pool: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT agent_state FROM task WHERE id = $1").bind(id).fetch_one(pool).await.unwrap()
}

#[sqlx::test]
async fn only_an_admin_changes_the_rules_and_bad_values_are_refused(pool: PgPool) {
    let w = world(&pool).await;
    let settings = ok(&pool, "GET", "/api/user/autopilot", &w.owner, Value::Null).await;
    assert_eq!(settings["planReview"], "all");
    assert_eq!(settings["acceptFilingsAt"], Value::Null);
    let (status, _) = send(&pool, "PUT", "/api/user/autopilot", &w.owner, settings.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let mut bad = settings.clone();
    bad["planReview"] = json!("sometimes");
    let (status, _) = send(&pool, "PUT", "/api/user/autopilot", &w.admin, bad).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let mut bad = settings;
    bad["acceptFilingsAt"] = json!(0.2);
    let (status, _) = send(&pool, "PUT", "/api/user/autopilot", &w.admin, bad).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
async fn plans_approve_themselves_unless_the_task_is_urgent_or_risky(pool: PgPool) {
    let w = world(&pool).await;
    configure(&pool, &w, json!({ "planReview": "risky" })).await;
    let plan = |risky: bool| json!({ "summary": "Totals in one pass", "plan": "Steps", "risky": risky });

    let routine = task(&pool, w.owner_id, 2).await;
    hand_off(&pool, &w, routine).await;
    ok(&pool, "POST", &format!("/api/agent/tasks/{routine}/plan"), &w.worker, plan(false)).await;
    assert_eq!(agent_state(&pool, routine).await, "working");

    let urgent = task(&pool, w.owner_id, 1).await;
    hand_off(&pool, &w, urgent).await;
    ok(&pool, "POST", &format!("/api/agent/tasks/{urgent}/plan"), &w.worker, plan(false)).await;
    assert_eq!(agent_state(&pool, urgent).await, "plan_review");

    let flagged = task(&pool, w.owner_id, 3).await;
    hand_off(&pool, &w, flagged).await;
    ok(&pool, "POST", &format!("/api/agent/tasks/{flagged}/plan"), &w.worker, plan(true)).await;
    assert_eq!(agent_state(&pool, flagged).await, "plan_review");
}

#[sqlx::test]
async fn a_sure_filing_is_accepted_and_handed_to_the_owners_agent(pool: PgPool) {
    let w = world(&pool).await;
    configure(&pool, &w, json!({ "acceptFilingsAt": 0.9, "handOffByDefault": true })).await;
    let filing = |key: &str, confidence: f64| json!({
        "source": { "kind": "slack", "key": key, "url": format!("https://slack.test/{key}"), "channel": "C1",
                    "channelName": "#issues", "author": "Priya", "text": "Checkout fails",
                    "receivedAt": "2026-09-25T10:00:00Z" },
        "title": "Checkout fails for saved cards", "category": "bug",
        "reason": "a bug report", "confidence": confidence,
    });
    let sure = ok(&pool, "POST", "/api/agent/intake", &w.intake, filing("m1", 0.95)).await;
    let unsure = ok(&pool, "POST", "/api/agent/intake", &w.intake, filing("m2", 0.6)).await;
    let read = |id: &Value| {
        let id: Uuid = id.as_str().unwrap().parse().unwrap();
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (String, Option<Uuid>)>("SELECT status, delegate_agent_id FROM task WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(read(&sure["id"]).await, ("in_progress".to_owned(), Some(w.worker_id)));
    assert_eq!(read(&unsure["id"]).await, ("triage".to_owned(), None));
}

#[sqlx::test]
async fn the_sweep_answers_waiting_questions_blocks_and_archives(pool: PgPool) {
    let w = world(&pool).await;
    configure(&pool, &w, json!({ "questionWaitMinutes": 60, "moveStatuses": true, "archiveAfterDays": 7 })).await;

    let asked = task(&pool, w.owner_id, 2).await;
    hand_off(&pool, &w, asked).await;
    ok(&pool, "POST", &format!("/api/agent/tasks/{asked}/ask"), &w.worker,
        json!({ "body": "Discounted or original price?", "recommendation": "the discounted price" })).await;
    sqlx::query("UPDATE note SET created_at = now() - interval '2 hours' WHERE task_id = $1")
        .bind(asked)
        .execute(&pool)
        .await
        .unwrap();

    let blocker = task(&pool, w.owner_id, 2).await;
    let waiting = task(&pool, w.owner_id, 2).await;
    sqlx::query("UPDATE task SET blocked_by = ARRAY[$2]::uuid[] WHERE id = $1")
        .bind(waiting)
        .bind(blocker)
        .execute(&pool)
        .await
        .unwrap();

    let old = task(&pool, w.owner_id, 2).await;
    sqlx::query("UPDATE task SET status = 'shipped', done_at = now() - interval '9 days' WHERE id = $1")
        .bind(old)
        .execute(&pool)
        .await
        .unwrap();

    autopilot::sweep(&state(&pool), false).await.unwrap();

    assert_eq!(agent_state(&pool, asked).await, "working");
    let answer: String = sqlx::query_scalar("SELECT body FROM note WHERE task_id = $1 AND kind = 'answer'")
        .bind(asked)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(answer.contains("No answer in 1 hour") && answer.contains("the discounted price"), "{answer}");

    let status = |id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT status FROM task WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(status(waiting).await, "blocked");

    sqlx::query("UPDATE task SET status = 'shipped', done_at = now() WHERE id = $1")
        .bind(blocker)
        .execute(&pool)
        .await
        .unwrap();
    autopilot::sweep(&state(&pool), false).await.unwrap();
    assert_eq!(status(waiting).await, "open", "back where it was once the blocker shipped");

    let archived: bool = sqlx::query_scalar("SELECT archived_at IS NOT NULL FROM task WHERE id = $1")
        .bind(old)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(archived);

    let today = ok(&pool, "GET", "/api/user/home", &w.owner, Value::Null).await["autopilot"].clone();
    assert_eq!((today["answered"].as_i64(), today["blocked"].as_i64(), today["archived"].as_i64()),
        (Some(1), Some(1), Some(1)), "{today}");
}
