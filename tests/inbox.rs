use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use acp_server::controllers::token;
use acp_server::db::AppState;

fn state(pool: &PgPool) -> AppState {
    AppState { db: pool.clone() }
}

async fn person(pool: &PgPool, email: &str) -> (String, Uuid) {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO person (email, name, department, role)
         VALUES ($1, initcap(split_part($1, '@', 1)), 'backend', 'member') RETURNING id",
    )
    .bind(email)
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

async fn task(pool: &PgPool, owner: Uuid, title: &str, status: &str) -> Uuid {
    sqlx::query_scalar(
        "WITH pr AS (INSERT INTO project (key, name) VALUES (upper(left(md5($2), 4)), 'Payments') RETURNING id),
              ph AS (INSERT INTO phase (project_id, name, position) SELECT id, 'Build', 0 FROM pr RETURNING id)
         INSERT INTO task (phase_id, title, status, assignee_kind, assignee_person_id)
         SELECT id, $2, $3, 'human', $1 FROM ph RETURNING id",
    )
    .bind(owner)
    .bind(title)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn heard(pool: &PgPool, who: Uuid, task: Uuid, kind: &str, later: i32) {
    sqlx::query(
        "INSERT INTO notification (person_id, kind, task_id, actor, detail, created_at)
         VALUES ($1, $2, $3, 'Pratik', 'said something', now() + make_interval(secs => $4))",
    )
    .bind(who)
    .bind(kind)
    .bind(task)
    .bind(later)
    .execute(pool)
    .await
    .unwrap();
}

fn titles(v: &Value) -> Vec<String> {
    v["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_owned()).collect()
}

#[sqlx::test]
async fn the_inbox_holds_what_waits_on_you_newest_first(pool: PgPool) {
    let (me, me_id) = person(&pool, "anmol@airtribe.live").await;
    let (_, other_id) = person(&pool, "pratik@airtribe.live").await;
    let filed = task(&pool, me_id, "Learner cannot submit assignments", "triage").await;
    let noted = task(&pool, me_id, "Fix missing payment key", "in_progress").await;
    let theirs = task(&pool, other_id, "Someone else's", "in_progress").await;
    heard(&pool, me_id, noted, "note", 5).await;
    heard(&pool, other_id, theirs, "note", 5).await;

    let inbox = ok(&pool, "GET", "/api/user/inbox", &me, Value::Null).await;
    assert_eq!(titles(&inbox), ["Fix missing payment key", "Learner cannot submit assignments"]);
    let items = inbox["items"].as_array().unwrap();
    assert_eq!(items[0]["kind"], "note");
    assert_eq!(items[0]["unread"], true);
    assert_eq!(items[1]["kind"], "filing");
    assert_eq!(items[1]["pending"], true);
    assert_eq!(items[1]["taskId"], filed.to_string());
    assert_eq!(inbox["counts"], json!({ "inbox": 2, "waiting": 2, "snoozed": 0, "settled": 0 }));

    ok(&pool, "POST", "/api/user/inbox/read", &me, json!({ "taskIds": [noted] })).await;
    let inbox = ok(&pool, "GET", "/api/user/inbox", &me, Value::Null).await;
    assert_eq!(inbox["items"][0]["unread"], false);
    assert_eq!(inbox["counts"]["waiting"], 1, "a read note no longer waits; the filing still does");
}

#[sqlx::test]
async fn settled_work_stays_away_until_something_new_happens(pool: PgPool) {
    let (me, me_id) = person(&pool, "anmol@airtribe.live").await;
    let t = task(&pool, me_id, "Fix missing payment key", "in_progress").await;
    heard(&pool, me_id, t, "assigned", 0).await;

    ok(&pool, "POST", "/api/user/inbox/settle", &me, json!({ "taskIds": [t] })).await;
    let inbox = ok(&pool, "GET", "/api/user/inbox", &me, Value::Null).await;
    assert!(titles(&inbox).is_empty());
    assert_eq!(inbox["counts"]["settled"], 1);
    let unread: i64 = sqlx::query_scalar("SELECT count(*) FROM notification WHERE read_at IS NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(unread, 0, "settling reads it too");
    let settled = ok(&pool, "GET", "/api/user/inbox?view=settled", &me, Value::Null).await;
    assert_eq!(titles(&settled), ["Fix missing payment key"]);

    heard(&pool, me_id, t, "note", 5).await;
    let inbox = ok(&pool, "GET", "/api/user/inbox", &me, Value::Null).await;
    assert_eq!(titles(&inbox), ["Fix missing payment key"]);
    assert_eq!(inbox["items"][0]["back"], true);
    assert_eq!(inbox["items"][0]["kind"], "note");
}

#[sqlx::test]
async fn snoozed_work_waits_for_its_time_or_for_news(pool: PgPool) {
    let (me, me_id) = person(&pool, "anmol@airtribe.live").await;
    let t = task(&pool, me_id, "Fix missing payment key", "in_progress").await;
    heard(&pool, me_id, t, "assigned", 0).await;

    let (status, _) = send(&pool, "POST", "/api/user/inbox/snooze", &me,
        json!({ "taskIds": [t], "until": "2001-01-01T00:00:00Z" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let until = (chrono::Utc::now() + chrono::Duration::hours(3)).to_rfc3339();
    ok(&pool, "POST", "/api/user/inbox/snooze", &me, json!({ "taskIds": [t], "until": until })).await;
    let inbox = ok(&pool, "GET", "/api/user/inbox", &me, Value::Null).await;
    assert!(titles(&inbox).is_empty());
    let snoozed = ok(&pool, "GET", "/api/user/inbox?view=snoozed", &me, Value::Null).await;
    assert_eq!(titles(&snoozed), ["Fix missing payment key"]);
    assert!(snoozed["items"][0]["snoozedUntil"].is_string());

    ok(&pool, "POST", "/api/user/inbox/restore", &me, json!({ "taskIds": [t] })).await;
    let inbox = ok(&pool, "GET", "/api/user/inbox", &me, Value::Null).await;
    assert_eq!(titles(&inbox), ["Fix missing payment key"]);
    assert_eq!(inbox["items"][0]["back"], false);

    ok(&pool, "POST", "/api/user/inbox/snooze", &me, json!({ "taskIds": [t], "until": until })).await;
    heard(&pool, me_id, t, "question", 5).await;
    let inbox = ok(&pool, "GET", "/api/user/inbox", &me, Value::Null).await;
    assert_eq!(titles(&inbox), ["Fix missing payment key"], "news brings it back before its time");

    let (status, _) = send(&pool, "POST", "/api/user/inbox/settle", &me, json!({ "taskIds": [Uuid::new_v4()] })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&pool, "GET", "/api/user/inbox?view=everything", &me, Value::Null).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
async fn a_note_reaches_everyone_on_the_task_and_anyone_mentioned(pool: PgPool) {
    let (_, ana) = person(&pool, "ana@x.test").await;
    let (bo_token, bo) = person(&pool, "bo@x.test").await;
    let (_, cleo) = person(&pool, "cleo@x.test").await;
    let (_, dev) = person(&pool, "dev@x.test").await;
    let (ana_token, _) = token::mint_session(&state(&pool), "ana@x.test").await.unwrap();
    let id = task(&pool, ana, "Cart totals", "in_progress").await;
    let notes = |who: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM notification WHERE person_id = $1 AND kind = 'note'")
                .bind(who)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };

    ok(&pool, "POST", &format!("/api/user/tasks/{id}/notes"), &bo_token, json!({"body": "Totals look off, @cleo can you check?"})).await;
    assert_eq!((notes(ana).await, notes(bo).await, notes(cleo).await, notes(dev).await), (1, 0, 1, 0));

    ok(&pool, "POST", &format!("/api/user/tasks/{id}/notes"), &ana_token, json!({"body": "Fixed it."})).await;
    assert_eq!((notes(ana).await, notes(bo).await, notes(cleo).await, notes(dev).await), (1, 1, 1, 0), "the earlier commenter hears back, the author never does");
}

#[sqlx::test]
async fn a_direct_messages_sender_stays_with_the_owner(pool: PgPool) {
    let (owner, owner_id) = person(&pool, "anmol@airtribe.live").await;
    let (mate, mate_id) = person(&pool, "pratik@airtribe.live").await;
    let filed = task(&pool, owner_id, "Refund stuck for a learner", "open").await;
    let agent: Uuid = sqlx::query_scalar(
        "INSERT INTO agent (owner_id, handle, name, runtime, can_intake)
         VALUES ($1, 'slacker', 'Slack Agent', 'other', true) RETURNING id",
    )
    .bind(owner_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO task_source (task_id, agent_id, kind, source_key, channel_name, author, private)
         VALUES ($1, $2, 'slack', 'dm-1', 'Rahul', 'Rahul', true)",
    )
    .bind(filed)
    .bind(agent)
    .execute(&pool)
    .await
    .unwrap();
    heard(&pool, owner_id, filed, "note", 5).await;
    heard(&pool, mate_id, filed, "note", 5).await;

    let mine = ok(&pool, "GET", "/api/user/inbox", &owner, Value::Null).await;
    assert_eq!(mine["items"][0]["source"]["author"], "Rahul");
    let theirs = ok(&pool, "GET", "/api/user/inbox", &mate, Value::Null).await;
    assert_eq!(theirs["items"][0]["source"]["author"], Value::Null, "{theirs}");
    assert_eq!(theirs["items"][0]["source"]["channelName"], Value::Null, "{theirs}");
    assert_eq!(theirs["items"][0]["source"]["agent"], "Slack Agent");
}
