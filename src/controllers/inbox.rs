use chrono::{DateTime, Utc};
use serde_json::Value;
use uuid::Uuid;

use crate::db::AppState;
use crate::errors::{AppError, AppResult};
use crate::models::task::{sees_agent_private, LIVE};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Inbox,
    Snoozed,
    Settled,
}

impl View {
    pub fn parse(s: Option<&str>) -> AppResult<Self> {
        match s.unwrap_or("inbox") {
            "inbox" => Ok(Self::Inbox),
            "snoozed" => Ok(Self::Snoozed),
            "settled" => Ok(Self::Settled),
            other => Err(AppError::BadRequest(format!("no inbox view called {other}"))),
        }
    }

    fn place(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Snoozed => "snoozed",
            Self::Settled => "settled",
        }
    }

    fn order(self) -> &'static str {
        match self {
            Self::Inbox => "at DESC, id",
            Self::Snoozed => "snoozed_until, id",
            Self::Settled => "settled_at DESC, id",
        }
    }
}

const MOST: usize = 500;

pub async fn list(state: &AppState, me: Uuid, view: View) -> AppResult<Value> {
    let order = view.order();
    let private = sees_agent_private("$1");
    let sql = format!(
        "WITH pending AS (
           SELECT t.id AS task_id,
                  CASE WHEN t.status = 'triage' THEN 'filing'
                       WHEN t.agent_state = 'needs_input' THEN 'question'
                       WHEN t.agent_state = 'plan_review' THEN 'plan'
                       ELSE 'review' END AS kind
             FROM task t
            WHERE t.assignee_person_id = $1
              AND (t.status = 'triage'
                   OR (t.delegate_agent_id IS NOT NULL AND t.done_at IS NULL AND t.status <> 'dropped'
                       AND t.agent_state IN ('needs_input', 'plan_review', 'in_review')))
         ),
         heard AS (
           SELECT task_id, max(created_at) AS at, bool_or(read_at IS NULL) AS unread,
                  (array_agg(kind ORDER BY id DESC))[1] AS kind,
                  (array_agg(actor ORDER BY id DESC))[1] AS actor,
                  (array_agg(detail ORDER BY id DESC))[1] AS detail
             FROM notification WHERE person_id = $1 GROUP BY task_id
         ),
         placed AS (
           SELECT t.id, t.title, t.status, t.priority, pr.name AS project_name,
                  coalesce(p.kind, h.kind) AS kind, p.kind IS NOT NULL AS pending,
                  CASE WHEN p.kind IN ('question', 'plan', 'review')
                       THEN coalesce((SELECT a.name FROM agent a WHERE a.id = t.delegate_agent_id), h.actor, '')
                       ELSE coalesce(h.actor, '') END AS actor,
                  coalesce(h.detail, '') AS detail,
                  coalesce(h.at, t.created_at) AS at, coalesce(h.unread, false) AS unread,
                  s.settled_at, s.snoozed_until,
                  (SELECT json_build_object('kind', src.kind,
                                            'author', CASE WHEN NOT src.private OR {private} THEN src.author END,
                                            'channelName', CASE WHEN NOT src.private OR {private} THEN src.channel_name END,
                                            'agent', a.name)
                     FROM task_source src JOIN agent a ON a.id = src.agent_id
                    WHERE src.task_id = t.id AND NOT src.appended) AS source,
                  CASE WHEN s.settled_at IS NOT NULL AND coalesce(h.at, t.created_at) <= s.settled_at THEN 'settled'
                       WHEN s.snoozed_until > now() AND coalesce(h.at, t.created_at) <= s.snoozed_at THEN 'snoozed'
                       ELSE 'inbox' END AS place,
                  s.settled_at IS NOT NULL OR s.snoozed_at IS NOT NULL AS back
             FROM task t
             LEFT JOIN pending p ON p.task_id = t.id
             LEFT JOIN heard h ON h.task_id = t.id
             LEFT JOIN inbox_state s ON s.person_id = $1 AND s.task_id = t.id
             LEFT JOIN phase ph ON ph.id = t.phase_id
             LEFT JOIN project pr ON pr.id = ph.project_id
            WHERE t.id IN (SELECT task_id FROM pending UNION SELECT task_id FROM heard) AND {LIVE}
         )
         SELECT json_build_object(
           'items', coalesce((
             SELECT json_agg(json_build_object(
                      'id', id, 'taskId', id, 'title', title, 'status', status, 'priority', priority,
                      'projectName', project_name, 'kind', kind, 'pending', pending, 'actor', actor,
                      'detail', detail, 'at', at, 'unread', unread, 'back', back AND place = 'inbox',
                      'settledAt', settled_at, 'snoozedUntil', snoozed_until, 'source', source)
                    ORDER BY {order})
               FROM (SELECT * FROM placed WHERE place = $2 ORDER BY {order} LIMIT {MOST}) x), '[]'::json),
           'counts', json_build_object(
             'inbox', count(*) FILTER (WHERE place = 'inbox'),
             'waiting', count(*) FILTER (WHERE place = 'inbox' AND (unread OR pending)),
             'snoozed', count(*) FILTER (WHERE place = 'snoozed'),
             'settled', count(*) FILTER (WHERE place = 'settled')))
           FROM placed"
    );
    Ok(sqlx::query_scalar(&sql)
        .bind(me)
        .bind(view.place())
        .fetch_one(&state.db)
        .await?)
}

fn checked(tasks: &[Uuid]) -> AppResult<()> {
    if tasks.is_empty() {
        return Err(AppError::BadRequest("name at least one task".into()));
    }
    if tasks.len() > MOST {
        return Err(AppError::BadRequest(format!("at most {MOST} tasks at a time")));
    }
    Ok(())
}

fn unknown_task(e: sqlx::Error) -> AppError {
    match &e {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            AppError::NotFound("one of those tasks does not exist".into())
        }
        _ => e.into(),
    }
}

pub async fn read(state: &AppState, me: Uuid, tasks: &[Uuid]) -> AppResult<u64> {
    checked(tasks)?;
    Ok(sqlx::query(
        "UPDATE notification SET read_at = now()
          WHERE person_id = $1 AND task_id = ANY($2) AND read_at IS NULL",
    )
    .bind(me)
    .bind(tasks)
    .execute(&state.db)
    .await?
    .rows_affected())
}

pub async fn settle(state: &AppState, me: Uuid, tasks: &[Uuid]) -> AppResult<u64> {
    checked(tasks)?;
    let mut tx = state.db.begin().await?;
    let n = sqlx::query(
        "INSERT INTO inbox_state (person_id, task_id, settled_at)
         SELECT DISTINCT $1::uuid, t, now() FROM unnest($2::uuid[]) t
         ON CONFLICT (person_id, task_id)
         DO UPDATE SET settled_at = now(), snoozed_at = NULL, snoozed_until = NULL",
    )
    .bind(me)
    .bind(tasks)
    .execute(&mut *tx)
    .await
    .map_err(unknown_task)?
    .rows_affected();
    sqlx::query(
        "UPDATE notification SET read_at = now()
          WHERE person_id = $1 AND task_id = ANY($2) AND read_at IS NULL",
    )
    .bind(me)
    .bind(tasks)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(n)
}

pub async fn snooze(state: &AppState, me: Uuid, tasks: &[Uuid], until: DateTime<Utc>) -> AppResult<u64> {
    checked(tasks)?;
    if until <= Utc::now() {
        return Err(AppError::BadRequest("a snooze has to end in the future".into()));
    }
    Ok(sqlx::query(
        "INSERT INTO inbox_state (person_id, task_id, snoozed_at, snoozed_until)
         SELECT DISTINCT $1::uuid, t, now(), $3::timestamptz FROM unnest($2::uuid[]) t
         ON CONFLICT (person_id, task_id)
         DO UPDATE SET snoozed_at = now(), snoozed_until = $3, settled_at = NULL",
    )
    .bind(me)
    .bind(tasks)
    .bind(until)
    .execute(&state.db)
    .await
    .map_err(unknown_task)?
    .rows_affected())
}

pub async fn restore(state: &AppState, me: Uuid, tasks: &[Uuid]) -> AppResult<u64> {
    checked(tasks)?;
    Ok(sqlx::query(
        "UPDATE inbox_state SET settled_at = NULL, snoozed_at = NULL, snoozed_until = NULL
          WHERE person_id = $1 AND task_id = ANY($2)",
    )
    .bind(me)
    .bind(tasks)
    .execute(&state.db)
    .await?
    .rows_affected())
}
