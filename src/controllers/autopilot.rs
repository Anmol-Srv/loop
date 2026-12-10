use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgExecutor, PgTransaction};
use uuid::Uuid;

use crate::controllers::{agent, task};
use crate::db::AppState;
use crate::errors::{AppError, AppResult};
use crate::models::change::{record, Actor, Op, TargetType};
use crate::models::task::{terminal_of, BLOCKER_RESOLVED};

pub const PLAN_REVIEWS: [&str; 3] = ["all", "risky", "none"];
const SWEEP_EVERY: Duration = Duration::from_secs(60);
const GITHUB_TIMEOUT: Duration = Duration::from_secs(10);
const MERGES_EVERY_NTH_SWEEP: u64 = 5;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Autopilot {
    pub accept_filings_at: Option<f32>,
    pub hand_off_by_default: bool,
    pub plan_review: String,
    pub question_wait_minutes: Option<i32>,
    pub ship_on_merge: bool,
    pub move_statuses: bool,
    pub archive_after_days: Option<i32>,
}

const COLUMNS: &str = "accept_filings_at, hand_off_by_default, plan_review, question_wait_minutes,
                       ship_on_merge, move_statuses, archive_after_days";

pub async fn get<'e>(db: impl PgExecutor<'e>) -> AppResult<Autopilot> {
    Ok(sqlx::query_as(&format!("SELECT {COLUMNS} FROM autopilot")).fetch_one(db).await?)
}

pub async fn set(state: &AppState, a: &Autopilot) -> AppResult<Autopilot> {
    check(a)?;
    Ok(sqlx::query_as(&format!(
        "UPDATE autopilot SET accept_filings_at = $1, hand_off_by_default = $2, plan_review = $3,
                question_wait_minutes = $4, ship_on_merge = $5, move_statuses = $6,
                archive_after_days = $7, updated_at = now()
         RETURNING {COLUMNS}"
    ))
    .bind(a.accept_filings_at)
    .bind(a.hand_off_by_default)
    .bind(&a.plan_review)
    .bind(a.question_wait_minutes)
    .bind(a.ship_on_merge)
    .bind(a.move_statuses)
    .bind(a.archive_after_days)
    .fetch_one(&state.db)
    .await?)
}

fn check(a: &Autopilot) -> AppResult<()> {
    let bad = |m: &str| Err(AppError::BadRequest(m.into()));
    if a.accept_filings_at.is_some_and(|t| !(0.5..=1.0).contains(&t)) {
        return bad("accept filings at a confidence between 0.5 and 1, or leave it off");
    }
    if !PLAN_REVIEWS.contains(&a.plan_review.as_str()) {
        return bad("planReview is one of all, risky, none");
    }
    if a.question_wait_minutes.is_some_and(|m| !(15..=10_080).contains(&m)) {
        return bad("wait between 15 minutes and 7 days for an answer, or leave it off");
    }
    if a.archive_after_days.is_some_and(|d| !(1..=365).contains(&d)) {
        return bad("archive after 1 to 365 days, or leave it off");
    }
    Ok(())
}

fn bot(person: Option<Uuid>) -> Actor {
    Actor { label: "Autopilot".into(), person_id: person, can_apply: true }
}

fn warn(what: &str, task: Uuid, e: &AppError) {
    tracing::warn!(error = %e, %task, "autopilot could not {what}");
}

pub async fn after_filing(state: &AppState, id: Uuid, owner: Uuid, confidence: f32, project: Option<Uuid>) {
    let accept = get(&state.db).await.is_ok_and(|a| a.accept_filings_at.is_some_and(|t| confidence >= t));
    if !accept {
        return;
    }
    if let Err(e) = task::triage(state, &bot(Some(owner)), id, true, project, None).await {
        warn("accept a filing", id, &e);
    }
}

pub async fn route(state: &AppState, id: Uuid) {
    if !get(&state.db).await.is_ok_and(|a| a.hand_off_by_default) {
        return;
    }
    let pick: Result<Option<(Uuid, Uuid)>, sqlx::Error> = sqlx::query_as(
        "SELECT t.assignee_person_id, ag.id FROM task t
           JOIN agent ag ON ag.owner_id = t.assignee_person_id AND ag.can_work AND ag.revoked_at IS NULL
          WHERE t.id = $1 AND t.status = 'open' AND t.delegate_agent_id IS NULL
            AND t.agent_state IS NULL AND t.archived_at IS NULL
          ORDER BY ag.last_seen_at DESC NULLS LAST LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await;
    match pick {
        Ok(Some((person, agent_id))) => {
            if let Err(e) = agent::hand_off(state, person, id, agent_id, None).await {
                warn("hand off a task", id, &e);
            }
        }
        Ok(None) => {}
        Err(e) => warn("look for an agent", id, &e.into()),
    }
}

pub async fn approves_plan(
    tx: &mut PgTransaction<'_>,
    task_id: Uuid,
    needs_change: bool,
    risky: bool,
) -> AppResult<bool> {
    let (policy, priority): (String, i32) = sqlx::query_as(
        "SELECT a.plan_review, t.priority FROM autopilot a, task t WHERE t.id = $1",
    )
    .bind(task_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(plan_passes(&policy, priority, needs_change, risky))
}

fn plan_passes(policy: &str, priority: i32, needs_change: bool, risky: bool) -> bool {
    match policy {
        "none" => true,
        "risky" => !needs_change || !(risky || priority <= 1),
        _ => false,
    }
}

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(SWEEP_EVERY);
        let mut n: u64 = 0;
        loop {
            tick.tick().await;
            if let Err(e) = sweep(&state, n % MERGES_EVERY_NTH_SWEEP == 0).await {
                tracing::warn!(error = %e, "autopilot sweep failed");
            }
            n += 1;
        }
    });
}

pub async fn sweep(state: &AppState, merges: bool) -> AppResult<()> {
    let a = get(&state.db).await?;
    if let Some(minutes) = a.question_wait_minutes {
        answer_waiting(state, minutes).await?;
    }
    if a.move_statuses {
        block(state).await?;
        unblock(state).await?;
        start_on_pr(state).await?;
        finish_projects(state).await?;
    }
    if merges && (a.ship_on_merge || a.move_statuses) {
        ship_merged(state, &a).await?;
    }
    if let Some(days) = a.archive_after_days {
        archive(state, days).await?;
    }
    Ok(())
}

async fn answer_waiting(state: &AppState, minutes: i32) -> AppResult<()> {
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT t.id FROM task t
          WHERE t.agent_state = 'needs_input' AND t.default_answer IS NOT NULL
            AND t.delegate_agent_id IS NOT NULL AND t.done_at IS NULL
            AND t.status <> 'dropped' AND t.archived_at IS NULL
            AND (SELECT max(n.created_at) FROM note n WHERE n.task_id = t.id AND n.kind = 'question')
                < now() - make_interval(mins => $1)",
    )
    .bind(minutes)
    .fetch_all(&state.db)
    .await?;
    for id in due {
        if let Err(e) = agent::answer_by_default(state, id, &wait_label(minutes)).await {
            warn("answer a question", id, &e);
        }
    }
    Ok(())
}

pub fn wait_label(minutes: i32) -> String {
    let plural = |n: i32, unit: &str| if n == 1 { format!("1 {unit}") } else { format!("{n} {unit}s") };
    match minutes {
        m if m % 1440 == 0 => plural(m / 1440, "day"),
        m if m % 60 == 0 => plural(m / 60, "hour"),
        m => plural(m, "minute"),
    }
}

fn unresolved(blockers_of: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM task b WHERE b.id = ANY({blockers_of}.blocked_by)
                  AND b.status NOT IN {BLOCKER_RESOLVED} AND b.archived_at IS NULL)"
    )
}

async fn block(state: &AppState) -> AppResult<()> {
    let due: Vec<(Uuid, Option<Uuid>, String)> = sqlx::query_as(&format!(
        "SELECT t.id, t.assignee_person_id, t.status FROM task t
          WHERE t.status IN ('open', 'in_progress', 'research') AND t.archived_at IS NULL
            AND {}",
        unresolved("t")
    ))
    .fetch_all(&state.db)
    .await?;
    for (id, person, from) in due {
        if let Err(e) = set_aside(state, id, person, &from).await {
            warn("mark a task blocked", id, &e);
        }
    }
    Ok(())
}

async fn set_aside(state: &AppState, id: Uuid, person: Option<Uuid>, from: &str) -> AppResult<()> {
    let mut tx = state.db.begin().await?;
    task::transition(&mut tx, &bot(person), id, "blocked".into(), None, None).await?;
    sqlx::query("UPDATE task SET blocked_from = $2 WHERE id = $1")
        .bind(id)
        .bind(from)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn unblock(state: &AppState) -> AppResult<()> {
    let due: Vec<(Uuid, Option<Uuid>, String)> = sqlx::query_as(&format!(
        "SELECT t.id, t.assignee_person_id, t.blocked_from FROM task t
          WHERE t.status = 'blocked' AND t.blocked_from IS NOT NULL AND t.archived_at IS NULL
            AND NOT {}",
        unresolved("t")
    ))
    .fetch_all(&state.db)
    .await?;
    for (id, person, back) in due {
        if let Err(e) = task::set_status(state, &bot(person), id, back, None, None).await {
            warn("unblock a task", id, &e);
        }
    }
    Ok(())
}

async fn start_on_pr(state: &AppState) -> AppResult<()> {
    let due: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT t.id, t.assignee_person_id FROM task t
          WHERE t.status = 'open' AND t.delegate_agent_id IS NULL AND t.archived_at IS NULL
            AND EXISTS (SELECT 1 FROM artifact a
                         WHERE a.parent_type = 'task' AND a.parent_id = t.id AND a.kind = 'pr')",
    )
    .fetch_all(&state.db)
    .await?;
    for (id, person) in due {
        if let Err(e) = task::set_status(state, &bot(person), id, "in_progress".into(), None, None).await {
            warn("start a task with a PR", id, &e);
        }
    }
    Ok(())
}

async fn finish_projects(state: &AppState) -> AppResult<()> {
    let mut tx = state.db.begin().await?;
    let done: Vec<Uuid> = sqlx::query_scalar(
        "WITH live AS (
           SELECT ph.project_id, t.done_at FROM task t JOIN phase ph ON ph.id = t.phase_id
            WHERE t.archived_at IS NULL AND t.status <> 'dropped')
         UPDATE project p SET status = 'done', updated_at = now()
          WHERE p.status = 'active' AND p.archived_at IS NULL
            AND EXISTS (SELECT 1 FROM live WHERE live.project_id = p.id)
            AND NOT EXISTS (SELECT 1 FROM live WHERE live.project_id = p.id AND live.done_at IS NULL)
          RETURNING p.id",
    )
    .fetch_all(&mut *tx)
    .await?;
    for id in done {
        record(&mut tx, &bot(None), TargetType::Project, id, Op::Update, json!({ "status": "done" })).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn ship_merged(state: &AppState, a: &Autopilot) -> AppResult<()> {
    let due: Vec<(Uuid, Uuid, bool, Option<String>, bool, Vec<String>, Vec<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT t.id, t.assignee_person_id, t.delegate_agent_id IS NOT NULL, own.department, t.needs_change,
                array_agg(a.url),
                ARRAY(SELECT r.url FROM project_repo r JOIN phase ph ON ph.project_id = r.project_id
                       WHERE ph.id = t.phase_id),
                CASE WHEN t.delegate_agent_id IS NOT NULL THEN coalesce(t.delegated_at, t.created_at)
                     ELSE t.created_at END
           FROM task t
           JOIN artifact a ON a.parent_type = 'task' AND a.parent_id = t.id AND a.kind = 'pr'
           LEFT JOIN person own ON own.id = t.assignee_person_id
          WHERE t.done_at IS NULL AND t.archived_at IS NULL AND t.assignee_person_id IS NOT NULL
            AND (($1 AND t.agent_state = 'in_review')
                 OR ($2 AND t.delegate_agent_id IS NULL AND t.status = 'in_progress'))
          GROUP BY t.id, own.department",
    )
    .bind(a.ship_on_merge)
    .bind(a.move_statuses)
    .fetch_all(&state.db)
    .await?;
    if due.is_empty() {
        return Ok(());
    }
    let http = reqwest::Client::builder()
        .timeout(GITHUB_TIMEOUT)
        .build()
        .map_err(|e| AppError::Internal(e.to_string()))?;
    for (id, person, held, department, needs_change, urls, repos, since) in due {
        if !all_merged(&http, &urls, &repos, since).await {
            continue;
        }
        let actor = bot(Some(person));
        let shipped = if held {
            agent::review(state, &actor, person, id, true, Some("The PR merged, so Autopilot approved it."))
                .await
                .map(|_| ())
        } else {
            let to = terminal_of(department.as_deref(), needs_change).to_owned();
            task::set_status(state, &actor, id, to, None, None).await.map(|_| ())
        };
        if let Err(e) = shipped {
            warn("ship a merged task", id, &e);
        }
    }
    Ok(())
}

async fn all_merged(http: &reqwest::Client, urls: &[String], repos: &[String], since: DateTime<Utc>) -> bool {
    let repos: Vec<String> = repos.iter().filter_map(|r| repo_slug(r)).collect();
    for url in urls {
        let Some((owner, repo, number)) = pr_parts(url) else {
            return false;
        };
        if !repos.contains(&format!("{owner}/{repo}").to_lowercase()) {
            return false;
        }
        if !matches!(merged_at(http, owner, repo, number).await, Some(at) if at >= since) {
            return false;
        }
    }
    true
}

async fn merged_at(http: &reqwest::Client, owner: &str, repo: &str, number: &str) -> Option<DateTime<Utc>> {
    let mut req = http
        .get(format!("https://api.github.com/repos/{owner}/{repo}/pulls/{number}"))
        .header("User-Agent", "loop-autopilot")
        .header("Accept", "application/vnd.github+json");
    if let Ok(token) = std::env::var("GITHUB_TOKEN") {
        req = req.bearer_auth(token);
    }
    let v: Value = req.send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    if v.get("merged").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    v.get("merged_at")?.as_str()?.parse().ok()
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn pr_parts(url: &str) -> Option<(&str, &str, &str)> {
    let rest = url.trim().strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let (owner, repo, kind, number) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let number = number.split(['#', '?']).next()?;
    let valid = kind == "pull" && is_name(owner) && is_name(repo)
        && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    valid.then_some((owner, repo, number))
}

fn repo_slug(url: &str) -> Option<String> {
    let rest = url.trim().split_once("github.com")?.1.trim_start_matches([':', '/']);
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?.trim_end_matches(".git");
    (is_name(owner) && is_name(repo)).then(|| format!("{owner}/{repo}").to_lowercase())
}

async fn archive(state: &AppState, days: i32) -> AppResult<()> {
    let mut tx = state.db.begin().await?;
    let gone: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE task SET archived_at = now()
          WHERE archived_at IS NULL
            AND (delegate_agent_id IS NULL OR agent_state IN ('done', 'stopped'))
            AND coalesce(done_at, CASE WHEN status = 'dropped' THEN updated_at END)
                < now() - make_interval(days => $1)
          RETURNING id",
    )
    .bind(days)
    .fetch_all(&mut *tx)
    .await?;
    for id in gone {
        record(&mut tx, &bot(None), TargetType::Task, id, Op::Update, json!({ "archived": true })).await?;
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, Default, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    pub accepted: i64,
    pub plans: i64,
    pub answered: i64,
    pub shipped: i64,
    pub blocked: i64,
    pub archived: i64,
}

pub async fn today<'e>(db: impl PgExecutor<'e>) -> AppResult<Today> {
    Ok(sqlx::query_as(
        "WITH mine AS (SELECT * FROM change WHERE actor = 'Autopilot' AND created_at > now() - interval '1 day')
         SELECT
           (SELECT count(*) FROM mine c JOIN task_source ts ON ts.task_id = c.target_id
             WHERE c.patch->>'status' = 'open') AS accepted,
           (SELECT count(*) FROM task_plan WHERE auto_approved AND decided_at > now() - interval '1 day') AS plans,
           (SELECT count(*) FROM note WHERE kind = 'answer' AND author_id IS NULL AND agent_id IS NULL
               AND created_at > now() - interval '1 day') AS answered,
           (SELECT count(*) FROM mine WHERE patch->>'status' IN ('shipped', 'completed', 'handoff')) AS shipped,
           (SELECT count(*) FROM mine WHERE patch->>'status' = 'blocked') AS blocked,
           (SELECT count(*) FROM mine WHERE patch ? 'archived') AS archived",
    )
    .fetch_one(db)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_pr_link() {
        assert_eq!(pr_parts("https://github.com/airtribe/api/pull/4821"), Some(("airtribe", "api", "4821")));
        assert_eq!(pr_parts("https://github.com/a/b/pull/12/files#diff"), Some(("a", "b", "12")));
        assert_eq!(pr_parts("https://github.com/a/b/pull/12#issuecomment-1"), Some(("a", "b", "12")));
        assert_eq!(pr_parts("https://github.com/a/b/issues/12"), None);
        assert_eq!(pr_parts("https://gitlab.com/a/b/pull/12"), None);
        assert_eq!(pr_parts("https://evilgithub.com/a/b/pull/12"), None);
        assert_eq!(pr_parts("https://x.example/?github.com/a/b/pull/12"), None);
        assert_eq!(pr_parts("https://github.com/a%2F..%2Fx/b/pull/12"), None);
    }

    #[test]
    fn reads_a_project_repo() {
        assert_eq!(repo_slug("https://github.com/Airtribe/API").as_deref(), Some("airtribe/api"));
        assert_eq!(repo_slug("git@github.com:airtribe/api.git").as_deref(), Some("airtribe/api"));
        assert_eq!(repo_slug("https://github.com/airtribe/api/tree/main").as_deref(), Some("airtribe/api"));
        assert_eq!(repo_slug("https://gitlab.com/airtribe/api"), None);
    }

    #[test]
    fn plan_policy() {
        assert!(!plan_passes("all", 3, true, false));
        assert!(plan_passes("none", 0, true, true));
        assert!(plan_passes("risky", 2, true, false));
        assert!(!plan_passes("risky", 1, true, false));
        assert!(!plan_passes("risky", 3, true, true));
        assert!(plan_passes("risky", 0, false, true));
    }

    #[test]
    fn says_how_long_it_waited() {
        assert_eq!(wait_label(120), "2 hours");
        assert_eq!(wait_label(60), "1 hour");
        assert_eq!(wait_label(1440), "1 day");
        assert_eq!(wait_label(45), "45 minutes");
    }
}
