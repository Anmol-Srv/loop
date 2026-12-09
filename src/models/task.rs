use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// The two tracks a task can run on, chosen by its assignee's department.
///
/// Both end at `shipped`, when the work is out in the world. Design adds
/// `research` while the work is under way and `handoff` after it, when the
/// design goes to whoever builds it.
pub const ENG_FLOW: [&str; 3] = ["open", "in_progress", "shipped"];
pub const DESIGN_FLOW: [&str; 5] = ["open", "in_progress", "research", "handoff", "shipped"];

/// Work with nothing to ship ends at `completed`, which the app calls Done.
const ENG_NO_CHANGE: [&str; 3] = ["open", "in_progress", "completed"];
const DESIGN_NO_CHANGE: [&str; 4] = ["open", "in_progress", "research", "completed"];

/// Reachable from anywhere on either track, and not part of either's order.
pub const ASIDE: [&str; 2] = ["blocked", "dropped"];

/// Where an agent's intake lands, on either track. The owner accepts it
/// (`open`) or dismisses it (`dropped`); nothing else leaves it and nothing
/// enters it — an intake is the only way in.
pub const TRIAGE: &str = "triage";

/// What an intake may call a task. The column's CHECK says the same.
pub const CATEGORIES: [&str; 5] = ["bug", "feature", "feedback", "question", "chore"];

/// The flow for a department. An unassigned task has no department and so no
/// track; engineering is the default because it is the larger half of the
/// team and because `open` is all an unassigned task can be anyway.
///
/// `needs_change` false is work with no code or design to deliver — a data
/// fix, an investigation, a question answered: its track ends at `completed`,
/// with no handoff or ship after it and no evidence asked for.
pub fn flow_of(department: Option<&str>, needs_change: bool) -> &'static [&'static str] {
    match (department == Some("design"), needs_change) {
        (true, true) => &DESIGN_FLOW,
        (true, false) => &DESIGN_NO_CHANGE,
        (false, true) => &ENG_FLOW,
        (false, false) => &ENG_NO_CHANGE,
    }
}

/// The state that means "finished" on this track. `done_at` is stamped here
/// and nowhere else, so the dashboard counts one thing.
pub fn terminal_of(department: Option<&str>, needs_change: bool) -> &'static str {
    flow_of(department, needs_change).last().expect("a flow is never empty")
}

/// When a task stops holding up the tasks that wait on it, as a SQL tuple.
///
/// Not `done_at`: that marks the end of a task's own track, which is later
/// than the moment the work it blocks can start. Design unblocks engineering
/// at `handoff` — that is what a handoff is — and engineering unblocks its
/// dependents at `completed`, not when the change finally ships. A dropped
/// blocker is resolved too; nothing is going to arrive.
pub const BLOCKER_RESOLVED: &str = "('handoff', 'completed', 'shipped', 'dropped')";

/// Every state either track can produce. For a schema or a filter menu that
/// has no one task in hand; `statuses_for` is what a real task is checked
/// against.
pub const ALL_STATUSES: [&str; 9] =
    ["triage", "open", "in_progress", "research", "completed", "handoff", "shipped", "blocked", "dropped"];

/// Every state a task on this track may hold.
pub fn statuses_for(department: Option<&str>, needs_change: bool) -> Vec<&'static str> {
    std::iter::once(TRIAGE)
        .chain(flow_of(department, needs_change).iter().chain(ASIDE.iter()).copied())
        .collect()
}

/// Where a task may go next. The one table: `set_status` refuses anything not
/// in it and `GET /api/user/tracks` serialises it, so the app can only offer
/// moves the server will take.
///
/// Membership in a track was never enough — any state was reachable from any
/// other, so an open task could be shipped past the PR check. The order is
/// the rule: the finish only from `in_progress` (or `research` on design),
/// `shipped` after `handoff` on design. Stepping back one is
/// always allowed, because work gets reopened. A no-change task has the same
/// table, cut where its track ends.
pub fn next_statuses(department: Option<&str>, needs_change: bool, from: &str) -> Vec<&'static str> {
    let all: &'static [&'static str] = match from {
        "triage" => &["open", "dropped"],
        "open" => &["in_progress", "blocked", "dropped"],
        "in_progress" if department == Some("design") => {
            &["research", "handoff", "completed", "open", "blocked", "dropped"]
        }
        "in_progress" => &["shipped", "completed", "open", "blocked", "dropped"],
        "research" => &["handoff", "completed", "in_progress", "blocked", "dropped"],
        "completed" => &["in_progress", "blocked", "dropped"],
        "handoff" => &["shipped", "in_progress", "blocked", "dropped"],
        "shipped" => &["in_progress", "blocked", "dropped"],
        "blocked" => &["in_progress", "dropped"],
        "dropped" => &["open"],
        // A state this track does not have: finished work left behind by a
        // department change. `open` is the way back onto the track.
        _ => &["open", "blocked", "dropped"],
    };
    let on = statuses_for(department, needs_change);
    all.iter().copied().filter(|s| on.contains(s)).collect()
}

/// The artifact kinds that let a task make this move, if it needs any. A
/// `manual_reason` stands in for them; nothing else does. Work with no change
/// to deliver needs none.
pub fn evidence_for(department: Option<&str>, needs_change: bool, to: &str) -> Option<&'static [&'static str]> {
    if !needs_change {
        return None;
    }
    match (department == Some("design"), to) {
        (true, "handoff") => Some(&["figma"]),
        (false, "shipped") => Some(&["pr", "commit"]),
        _ => None,
    }
}

/// The moves anyone may make, not only the holder. Shipping records a fact
/// about production rather than a claim about ownership.
pub const ANYONE: [&str; 1] = ["shipped"];

/// Where a person may move a task they hold by hand: any other state on its
/// track, no order and no evidence. Triage is the exception — only an intake
/// puts a task there. Agents and teammates still go by `next_statuses`.
pub fn free_moves(department: Option<&str>, needs_change: bool, from: &str) -> Vec<&'static str> {
    statuses_for(department, needs_change)
        .into_iter()
        .filter(|s| *s != from && *s != TRIAGE)
        .collect()
}

/// `free_moves` as the JSON `GET /api/user/tracks`
/// returns — generated, never written out, so it cannot drift from the rule.
/// `engNoChange` / `designNoChange` are the tracks of work with no PR to ship.
pub fn tracks_table() -> serde_json::Value {
    let track = |dept: Option<&str>, change: bool| -> serde_json::Map<String, serde_json::Value> {
        statuses_for(dept, change)
            .into_iter()
            .map(|from| (from.to_owned(), serde_json::json!(free_moves(dept, change, from))))
            .collect()
    };
    serde_json::json!({
        "eng": track(None, true),
        "design": track(Some("design"), true),
        "engNoChange": track(None, false),
        "designNoChange": track(Some("design"), false),
        // People move without evidence now; kept so older apps still parse.
        "evidence": { "eng": {}, "design": {} },
        "anyone": ANYONE,
    })
}

/// Where a task lands when its track changes under it — reassignment, its
/// holder changing department, or "needs a PR" switched. A status the new
/// track lacks becomes `open` (a design `handoff` given to an engineer is
/// theirs to start) — except a finished one switched to no-change, which is
/// simply done: `completed`, and a done one that now needs a change, which is
/// back in progress until it ships. The second value says whether that is the new
/// track's finish line, so `done_at` is recomputed alongside it.
pub fn settle(department: Option<&str>, needs_change: bool, status: &str) -> (String, bool) {
    let on = statuses_for(department, needs_change);
    let status = if on.contains(&status) {
        status
    } else if !needs_change && matches!(status, "handoff" | "shipped") {
        "completed"
    } else if needs_change && status == "completed" {
        "in_progress"
    } else {
        "open"
    };
    (status.to_owned(), status == terminal_of(department, needs_change))
}

/// The departments a person can belong to. A task's discipline is whoever
/// holds it, so this is the only place the vocabulary is written down.
pub const DEPARTMENTS: [&str; 3] = ["design", "frontend", "backend"];

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: Uuid,
    /// None for a standalone task: one in no project.
    pub phase_id: Option<Uuid>,
    pub title: String,
    pub body: String,
    pub status: String,
    pub priority: i32,
    pub assignee_kind: Option<String>,
    pub assignee_person_id: Option<Uuid>,
    pub assignee_token_id: Option<Uuid>,
    pub claimed_by: Option<String>,
    pub claim_expires_at: Option<DateTime<Utc>>,
    pub blocked_by: Vec<Uuid>,
    /// Why this was completed with nothing to point at. Only ever set by the
    /// transition that had no evidence.
    pub manual_reason: Option<String>,
    pub done_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// The finishing status the delegate agent submitted for review.
    pub review_target: Option<String>,
    /// Set while the task itself is archived. Its project can archive it too:
    /// see `TaskRow::project_archived_at`.
    pub archived_at: Option<DateTime<Utc>>,
    /// The agent this task is handed off to, if any: `{id, handle, name,
    /// runtime, ownerName, state, now, nowAt, delegatedAt}`, plus `lastSeenAt`
    /// on a single-task read. Built in SQL so every query that returns a task
    /// carries it without a second round trip.
    pub delegate: Option<serde_json::Value>,
    /// bug, feature, feedback, question or chore; set at intake or by any
    /// writer later.
    pub category: Option<String>,
    /// A folder from the assignee's own list, by name, to work in when this
    /// task has no project (or its project has no folder for them). `None`
    /// leaves it to their default. The name, not an id — folders are per
    /// person, and `controllers::agent::context` resolves it against
    /// whoever the task is delegated to, the only place that person is known.
    pub folder_name: Option<String>,
    /// When the owner approved the current hand-off's plan, or `None` before
    /// that (or once a fresh plan clears it). No content, so — unlike `brief`
    /// on `TaskRow` — every viewer reads it: it is what a teammate's neutral
    /// "Plan approved" line is built from.
    pub plan_approved_at: Option<DateTime<Utc>>,
    /// Whether it delivers a change — a PR to ship, a design to hand off. Off,
    /// its track ends at `completed` and nothing needs evidence.
    pub needs_change: bool,
}

/// A task plus the names a list needs to render a row, and a count of how many
/// of its blockers are finished. Every personal view — by id, mine, available,
/// the home screen — returns this one shape so a client has a single row type.
#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TaskRow {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub task: Task,
    /// All three None for a standalone task.
    pub project_id: Option<Uuid>,
    pub project_name: Option<String>,
    pub phase_name: Option<String>,
    /// The person holding it, by name and address, so a row never has to
    /// look an id up to say who.
    pub assignee_name: Option<String>,
    pub assignee_email: Option<String>,
    /// The assignee's department. `None` when nobody holds the task — an
    /// unassigned task belongs to no discipline yet, which is the truth.
    pub discipline: Option<String>,
    pub blockers_total: i64,
    pub blockers_done: i64,
    /// Set while the project is archived, which archives every task in it.
    pub project_archived_at: Option<DateTime<Utc>>,
    /// Whether the viewer may archive, restore or delete it: `can_manage`.
    pub can_archive: bool,
    pub can_delete: bool,
    /// Whether the viewer may read the agent's private side of this task —
    /// questions, answers, instructions, the step log: `sees_agent_private`.
    pub can_see_agent_private: bool,
    /// Where an intake agent found it: `{kind, url, channel, channelName,
    /// author, text, thread, receivedAt, reason, confidence, private, files}`,
    /// or null. `thread` is the earlier messages, oldest first:
    /// `[{author, text, ts, receivedAt}]`. A direct message's author, text and thread are only for
    /// `sees_agent_private`; everyone else reads "From a direct message".
    /// `files` is `[{id, name, mime, size, width, height}]`, each one
    /// withheld on the same rule as the message it came with.
    pub source: Option<serde_json::Value>,
    /// `[{id, name, colour}]`, by name; the shared label vocabulary.
    pub labels: serde_json::Value,
    /// The owner's optional note at hand-off, set on the current delegation
    /// only. Masked the same as the agent's private side —
    /// `sees_agent_private` — since it is the owner's alone to write and read.
    pub brief: Option<String>,
    /// The watcher's local Claude Code session for this task, once one
    /// exists: `{sessionId, cwd, runtime, startedAt}`. Masked like `brief` —
    /// it is where the owner's Mac keeps the conversation, so only they (or
    /// an admin) can see it, let alone attach to it.
    pub agent_session: Option<serde_json::Value>,
    /// Files people attached by hand, newest first: `[{id, name, mime, size,
    /// width, height, addedBy, addedById, createdAt}]`. Intake's files stay
    /// under `source.files`.
    pub files: serde_json::Value,
}

#[derive(Debug, Default)]
pub struct TaskFilter {
    pub department: Option<String>,
    pub project_id: Option<Uuid>,
    pub phase_id: Option<Uuid>,
    pub status: Option<String>,
    pub assignee_email: Option<String>,
    pub assignee_kind: Option<String>,
    /// Only archived tasks (its own flag or its project's) instead of only
    /// live ones.
    pub archived: bool,
}

/// Who may archive, restore, delete or move a task between projects: anyone
/// on the team. SQL for the person bound at `viewer` — selected into every `TaskRow`
/// and checked by the controller before it acts, so the app and the server
/// ask one question.
pub fn can_manage(viewer: &str) -> String {
    // Anyone on the team, not only the creator or an admin: archiving and
    // deleting are everyday tidying. An agent never acts here (its routes
    // don't reach these), and a task an agent holds is refused separately.
    format!("EXISTS (SELECT 1 FROM person WHERE id = {viewer} AND deleted_at IS NULL)")
}

/// Who may read the private side of a task's agent session: the task's
/// owner (its assignee, the person who hands it to their agent) or an admin.
/// SQL over `t`, for the person bound at `viewer`; a NULL viewer sees nothing.
pub fn sees_agent_private(viewer: &str) -> String {
    format!(
        "(coalesce(t.assignee_person_id = {viewer}, false)
          OR EXISTS (SELECT 1 FROM person WHERE id = {viewer} AND role = 'admin'))"
    )
}

/// A task that is neither archived nor in an archived project, as SQL over
/// `t` alone, for the queries that do not join the project.
/// A standalone task (no phase) is archived only by its own flag.
pub const LIVE: &str = "(t.archived_at IS NULL AND NOT EXISTS
    (SELECT 1 FROM phase ph JOIN project pr ON pr.id = ph.project_id
      WHERE ph.id = t.phase_id AND pr.archived_at IS NOT NULL))";

/// An agent still holds the task: it has to be taken back before the task can
/// be archived or deleted. The delegate stays on a finished task as history.
pub const HELD: &str = "(t.delegate_agent_id IS NOT NULL
    AND coalesce(t.agent_state, '') NOT IN ('done', 'stopped')
    AND t.done_at IS NULL AND t.status <> 'dropped')";

macro_rules! plain_task_columns {
    () => {
        "id, phase_id, title, body, status, priority, \
         assignee_kind, assignee_person_id, assignee_token_id, claimed_by, \
         claim_expires_at, blocked_by, manual_reason, done_at, created_at, updated_at, \
         review_target, archived_at, category, folder_name, plan_approved_at, needs_change"
    };
}

/// The delegate as one JSON value. Unqualified column names, so it reads the
/// same in a `RETURNING` and in a `FROM task t` select.
macro_rules! delegate_column {
    () => {
        "(SELECT json_build_object('id', a.id, 'handle', a.handle, 'name', a.name, \
                 'runtime', a.runtime, 'ownerName', (SELECT name FROM person WHERE id = a.owner_id), \
                 'ownerEmail', (SELECT email FROM person WHERE id = a.owner_id), \
                 'state', agent_state, 'now', agent_now, 'nowAt', agent_now_at, \
                 'delegatedAt', delegated_at) \
            FROM agent a WHERE a.id = delegate_agent_id) AS delegate"
    };
}

pub const TASK_COLUMNS: &str = concat!(plain_task_columns!(), ", ", delegate_column!());

/// `TASK_COLUMNS` for a query that names the task `t`.
pub fn task_columns_t() -> String {
    format!("t.{}, {}", plain_task_columns!().replace(", ", ", t."), delegate_column!())
}

/// The `SELECT ... FROM` for a `TaskRow`, ending before any `WHERE`.
/// `viewer` is the placeholder (or `NULL::uuid`) `canArchive` is worked out
/// for.
///
/// ponytail: the two blocker counts are correlated subqueries, one pair per
/// row. A board is hundreds of tasks, not millions, and `blocked_by` is empty
/// for nearly all of them. If a personal list ever gets slow, this becomes one
/// `LEFT JOIN LATERAL` over `unnest(blocked_by)`.
pub fn task_row_select(viewer: &str) -> String {
    format!(
        "SELECT {cols},
                ph.project_id, pr.name AS project_name, ph.name AS phase_name,
                own.name AS assignee_name, own.email AS assignee_email,
                own.department AS discipline,
                (SELECT count(*) FROM task b WHERE b.id = ANY(t.blocked_by)) AS blockers_total,
                (SELECT count(*) FROM task b
                  WHERE b.id = ANY(t.blocked_by) AND b.status IN {RESOLVED}) AS blockers_done,
                pr.archived_at AS project_archived_at,
                {can} AS can_archive, {can} AS can_delete,
                {private} AS can_see_agent_private,
                (SELECT json_build_object('kind', s.kind, 'url', s.url, 'channel', s.channel,
                        'channelName', s.channel_name, 'receivedAt', s.received_at,
                        'reason', CASE WHEN NOT s.private OR {private} THEN s.reason END,
                        'confidence', s.confidence, 'private', s.private,
                        'agentName', (SELECT a.name FROM agent a WHERE a.id = s.agent_id),
                        'author', CASE WHEN NOT s.private OR {private} THEN s.author END,
                        'text', CASE WHEN NOT s.private OR {private} THEN s.text
                                     ELSE 'From a direct message' END,
                        'thread', CASE WHEN NOT s.private OR {private} THEN s.thread ELSE '[]' END,
                        'files', {files},
                        'suggestedProjectId', s.suggested_project_id,
                        'suggestedProjectName', (SELECT sp.name FROM project sp
                                                  WHERE sp.id = s.suggested_project_id AND sp.archived_at IS NULL))
                   FROM task_source s WHERE s.task_id = t.id AND NOT s.appended) AS source,
                coalesce((SELECT json_agg(json_build_object('id', l.id, 'name', l.name, 'colour', l.colour)
                                          ORDER BY l.name)
                            FROM task_label tl JOIN label l ON l.id = tl.label_id
                           WHERE tl.task_id = t.id), '[]') AS labels,
                CASE WHEN {private} THEN t.brief END AS brief,
                CASE WHEN {private} THEN t.agent_session END AS agent_session,
                coalesce((SELECT json_agg(json_build_object('id', f.id, 'name', f.name, 'mime', f.mime,
                                 'size', f.size, 'width', f.width, 'height', f.height,
                                 'addedBy', p.name, 'addedById', f.added_by, 'createdAt', f.created_at)
                                 ORDER BY f.created_at DESC)
                            FROM task_file f LEFT JOIN person p ON p.id = f.added_by
                           WHERE f.task_id = t.id AND f.added_by IS NOT NULL), '[]') AS files
           FROM task t
           LEFT JOIN phase ph ON ph.id = t.phase_id
           LEFT JOIN project pr ON pr.id = ph.project_id
           LEFT JOIN person own ON own.id = t.assignee_person_id",
        cols = task_columns_t(),
        can = can_manage(viewer),
        private = sees_agent_private(viewer),
        files = format!(
            "coalesce((SELECT json_agg(json_build_object('id', f.id, 'name', f.name, 'mime', f.mime,
                                'size', f.size, 'width', f.width, 'height', f.height) ORDER BY f.created_at, f.name)
                         FROM task_file f WHERE f.task_id = t.id AND f.added_by IS NULL AND {}), '[]')",
            file_visible(viewer)
        ),
        RESOLVED = BLOCKER_RESOLVED,
    )
}

/// Whether the viewer at `viewer` may read file `f` of task `t`: it is
/// withheld exactly when the message it came with is — a direct message's
/// files are the owner's and admins'. One rule for the list and the bytes.
pub fn file_visible(viewer: &str) -> String {
    format!(
        "NOT EXISTS (SELECT 1 FROM task_source fs
                      WHERE fs.task_id = f.task_id AND fs.source_key = f.source_key AND fs.private
                        AND NOT {})",
        sees_agent_private(viewer)
    )
}
