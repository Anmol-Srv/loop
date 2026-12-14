//! Home shows team progress or work currently assigned to the viewer.
//! The same rollup feeds the Inbox team digest. Project alerts, workload
//! and active agents belong to the team view only.
//!
//! Two fetches. `GET /api/user/home` carries the projects rollup and the team
//! band; other views drop it under the key `"home"` when they change a task,
//! so the name is load-bearing. `GET /api/user/tasks` is the whole workspace,
//! one row per task.
//!
//! At a few thousand rows, sorting, indexing and tallying that list every
//! frame was most of the frame. So all of it is derived once per payload —
//! `Derived`, redone when either reply's generation moves — and a frame only
//! filters and draws.
//!
//! Every number here counts the same population, the non-dropped tasks.
//!
//! Approvals are gone from this page: the inbox owns them. Nobody takes work
//! here: a task is handed out when it is written, and its assignee is the
//! only one who can move it.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Local, NaiveDate, Utc};
use egui::{Align, Layout, RichText};
use serde_json::Value;

use super::menus::Viewer;
use crate::desktop::design::table::{self, Col};
use crate::desktop::design::{
    avatar, cards as c, colour, radius, shell, size, space, status_colour, status_label, text, theme, viz,
    widgets as w,
};
use crate::desktop::net::{memo, Net};
use crate::desktop::{App, Tab};

const HOME: &str = "home";
/// The whole workspace, unfiltered.
const TASKS: &str = "home:tasks";
/// The attention list's table id. Its own, so its hover never lights a task row.
const ATTENTION: &str = "home:attention";

/// Days in the completed chart. Seven, because the label says week.
const WEEK: usize = 7;
const WEEKS: usize = 8;

/// A project due within this many days with under half its work done is at
/// risk. A week is one planning cycle: still enough time to cut scope.
const AT_RISK_DAYS: i64 = 7;
/// In progress with no update for longer than this reads as stalled. A working
/// week — shorter flags anyone who took a long weekend.
const STALLED_DAYS: i64 = 5;
/// The attention list is the top of the pile, not the pile: past six rows it
/// pushes the figures below the fold, and the table has the rest.
const ATTENTION_MAX: usize = 6;

/// The status vocabulary, in the order it reads in the filter menu: the two
/// tracks' happy paths first, then the two states either track can land in.
/// `status_label` turns each one into words.
const STATUSES: [&str; 8] =
    ["open", "in_progress", "research", "completed", "handoff", "shipped", "blocked", "dropped"];

/// The statuses at which a task stops holding up the tasks that wait on it.
/// Mirrors the server's `BLOCKER_RESOLVED`: a design handoff unblocks the
/// engineer, it does not have to ship first.
const BLOCKER_RESOLVED: [&str; 4] = ["handoff", "completed", "shipped", "dropped"];

/// The attention list: what kind of trouble, what is in it, and why. Two fill
/// columns so a long project name and a long reason share the slack.
const COL_SIGNAL: f32 = 84.0;
const ATTENTION_COLS: [Col; 3] = [
    Col::left("", COL_SIGNAL),
    Col::fill("", 140.0),
    Col::fill("", 180.0),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Quick {
    DoneWeek,
}

impl Quick {
    pub(super) fn holds(self, t: &Value) -> bool {
        match self {
            Quick::DoneWeek => done_days(t).is_some_and(|d| (0..WEEK as i64).contains(&d)),
        }
    }
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let viewer = Viewer::of(app);
    let mut new_task = false;
    shell::page_title(ui, "Home", "", |ui| {
        if viewer.can_write {
            new_task = super::new_task::button(ui);
        }
    });
    body(app, ui);
    if new_task {
        super::new_task::open(app);
    }
}

fn autopilot_strip(app: &App, ui: &mut egui::Ui) {
    let today = app.net.as_ref().and_then(|n| n.data(HOME)).and_then(|h| h.get("autopilot")).cloned();
    if let Some(line) = today.as_ref().and_then(autopilot_line) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::SM;
            ui.label(RichText::new(egui_phosphor::regular::LIGHTNING).size(text::BODY).color(colour::ACCENT()));
            ui.label(RichText::new(line).size(text::SMALL).color(colour::TEXT_2()));
        });
        ui.add_space(space::LG);
    }
}

pub fn digest(ctx: &egui::Context, net: &mut Net) -> String {
    net.get_once(HOME, "/api/user/home");
    net.get_once(TASKS, "/api/user/tasks");
    if net.data(HOME).is_none() || net.data(TASKS).is_none() {
        return "Loading\u{2026}".to_owned();
    }
    let stamp = (net.generation(HOME), net.generation(TASKS), Utc::now().timestamp() / 3600);
    let (home, tasks) = (net.shared(HOME), net.shared(TASKS));
    let d = memo(ctx, egui::Id::new(DERIVED), stamp, || derive(home, tasks, None));
    let mut parts = Vec::new();
    match d.alerts.len() {
        0 => {}
        1 => parts.push("1 thing needs a look".to_owned()),
        n => parts.push(format!("{n} things need a look")),
    }
    let handled: i64 = net
        .data(HOME)
        .and_then(|h| h.get("autopilot"))
        .and_then(Value::as_object)
        .map_or(0, |o| o.values().filter_map(Value::as_i64).sum());
    if handled > 0 {
        parts.push(format!("Autopilot handled {handled} in the last day"));
    }
    if parts.is_empty() {
        "All quiet".to_owned()
    } else {
        parts.join(" \u{00B7} ")
    }
}

fn autopilot_line(today: &Value) -> Option<String> {
    let said: Vec<String> = [
        ("accepted", "filing accepted", "filings accepted"),
        ("plans", "plan approved", "plans approved"),
        ("answered", "question answered", "questions answered"),
        ("shipped", "task shipped", "tasks shipped"),
        ("blocked", "task marked blocked", "tasks marked blocked"),
        ("archived", "task archived", "tasks archived"),
    ]
    .iter()
    .filter_map(|(key, one, many)| {
        let n = num(today, key);
        match n {
            0 => None,
            1 => Some(format!("1 {one}")),
            _ => Some(format!("{n} {many}")),
        }
    })
    .collect();
    (!said.is_empty()).then(|| format!("Autopilot, last 24 hours: {}", said.join(", ")))
}

fn body(app: &mut App, ui: &mut egui::Ui) {
    let my_person_id = me_str(app, "personId");
    let scope = ui.id().with("home:scope");
    let mut personal = ui.ctx().data(|d| d.get_temp(scope)).unwrap_or(false);
    if let Some(index) = c::tabs(ui, &["Team", "My progress"], usize::from(personal)) {
        personal = index == 1;
        ui.ctx().data_mut(|d| d.insert_temp(scope, personal));
    }
    if !personal {
        autopilot_strip(app, ui);
    }
    let net = app.net.as_mut().unwrap();

    net.get_once(HOME, "/api/user/home");
    net.get_once(TASKS, "/api/user/tasks");
    // With the rest, not once the figures are drawn: that made it a second wave.
    net.get_once(super::agent_session::ACTIVE_KEY, "/api/user/agents/active");

    let loading = net.is_loading(HOME) || net.is_loading(TASKS);
    let error = net.error(HOME).or_else(|| net.error(TASKS)).map(str::to_owned);
    // The alerts and the week chart read the clock, so a new hour counts as
    // a change too.
    // ponytail: hourly, so "stalled" can trail the real moment by up to an hour.
    let stamp = (net.generation(HOME), net.generation(TASKS), Utc::now().timestamp() / 3600);
    let (home, tasks) = (net.shared(HOME), net.shared(TASKS));
    let owner = personal.then_some(my_person_id.as_str());
    let key = egui::Id::new(DERIVED);
    let d = memo(ui.ctx(), owner.map_or(key, |id| key.with(id)), stamp, || derive(home, tasks, owner));

    if let Some(err) = &error {
        if w::error_retry(ui, err) {
            let net = app.net.as_mut().unwrap();
            net.invalidate(HOME);
            net.invalidate(TASKS);
        }
        return;
    }
    if loading && d.all.is_empty() {
        w::loading(ui, "Loading your dashboard");
        return;
    }

    ui.add_space(space::MD);
    progress(ui, &d);
    ui.add_space(space::LG);

    // ---- what a lead opens this page for: the list of things going wrong
    let mut go: Option<Target> = None;
    if !d.alerts.is_empty() {
        attention_list(ui, &d.alerts, &mut go);
    }

    // ---- this week, and who holds what
    let mut narrowed: Option<(Option<Quick>, Option<String>)> = None;
    ui.add_space(space::XL);
    let (opened, show_all) = this_week(ui, &d, d.rows());
    if let Some(id) = opened {
        go = Some(Target::Task(id));
    }
    if show_all {
        narrowed = Some((Some(Quick::DoneWeek), personal.then(|| me_str(app, "email"))));
    }
    if !personal {
        ui.add_space(space::LG);
        if let Some(email) = team(ui, &d) {
            narrowed = Some((None, Some(email)));
        }

        // ---- whose agents are holding what, right now
        if let Some(id) = super::agent_session::at_work(ui, app.net.as_mut().unwrap(), &my_person_id) {
            go = Some(Target::Task(id));
        }
    }
    ui.add_space(space::XXL);

    if let Some((quick, owner)) = narrowed {
        super::mytasks::show_all(ui.ctx(), quick, owner);
        app.tab = Tab::AllTasks;
    }
    match go {
        Some(Target::Task(id)) => app.task = Some(id),
        Some(Target::Project(id)) => {
            app.tab = Tab::Projects;
            app.project = Some(id);
        }
        None => {}
    }
}

// ------------------------------------------------------------ derived, once

/// Where the derived page lives in egui's temp store.
const DERIVED: &str = "home:derived";

/// Everything this page works out from its two payloads. Rows point back into
/// `tasks` by index rather than copying it.
struct Derived {
    tasks: Arc<Value>,
    /// Every task, newest first, dropped included.
    all: Vec<Row>,
    alerts: Vec<Alert>,
    completed: CompletedFigures,
    mix: Mix,
    /// Everyone holding live work, busiest first.
    team: Vec<Member>,
    /// Indexes into `all` of what finished in the last seven days, newest first.
    finished: Vec<usize>,
}

/// One task as the page needs it.
struct Row {
    /// Index into the `/tasks` array.
    at: usize,
    bucket: &'static str,
    /// At the end of its track (`doneAt` set).
    finished: bool,
    /// Days since it finished, when it has.
    done_days: Option<i64>,
    /// Its assignee's person id.
    owner: Option<String>,
}

impl Derived {
    fn rows(&self) -> &[Value] {
        self.tasks.as_array().map(Vec::as_slice).unwrap_or_default()
    }
}

fn derive(home: Option<Arc<Value>>, tasks: Option<Arc<Value>>, owner: Option<&str>) -> Derived {
    let home = home.unwrap_or_else(|| Arc::new(Value::Null));
    let tasks = tasks.unwrap_or_else(|| Arc::new(Value::Null));
    let rows: &[Value] = tasks.as_array().map(Vec::as_slice).unwrap_or_default();
    let projects = if owner.is_some() { Vec::new() } else { list(&home, "projects") };

    // Every task in the workspace, newest first. The list should not reshuffle
    // when a filter narrows it.
    let mut order: Vec<usize> = (0..rows.len()).filter(|&i| str_at(&rows[i], "status") != Some("triage")).collect();
    order.sort_by(|&a, &b| {
        str_at(&rows[b], "createdAt")
            .unwrap_or_default()
            .cmp(str_at(&rows[a], "createdAt").unwrap_or_default())
    });

    // Blockers resolve against the whole list, dropped included — a dropped
    // blocker is a resolved one, and it still has a title.
    let by_id: HashMap<&str, &Value> =
        order.iter().filter_map(|&i| Some((str_at(&rows[i], "id")?, &rows[i]))).collect();

    // Keep blocker lookups workspace-wide even when a teammate holds the dependency.
    if let Some(id) = owner {
        order.retain(|&i| !id.is_empty() && str_at(&rows[i], "assigneePersonId") == Some(id));
    }
    let all: Vec<Row> = order
        .iter()
        .map(|&i| {
            let t = &rows[i];
            let done_days = done_days(t);
            Row {
                at: i,
                bucket: bucket(t),
                finished: done_days.is_some(),
                done_days,
                owner: str_at(t, "assigneePersonId").map(str::to_owned),
            }
        })
        .collect();

    // Dropped work is not work: every number on this page counts the rest.
    let live: Vec<&Value> =
        all.iter().filter(|r| r.bucket != "dropped").map(|r| &rows[r.at]).collect();

    Derived {
        alerts: attention(&projects, &live, &by_id),
        completed: completed_figures(&live),
        mix: Mix::from_rows(&live),
        team: members(&all, rows),
        finished: {
            let mut f: Vec<usize> = (0..all.len())
                .filter(|&i| all[i].bucket != "dropped" && all[i].done_days.is_some_and(|d| (0..WEEK as i64).contains(&d)))
                .collect();
            f.sort_by(|&a, &b| {
                str_at(&rows[all[b].at], "doneAt").unwrap_or_default().cmp(str_at(&rows[all[a].at], "doneAt").unwrap_or_default())
            });
            f
        },
        all,
        tasks: tasks.clone(),
    }
}

// ----------------------------------------------------------- needs attention

#[derive(Clone)]
enum Target {
    Project(String),
    Task(String),
}

/// One row of the attention list. `rank` is the kind of trouble, most severe
/// first; `weight` orders rows of the same kind, larger first.
struct Alert {
    rank: u8,
    weight: i64,
    tone: c::Tone,
    signal: &'static str,
    subject: String,
    reason: String,
    target: Target,
}

/// Everything worth a lead's attention, most severe first, capped.
///
/// Team trouble only; what waits on me lives in the Inbox. Five kinds, in
/// order: a project past its date, a task waiting on another, a project that
/// will miss its date at this pace, work nobody has touched, and urgent work
/// nobody holds. Past-due
/// outranks blocked because a date is a promise to someone outside the team;
/// a blocked task is still internal.
fn attention(
    projects: &[&Value],
    live: &[&Value],
    by_id: &HashMap<&str, &Value>,
) -> Vec<Alert> {
    let today = Local::now().date_naive();
    let mut out = Vec::new();

    for p in projects {
        let status = str_at(p, "status").unwrap_or_default();
        let Some(target) = str_at(p, "targetDate").and_then(|d| d.parse::<NaiveDate>().ok())
        else {
            continue;
        };
        let (done, total) = (num(p, "done"), num(p, "total"));
        let progress = format!("{done} of {total} done");
        let days = (target - today).num_days();
        let subject = str_at(p, "name").unwrap_or_default().to_owned();
        let id = str_at(p, "id").unwrap_or_default().to_owned();

        if days < 0 && (status == "active" || status == "paused") {
            out.push(Alert {
                rank: 1,
                weight: -days,
                tone: c::Tone::Blocked,
                signal: "Overdue",
                subject,
                reason: format!("{} past target · {progress}", plural(-days as usize, "day")),
                target: Target::Project(id),
            });
        } else if status == "active" && days <= AT_RISK_DAYS && done * 2 < total {
            let due = match days {
                0 => "due today".to_owned(),
                d => format!("due in {}", plural(d as usize, "day")),
            };
            out.push(Alert {
                rank: 4,
                weight: -days,
                tone: c::Tone::Running,
                signal: "At risk",
                subject,
                reason: format!("{due} · {progress}"),
                target: Target::Project(id),
            });
        }
    }

    for t in live {
        if finished(t) {
            continue;
        }
        let id = str_at(t, "id").unwrap_or_default().to_owned();
        let subject = str_at(t, "title").unwrap_or_default().to_owned();
        let priority = num(t, "priority");

        if outstanding(t) > 0 {
            out.push(Alert {
                rank: 2,
                weight: -priority,
                tone: c::Tone::Blocked,
                signal: "Blocked",
                subject,
                reason: format!("waiting on {}", blocker(t, by_id)),
                target: Target::Task(id),
            });
            continue;
        }

        let idle = days_since(str_at(t, "updatedAt").unwrap_or_default());
        if str_at(t, "status") == Some("in_progress") && idle > STALLED_DAYS {
            let who = str_at(t, "assigneeName").map(first_name).unwrap_or("nobody");
            out.push(Alert {
                rank: 5,
                weight: idle,
                tone: c::Tone::Running,
                signal: "Stalled",
                subject,
                reason: format!("no update in {} · {who}", plural(idle as usize, "day")),
                target: Target::Task(id),
            });
        } else if priority <= 1 && str_at(t, "assigneeName").is_none() {
            out.push(Alert {
                rank: 6,
                weight: -priority,
                tone: c::Tone::Quiet,
                signal: "Unassigned",
                subject,
                reason: format!("P{priority} · nobody holds it"),
                target: Target::Task(id),
            });
        }
    }

    out.sort_by_key(|a| (a.rank, -a.weight));
    out
}

/// The attention list, as a table: one surface, row rules, hover and keyboard
/// reach for free. A card per alert was the other option, and six cards is
/// the column-of-cards this page stopped being.
fn attention_list(ui: &mut egui::Ui, alerts: &[Alert], go: &mut Option<Target>) {
    let all_id = egui::Id::new(ATTENTION).with("all");
    let all: bool = ui.ctx().data_mut(|d| d.get_temp(all_id)).unwrap_or(false);
    let shown = if all { alerts } else { &alerts[..alerts.len().min(ATTENTION_MAX)] };
    shell::section_count_with(ui, "Needs attention", alerts.len(), |ui| {
        if alerts.len() <= ATTENTION_MAX {
            return;
        }
        if w::link(ui, if all { "Show less" } else { "Show all" }).clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(all_id, !all));
        }
        if !all {
            w::caption(ui, &format!("the {} most severe", shown.len()));
        }
    });
    let clicked = table::show(ui, ATTENTION, &ATTENTION_COLS, shown.len(), |row, i| {
        let a = &shown[i];
        row.at(0, |ui| {
            c::chip(ui, a.signal, a.tone, true);
        });
        row.strong(1, &a.subject, colour::TEXT());
        row.muted(2, &a.reason);
    });
    if let Some(i) = clicked {
        *go = Some(shown[i].target.clone());
    }
}

// ------------------------------------------------------------------- figures

/// One person's live work, split the way the Team list draws it.
struct Member {
    id: String,
    name: String,
    seed: String,
    in_progress: usize,
    to_ship: usize,
    blocked: usize,
    open: usize,
}

impl Member {
    fn total(&self) -> usize {
        self.in_progress + self.to_ship + self.blocked + self.open
    }
}

/// Everyone holding live work, busiest first. Finished and dropped work is
/// not load.
fn members(all: &[Row], rows: &[Value]) -> Vec<Member> {
    let mut by: Vec<Member> = Vec::new();
    for r in all.iter().filter(|r| !r.finished && r.bucket != "dropped") {
        let Some(id) = &r.owner else { continue };
        let at = match by.iter().position(|m| &m.id == id) {
            Some(at) => at,
            None => {
                by.push(Member {
                    id: id.clone(),
                    name: str_at(&rows[r.at], "assigneeName").unwrap_or("Someone").to_owned(),
                    seed: str_at(&rows[r.at], "assigneeEmail")
                        .or(str_at(&rows[r.at], "assigneeName"))
                        .unwrap_or("Someone")
                        .to_owned(),
                    in_progress: 0,
                    to_ship: 0,
                    blocked: 0,
                    open: 0,
                });
                by.len() - 1
            }
        };
        let m = &mut by[at];
        match r.bucket {
            "in_progress" | "research" => m.in_progress += 1,
            "handoff" => m.to_ship += 1,
            "blocked" => m.blocked += 1,
            _ => m.open += 1,
        }
    }
    by.sort_by(|a, b| b.total().cmp(&a.total()).then(a.name.cmp(&b.name)));
    by
}

pub(super) fn count_tab(ui: &mut egui::Ui, word: &str, n: usize, on: bool, alarm: bool) -> egui::Response {
    let font = egui::FontId::new(
        text::SMALL,
        egui::FontFamily::Name(if on { theme::SEMIBOLD } else { theme::MEDIUM }.into()),
    );
    let label = ui.painter().layout_no_wrap(word.to_owned(), font.clone(), if on { colour::TEXT() } else { colour::TEXT_2() });
    let ink = match () {
        _ if alarm && n > 0 => colour::DANGER(),
        _ if on => colour::TEXT_2(),
        _ => colour::TEXT_FAINT(),
    };
    let figure = ui.painter().layout_no_wrap(n.to_string(), egui::FontId::proportional(text::SMALL), ink);
    let width = space::MD * 2.0 + label.size().x + space::XS + figure.size().x;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(width, size::CONTROL), egui::Sense::click());
    let spoken = format!("{word}: {n}");
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, &spoken));
    let r = crate::desktop::design::motion::operable(ui, r, radius::SM as f32);
    let hot = r.hovered() || r.has_focus();
    let rest = if on { colour::SURFACE_ACTIVE() } else { colour::TRANSPARENT() };
    let fill = crate::desktop::design::motion::hover_fill(ui, r.id.with("fill"), hot && !on, rest, colour::SURFACE_HOVER());
    let p = ui.painter();
    if fill != colour::TRANSPARENT() {
        p.rect_filled(rect, radius::SM as f32, fill);
    }
    let x = rect.left() + space::MD;
    let y = rect.center().y;
    let label_w = label.size().x;
    p.galley(egui::pos2(x, y - label.size().y / 2.0), label, colour::TEXT());
    p.galley(egui::pos2(x + label_w + space::XS, y - figure.size().y / 2.0), figure, ink);
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r
}

/// The five most recent finishes and a link to the full filtered list.
fn this_week(ui: &mut egui::Ui, d: &Derived, rows: &[Value]) -> (Option<String>, bool) {
    let mut open = None;
    let mut all = false;
    shell::section_count_with(ui, "Finished this week", d.completed.total, |_| {});
    if d.finished.is_empty() {
        w::muted(ui, "Nothing finished in the last seven days yet.");
        return (open, all);
    }
    for &i in d.finished.iter().take(5) {
        let t = &rows[d.all[i].at];
        if finished_row(ui, t) {
            open = str_at(t, "id").map(str::to_owned);
        }
    }
    if d.finished.len() > 5 && w::link(ui, &format!("Show all {}", d.finished.len())).clicked() {
        all = true;
    }
    (open, all)
}

/// A finished task: its end state, the title, who, when. The row opens it.
fn finished_row(ui: &mut egui::Ui, t: &Value) -> bool {
    let status = str_at(t, "status").unwrap_or("completed");
    let title = str_at(t, "title").unwrap_or("Untitled");
    let who = str_at(t, "assigneeName").map(first_name).unwrap_or("");
    let when = str_at(t, "doneAt").map(age).unwrap_or_default();
    let r = w::row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = space::SM;
        w::dot(ui, status_colour(status));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(when).size(text::CAPTION).color(colour::TEXT_FAINT()));
            if !who.is_empty() {
                ui.label(RichText::new(who).size(text::SMALL).color(colour::TEXT_MUTED()));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(title).size(text::SMALL).color(colour::TEXT())).truncate());
            });
        });
    });
    r.on_hover_text(format!("{} \u{00B7} open the task", status_label(status))).clicked()
}

/// Team: everyone's live work by state, as dots and words. A row opens All
/// tasks narrowed to that person; it comes back as their email.
fn team(ui: &mut egui::Ui, d: &Derived) -> Option<String> {
    let mut picked = None;
    shell::section_with(ui, "Live work per person", |_| {});
    ui.scope(|ui| {
        if d.team.is_empty() {
            w::muted(ui, "Nobody holds live work right now.");
            return;
        }
        for m in &d.team {
            let r = w::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = space::SM;
                avatar::small(ui, &m.seed, size::AVATAR_SM);
                let name_w = 110.0;
                let (nr, _) = ui.allocate_exact_size(egui::vec2(name_w, size::ROW), egui::Sense::hover());
                let g = w::truncated(ui, first_name(&m.name), egui::FontId::proportional(text::SMALL),
                    colour::TEXT(), name_w);
                ui.painter().galley(egui::pos2(nr.left(), nr.center().y - g.size().y / 2.0), g, colour::TEXT());
                ui.spacing_mut().item_spacing.x = space::LG;
                for (n, words, tone) in [
                    (m.in_progress, "in progress", c::Tone::Running),
                    (m.to_ship, "to ship", c::Tone::Info),
                    (m.blocked, "blocked", c::Tone::Blocked),
                    (m.open, "not started", c::Tone::Neutral),
                ] {
                    if n > 0 {
                        c::state(ui, &format!("{n} {words}"), tone);
                    }
                }
            });
            if r.on_hover_text("Show their tasks").clicked() {
                picked = Some(m.seed.clone());
            }
        }
    });
    picked
}

/// Finishes per week for the last eight, bucketed on `doneAt`: the moment
/// the task reached the end of its track, not the last time anyone touched it.
/// `total` is this week's.
struct CompletedFigures {
    total: usize,
    weeks: [usize; WEEKS],
}

fn completed_figures(rows: &[&Value]) -> CompletedFigures {
    let today = Local::now().date_naive();
    let mut weeks = [0usize; WEEKS];
    for t in rows {
        let Some(raw) = str_at(t, "doneAt") else { continue };
        let Ok(when) = DateTime::parse_from_rfc3339(raw) else { continue };
        let days = (today - when.with_timezone(&Local).date_naive()).num_days();
        if (0..(WEEKS * WEEK) as i64).contains(&days) {
            weeks[WEEKS - 1 - days as usize / WEEK] += 1;
        }
    }
    CompletedFigures { total: weeks[WEEKS - 1], weeks }
}

#[derive(Default)]
struct Mix {
    // Not started, active (including research and handoff), blocked, finished.
    states: [usize; 4],
    priorities: [usize; 5],
}

impl Mix {
    fn from_rows(rows: &[&Value]) -> Self {
        let mut mix = Self::default();
        for t in rows {
            let state = match bucket(t) {
                _ if finished(t) => 3,
                "open" => 0,
                "blocked" => 2,
                _ => 1,
            };
            mix.states[state] += 1;
            if state != 3 {
                if let Some(count) = mix.priorities.get_mut(num(t, "priority") as usize) {
                    *count += 1;
                }
            }
        }
        mix
    }
}

fn progress(ui: &mut egui::Ui, d: &Derived) {
    let total: usize = d.mix.states.iter().sum();
    if total == 0 {
        w::muted(ui, "No tasks in this view yet.");
        return;
    }
    let done = d.mix.states[3];
    let remaining = total - done;
    let slices = [
        ("Open", "open"), ("Active", "in_progress"), ("Blocked", "blocked"), ("Finished", "shipped"),
    ];
    let slices: Vec<_> = slices.iter().zip(d.mix.states).map(|(&(label, status), count)| {
        viz::Slice { label, count, colour: status_colour(status) }
    }).collect();
    viz::row(ui, ui.id().with("progress"), &mut [
        &mut |ui, h| viz::card(ui, "Task progress", &format!("{done} of {total} finished"), h, |ui| {
            viz::donut(ui, &slices, &format!("{:.0}%", 100.0 * done as f64 / total as f64), "finished");
        }),
        &mut |ui, h| viz::card(ui, "Remaining by priority", &remaining.to_string(), h, |ui| {
            for (i, (_, label)) in super::projects::PRIORITIES.iter().enumerate() {
                let count = d.mix.priorities[i];
                let ink = match i {
                    0 => colour::DANGER(),
                    1 => colour::WARN(),
                    _ => status_colour("in_progress"),
                };
                viz::bar_row(ui, label, count as f32 / remaining.max(1) as f32, ink, &count.to_string(), 84.0);
            }
        }),
    ]);
    ui.add_space(space::MD);
    let weeks = &d.completed.weeks;
    let delta = weeks[WEEKS - 1] as i64 - weeks[WEEKS - 2] as i64;
    viz::card(ui, "Weekly completions", "Last 8 weeks", 0.0, |ui| {
        viz::headline(ui, &d.completed.total.to_string(), &format!("last 7 days  ·  {delta:+} vs previous 7 days"));
        let today = Local::now().date_naive();
        let dates: [String; WEEKS] = std::array::from_fn(|i| {
            (today - chrono::Duration::days(((WEEKS - 1 - i) * WEEK) as i64)).format("%d %b").to_string()
        });
        let labels = dates.each_ref().map(String::as_str);
        viz::columns(ui, &weeks.map(|n| n as f32), &labels, status_colour("shipped"));
        w::caption(ui, "Each date marks the end of a seven-day period.");
    });
}

/// The small agent mark beside an owner whose task is with one of their
/// agents, the agent's name on hover.
pub(super) fn agent_marker(ui: &mut egui::Ui, t: &Value) {
    let Some(name) = t.get("delegate").and_then(|d| d.get("name")).and_then(Value::as_str) else {
        return;
    };
    w::agent_mark(ui, size::AVATAR_SM - space::XS).on_hover_text(format!("With {name}"));
}

/// What a live delegate is doing, in the status column's own words and tone
/// — the same three buckets the task page's header pill reads into, so a
/// list row and the task it opens never disagree. The state itself is never
/// hidden from a teammate; `mine` only decides whether "you" or the owner's
/// name is who it is waiting on, the way `agent_session::now_line` already
/// splits it for the session's own line.
pub(super) fn live_state(t: &Value, mine: bool) -> Option<(String, c::Tone)> {
    let done = t.get("doneAt").is_some_and(|v| !v.is_null()) || str_at(t, "status") == Some("dropped");
    t.get("delegate").filter(|d| d.is_object() && !done).and_then(|d| agent_status(d, mine))
}

pub(super) fn agent_status(d: &Value, mine: bool) -> Option<(String, c::Tone)> {
    let state = d.get("state").and_then(Value::as_str)?;
    Some(match state {
        "working" | "acknowledged" => ("Agent working".to_owned(), c::Tone::Info),
        "plan_review" | "needs_input" | "in_review" => {
            let who = if mine {
                "you".to_owned()
            } else {
                str_at(d, "ownerName")
                    .and_then(|n| n.split_whitespace().next())
                    .unwrap_or("the owner")
                    .to_owned()
            };
            (format!("Waiting on {who}"), c::Tone::Ask)
        }
        "done" => ("Agent done".to_owned(), c::Tone::Quiet),
        other => (super::agents::state_words(other).to_owned(), c::Tone::Neutral),
    })
}

/// The first unresolved blocker, as "Cart totals API (Anmol)". Falls back to
/// an honest count when the blocker is not in this payload.
fn blocker(t: &Value, by_id: &HashMap<&str, &Value>) -> String {
    let named = t
        .get("blockedBy")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|id| by_id.get(id).copied())
        .find(|b| !BLOCKER_RESOLVED.contains(&str_at(b, "status").unwrap_or_default()));
    let Some(b) = named else {
        return plural(outstanding(t) as usize, "other task");
    };
    let title = str_at(b, "title").unwrap_or_default();
    match str_at(b, "assigneeName") {
        Some(name) => format!("{title} ({})", first_name(name)),
        None => title.to_owned(),
    }
}

// -------------------------------------------------------------------- pieces

/// The state a row is filed under. Unfinished blockers beat the status field:
/// a task marked `in_progress` that is waiting on someone else is not in
/// progress, and filing it as though it were hides the thing to go and unblock.
fn bucket(t: &Value) -> &'static str {
    // Dropped beats blocked: nobody is waiting to unblock abandoned work.
    if str_at(t, "status") == Some("dropped") {
        return "dropped";
    }
    if outstanding(t) > 0 {
        return "blocked";
    }
    let status = str_at(t, "status").unwrap_or("open");
    STATUSES.iter().copied().find(|s| *s == status).unwrap_or("open")
}

fn done_days(t: &Value) -> Option<i64> {
    str_at(t, "doneAt")
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|when| (Local::now().date_naive() - when.with_timezone(&Local).date_naive()).num_days())
}

fn outstanding(t: &Value) -> i64 {
    (num(t, "blockersTotal") - num(t, "blockersDone")).max(0)
}

/// Whether the task is over. The server stamps `doneAt` at the terminal state
/// of whichever track the assignee's department puts it on, so this is the one
/// test that is right for both — `completed` is the end for design and the
/// middle for engineering, and the status alone cannot tell you which.
fn finished(t: &Value) -> bool {
    t.get("doneAt").is_some_and(|v| !v.is_null())
}


fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

/// "2d", "4h". A table column has room for two characters, and the exact
/// minute is never the thing being decided.
fn age(raw: &str) -> String {
    let Ok(then) = DateTime::parse_from_rfc3339(raw) else {
        return String::new();
    };
    let seconds = (Utc::now() - then.with_timezone(&Utc)).num_seconds().max(0);
    match seconds {
        s if s < 3600 => format!("{}m", (s / 60).max(1)),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

/// Whole days since an RFC 3339 stamp; zero when it does not parse, so a
/// missing stamp never reads as stale.
fn days_since(raw: &str) -> i64 {
    DateTime::parse_from_rfc3339(raw)
        .map(|then| (Utc::now() - then.with_timezone(&Utc)).num_days().max(0))
        .unwrap_or(0)
}

pub(super) fn me_str(app: &App, key: &str) -> String {
    app.net
        .as_ref()
        .and_then(|n| n.data("__me"))
        .and_then(|m| m.get(key))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn list<'a>(value: &'a Value, key: &str) -> Vec<&'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub(super) fn handled(net: &mut Net, task: &str, kind: Option<&str>) {
    net.edit(HOME, |home| {
        for list in ["needsAttention", "triage"] {
            if let Some(items) = home.get_mut(list).and_then(Value::as_array_mut) {
                items.retain(|i| {
                    let about = str_at(i, "taskId") == Some(task);
                    !(about && kind.is_none_or(|k| str_at(i, "kind").unwrap_or("triage") == k))
                });
            }
        }
    });
}

fn num(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn progress_scopes_work_and_counts_only_live_tasks() {
        let today = Local::now();
        let tasks = Arc::new(json!([
            {"assigneePersonId":"me","priority":4,"status":"open"},
            {"assigneePersonId":"me","priority":1,"status":"blocked"},
            {"assigneePersonId":"me","status":"completed","doneAt":today},
            {"assigneePersonId":"them","status":"shipped","doneAt":today - chrono::Duration::days(9)},
            {"status":"in_progress","priority":0},
            {"assigneePersonId":"me","status":"dropped"},
            {"assigneePersonId":"me","status":"triage"}
        ]));
        let team = derive(None, Some(tasks.clone()), None);
        assert_eq!(team.mix.states, [1, 1, 1, 2]);
        assert_eq!(team.completed.weeks, [0, 0, 0, 0, 0, 0, 1, 1]);
        let mine = derive(None, Some(tasks), Some("me"));
        assert_eq!(mine.mix.states, [1, 0, 1, 1]);
        assert_eq!(mine.mix.priorities, [0, 1, 0, 0, 1]);
        assert_eq!(mine.completed.weeks, [0, 0, 0, 0, 0, 0, 0, 1]);
    }
}
