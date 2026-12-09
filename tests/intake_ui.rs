//! Intake agents: filings in the Inbox, Accept / Dismiss from its detail pane
//! (A/D, in-place reason, the More menu), the task page's Source card and
//! category, the connect flow's intake role, the agent card's intake stats,
//! and My work and Team leaving filings to the Inbox — from fixture JSON in
//! the shapes of
//! docs/superpowers/plans/2026-09-25-intake-agents.md.
//!
//! `renders` draws each surface at 1440 and 820 into
//! docs/design-mocks/render/intake/:
//!   cargo test --features app --test intake_ui -- --ignored --nocapture
//! and the Inbox and the task page's decision into
//! docs/design-mocks/render/triage/.
#![cfg(feature = "app")]

use std::cell::RefCell;

use acp_server::desktop::design::theme;
use acp_server::desktop::net::Net;
use acp_server::desktop::{views, App, Tab};
use chrono::Utc;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};

const ME: &str = "aaaaaaaa-0000-0000-0000-000000000001";
const PRIYA: &str = "aaaaaaaa-0000-0000-0000-000000000002";
const SLACK_AGENT: &str = "99999999-0000-0000-0000-000000000007";
const INTAKE_PROJECT: &str = "11111111-0000-0000-0000-000000000009";
const CHECKOUT: &str = "11111111-0000-0000-0000-000000000002";
const BUG: &str = "33333333-0000-0000-0000-000000000001";
const DM: &str = "33333333-0000-0000-0000-000000000002";
const IDEA: &str = "33333333-0000-0000-0000-000000000003";

const BUG_TITLE: &str = "Checkout fails for saved cards";
const DM_TITLE: &str = "Export cohort roster as CSV";
const IDEA_TITLE: &str = "Show cohort start dates on the invoice";
const BUG_TEXT: &str = "Checkout is failing for anyone paying with a saved card \u{2014} it spins and then says \u{201c}payment method invalid\u{201d}. New cards work. Started this morning.";
const DM_TEXT: &str =
    "Hey, could we get a CSV export of the roster? I copy it by hand every Monday.";

fn ago(minutes: i64) -> String {
    (Utc::now() - chrono::Duration::minutes(minutes)).to_rfc3339()
}

fn me(person: &str) -> Value {
    let (name, email) = if person == ME {
        ("Anmol Srivastava", "anmol@airtribe.live")
    } else {
        ("Priya Nair", "priya@airtribe.live")
    };
    json!({"personId": person, "email": email, "name": name, "role": "member", "scopes": ["read", "write"]})
}

fn source(private: bool, reader_is_owner: bool) -> Value {
    if private {
        let (text, author) = if reader_is_owner {
            (json!(DM_TEXT), json!("Rahul Mehta"))
        } else {
            (Value::Null, Value::Null)
        };
        return json!({"kind": "slack", "url": "https://airtribe.slack.com/archives/D04AB12CD/p1727251200", "channel": "D04AB12CD",
            "private": true, "author": author, "text": text, "receivedAt": ago(95), "agentName": "Slack Agent",
            "reason": "a feature ask sent to you directly", "confidence": 0.71});
    }
    json!({"kind": "slack", "url": "https://airtribe.slack.com/archives/C04AB12CD/p1727258000", "channel": "C04AB12CD",
        "channelName": "issues-and-feedback", "author": "Priya", "text": BUG_TEXT, "receivedAt": ago(12),
        "agentName": "Slack Agent", "reason": "looks like a bug: checkout fails for saved cards", "confidence": 0.86})
}

fn triage_task(id: &str, title: &str, category: &str, src: Value, minutes: i64) -> Value {
    json!({
        "id": id, "title": title, "status": "triage", "category": category, "discipline": "backend", "priority": 2,
        "body": "Filed from Slack by Slack Agent.", "projectId": null, "projectName": null,
        "labels": [{"id": "l-slack", "name": "Slack", "colour": "purple"}],
        "assigneePersonId": ME, "assigneeName": "Anmol Srivastava", "assigneeEmail": "anmol@airtribe.live",
        "createdAt": ago(minutes), "updatedAt": ago(minutes), "doneAt": null, "delegate": null, "source": src,
        "canArchive": true, "canDelete": true,
    })
}

fn triage() -> Vec<Value> {
    vec![
        triage_task(BUG, BUG_TITLE, "bug", source(false, true), 12),
        triage_task(
            IDEA,
            IDEA_TITLE,
            "feedback",
            json!({"kind": "slack", "url": "https://airtribe.slack.com/archives/C05/p1", "channel": "C05XY34EF",
                   "channelName": "sales-floor", "author": "Karan", "text": "Learners keep asking which cohort an invoice is for.",
                   "receivedAt": ago(48), "agentName": "Slack Agent", "reason": "feedback on invoices", "confidence": 0.64}),
            48,
        ),
        triage_task(DM, DM_TITLE, "feature", source(true, true), 95),
    ]
}

fn mine(with_triage: bool) -> Value {
    let mut rows = if with_triage { triage() } else { vec![] };
    rows.push(json!({"id": "t1", "title": "Rate leads by role bucket", "status": "in_progress", "priority": 1,
        "body": "Expose the bucket on the lead payload.", "projectId": "p1", "projectName": "Lead Rating",
        "assigneePersonId": ME, "createdAt": ago(4000), "updatedAt": ago(10), "doneAt": null}));
    rows.push(
        json!({"id": "t2", "title": "Payment sheet sync retries", "status": "open", "priority": 2,
        "body": "Retry the sheet write on 429.", "projectId": "p2", "projectName": "Sales tooling",
        "assigneePersonId": ME, "createdAt": ago(6000), "updatedAt": ago(300), "doneAt": null}),
    );
    Value::Array(rows)
}

fn agents(intake: bool) -> Value {
    json!([
        {"id": SLACK_AGENT, "handle": "slack-agent", "name": "Slack Agent", "runtime": "other", "status": "connected",
         "lastSeenAt": ago(2), "createdAt": ago(9000), "activeTasks": 0, "currentTask": null,
         "canIntake": intake, "intakeProjectId": if intake { json!(INTAKE_PROJECT) } else { Value::Null },
         "intakeProjectName": "Slack \u{2014} Anmol",
         "intakeStats": {"triage": 3, "accepted": 12, "dismissed": 4},
         "activity": [0, 3, 5, 2, 4, 6, 1, 0, 2, 7, 3, 4, 5, 3]},
        {"id": "99999999-0000-0000-0000-000000000001", "handle": "hermes", "name": "Hermes (Anmol's Mac)", "runtime": "hermes",
         "status": "connected", "lastSeenAt": ago(400), "createdAt": ago(9100), "activeTasks": 0, "currentTask": null,
         "canIntake": false, "setup": {"skill": "1.4.0", "mcp": true, "watcher": true}},
    ])
}

fn projects() -> Value {
    json!([
        {"id": INTAKE_PROJECT, "name": "Slack \u{2014} Anmol", "status": "active"},
        {"id": CHECKOUT, "name": "Checkout redesign", "status": "active"},
        {"id": "p1", "name": "Lead Rating", "status": "active"},
        {"id": "p9", "name": "Old launch", "status": "done", "archivedAt": ago(9000)},
    ])
}

type Fixtures = Vec<(&'static str, Value)>;

fn base(viewer: Value) -> Fixtures {
    vec![
        ("__me", viewer),
        (
            "sidebar:counts",
            json!({"myOpen": 2, "activeProjects": 3, "triage": 3}),
        ),
        ("__tracks", json!({})),
        ("board:people", json!([])),
        ("board:projects", projects()),
    ]
}

fn task_page_fixtures(id: &str, owner: bool) -> Fixtures {
    let mut f = base(me(if owner { ME } else { PRIYA }));
    f.push(("agents:mine", if owner { agents(true) } else { json!([]) }));
    let mut t = match id {
        DM => triage_task(DM, DM_TITLE, "feature", source(true, owner), 95),
        _ => triage_task(BUG, BUG_TITLE, "bug", source(false, owner), 12),
    };
    t["body"] = json!(if id == DM {
        "A CSV of the cohort roster from the roster page, so nobody copies it by hand each week."
    } else {
        "Saved-card payments fail at the confirm step with \u{201c}payment method invalid\u{201d}; new cards go through."
    });
    f.push(("task:one", t));
    f.push(("task:notes", json!([])));
    f.push(("task:artifacts", json!([])));
    f
}

fn home_fixtures() -> Fixtures {
    let mut f = base(me(ME));
    f.push(("agents:mine", agents(true)));
    f.push(("agents:active", json!([])));
    f.push(("home", json!({"myTasks": [], "waitingOnMe": [], "team": [],
        "needsAttention": [
            {"kind": "triage", "taskId": BUG, "title": BUG_TITLE, "agentName": "Slack Agent", "body": "bug"},
            {"kind": "triage", "taskId": IDEA, "title": "Show cohort start dates on the invoice", "agentName": "Slack Agent", "body": "feedback"},
            {"kind": "triage", "taskId": DM, "title": DM_TITLE, "agentName": "Slack Agent", "body": "feature"},
        ],
        "projects": [{"id": INTAKE_PROJECT, "name": "Slack \u{2014} Anmol", "status": "active", "done": 0, "total": 3}]})));
    let mut tasks = triage();
    tasks.push(json!({"id": "t1", "title": "Rate leads by role bucket", "status": "in_progress", "discipline": "backend",
        "priority": 1, "projectId": "p1", "projectName": "Lead Rating", "assigneeName": "Anmol Srivastava",
        "createdAt": ago(4000), "updatedAt": ago(10), "doneAt": null, "delegate": null}));
    f.push(("home:tasks", Value::Array(tasks)));
    f
}

struct Page<'a> {
    harness: Harness<'a>,
    app: &'a RefCell<Option<App>>,
}

impl Page<'_> {
    fn seed(&self, key: &str, value: Value) {
        self.app
            .borrow_mut()
            .as_mut()
            .unwrap()
            .net
            .as_mut()
            .unwrap()
            .seed(key, value);
    }
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.harness.step();
        }
    }
    fn has(&self, label: &str) -> bool {
        self.harness.query_all_by_label(label).next().is_some()
    }
    fn shows(&mut self, label: &str) -> bool {
        for _ in 0..100 {
            if self.has(label) {
                return true;
            }
            self.harness.step();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }
    fn has_part(&self, label: &str) -> bool {
        self.harness
            .query_all_by_label_contains(label)
            .next()
            .is_some()
    }
    fn button(&mut self, label: &str) {
        self.harness
            .get_all_by(|n| {
                n.role() == egui::accesskit::Role::Button && n.label().as_deref() == Some(label)
            })
            .next()
            .unwrap_or_else(|| panic!("no button {label}"))
            .click();
        self.steps(3);
    }
    fn open(&self) -> (Option<String>, Option<String>) {
        let app = self.app.borrow();
        let a = app.as_ref().unwrap();
        (a.project.clone(), a.task.clone())
    }
}

fn silent_server() -> &'static str {
    static URL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    URL.get_or_init(|| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let held: Vec<_> = listener.incoming().collect();
            drop(held);
        });
        url
    })
}

fn page<'a>(
    app: &'a RefCell<Option<App>>,
    fixtures: &'a Fixtures,
    tab: Tab,
    task: Option<&'a str>,
    size: (f32, f32),
    gpu: bool,
) -> Page<'a> {
    let builder = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_pixels_per_point(2.0);
    let builder = if gpu { builder.wgpu() } else { builder };
    let mut harness = builder.build_ui(move |ui| {
        let mut slot = app.borrow_mut();
        if slot.is_none() {
            theme::install(ui.ctx());
            ui.ctx()
                .all_styles_mut(|s| s.animation_time = egui::Style::default().animation_time);
            ui.ctx().set_zoom_factor(1.15);
            *slot = Some(App {
                net: Some(Net::spawn(
                    silent_server().into(),
                    "test".into(),
                    ui.ctx().clone(),
                )),
                tab,
                project: None,
                task: task.map(str::to_owned),
                scopes: Vec::new(),
                login: views::login::State::default(),
                board: views::board::State::default(),
                palette: views::palette::State::default(),
                settings: views::settings::State::default(),
            });
            return;
        }
        let a = slot.as_mut().unwrap();
        for (k, v) in fixtures {
            a.net.as_mut().unwrap().seed(k, v.clone());
        }
        a.frame(ui);
    });
    for _ in 0..6 {
        harness.step();
    }
    Page { harness, app }
}

// ------------------------------------------------------------------ behaviour

fn tab(p: &Page<'_>) -> Tab {
    p.app.borrow().as_ref().unwrap().tab
}

/// The row itself, a button named by its title.
fn row_node<'a>(p: &'a Page<'_>, title: &'a str) -> egui_kittest::Node<'a> {
    p.harness
        .get_all_by(|n| {
            n.role() == egui::accesskit::Role::Button && n.label().as_deref() == Some(title)
        })
        .next()
        .unwrap_or_else(|| panic!("no row {title}"))
}

fn filing(id: &str, title: &str, src: Value, minutes: i64) -> Value {
    json!({"id": id, "taskId": id, "title": title, "kind": "filing", "status": "triage", "unread": true,
        "at": ago(minutes), "source": src})
}

fn inbox(with_filings: bool) -> Value {
    let items: Vec<Value> = if with_filings {
        vec![
            filing(BUG, BUG_TITLE, source(false, true), 12),
            filing(
                IDEA,
                IDEA_TITLE,
                json!({"kind": "slack", "channelName": "sales-floor", "author": "Karan", "agentName": "Slack Agent"}),
                48,
            ),
            filing(DM, DM_TITLE, source(true, true), 95),
        ]
    } else {
        vec![]
    };
    let n = items.len();
    json!({"items": items, "counts": {"inbox": n, "waiting": n, "snoozed": 0, "settled": 0}})
}

fn inbox_fixtures(with_filings: bool) -> Fixtures {
    let mut f = task_page_fixtures(BUG, true);
    f.push(("mytasks:mine", mine(with_filings)));
    f.push(("inbox:inbox", inbox(with_filings)));
    f
}

fn reason_field(p: &Page<'_>) -> bool {
    p.harness
        .query_all_by(|n| n.placeholder().is_some_and(|h| h.starts_with("Already fixed")))
        .next()
        .is_some()
}

#[test]
fn the_inbox_lists_filings_with_where_they_came_from() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (1440.0, 1100.0), false);
    assert!(p.has(BUG_TITLE) && p.has(IDEA_TITLE) && p.has(DM_TITLE));
    assert!(p.has("Accept") && p.has("Dismiss"), "the first filing is open beside the list");
    row_node(&p, DM_TITLE).click();
    p.steps(3);
    assert_eq!(p.open().1, None, "a click selects, it does not leave the Inbox");
    p.harness.key_press(egui::Key::K);
    p.steps(2);
    p.harness.key_press(egui::Key::Enter);
    p.steps(2);
    assert_eq!(p.open().1.as_deref(), Some(IDEA), "K moves up, Enter opens the page");
}

#[test]
fn my_work_leaves_filings_to_the_inbox() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let p = page(&app, &f, Tab::MyTasks, None, (1440.0, 1100.0), false);
    assert!(!p.has(BUG_TITLE) && !p.has_part("to triage"));
    assert!(p.has("Rate leads by role bucket"));
    assert!(p.has("Payment sheet sync retries"));
}

#[test]
fn the_inbox_opens_from_the_palette() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Home, None, (1440.0, 1100.0), false);
    p.harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    p.steps(2);
    p.harness.event(egui::Event::Text("Inbox".into()));
    p.steps(2);
    p.harness.key_press(egui::Key::Enter);
    p.steps(3);
    assert!(tab(&p) == Tab::Inbox);
}

#[test]
fn a_and_d_decide_the_selected_filing() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (1440.0, 1100.0), false);
    p.harness.key_press(egui::Key::D);
    p.steps(3);
    assert!(reason_field(&p) && p.has("Keep"), "dismiss asks in place");
    assert!(!p.has(&format!("Dismiss \u{201c}{BUG_TITLE}\u{201d}?")), "not in a dialog");
    p.harness.key_press(egui::Key::A);
    p.steps(2);
    assert!(reason_field(&p), "typing a reason with an A in it is typing, not a decision");
    p.harness.key_press(egui::Key::Escape);
    p.steps(3);
    assert!(!reason_field(&p), "Escape keeps it");

    p.harness.key_press(egui::Key::A);
    p.steps(2);
    p.seed("tasks:action", json!({"id": BUG, "status": "open"}));
    assert!(p.shows("Accepted \u{2014} it is an open task now."));
}

#[test]
fn a_decision_leaves_the_inbox_at_once() {
    let once: Fixtures = Vec::new();
    let app = RefCell::new(None);
    let mut p = page(&app, &once, Tab::Inbox, None, (1440.0, 1100.0), false);
    for _ in 0..2 {
        for (k, v) in inbox_fixtures(true) {
            p.seed(k, v);
        }
        p.steps(4);
    }
    p.harness.key_press(egui::Key::A);
    p.steps(2);
    assert!(!p.has(BUG_TITLE), "gone before the server answers");
    assert!(p.has(DM_TITLE) && p.has(IDEA_TITLE));
    p.seed("tasks:action", json!({"id": BUG, "status": "open"}));
    assert!(p.shows("Accepted \u{2014} it is an open task now."));
    assert!(p.has(DM_TITLE) && p.has(IDEA_TITLE), "the rest stay while it lands");
}

#[test]
fn dismiss_takes_an_optional_reason_in_place() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (1440.0, 1100.0), false);
    p.button("Dismiss");
    p.harness
        .get_by(|n| n.placeholder().is_some_and(|h| h.starts_with("Already fixed")))
        .type_text("Fixed in #4821");
    p.steps(1);
    p.harness.key_press(egui::Key::Enter);
    p.steps(2);
    p.seed("tasks:action", json!({"id": BUG, "status": "dropped"}));
    assert!(p.shows("Dismissed."));
}

#[test]
fn accept_into_is_in_the_more_menu() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (1440.0, 1100.0), false);
    p.button("More actions");
    p.harness.get_by_label("Accept into").hover();
    p.steps(3);
    assert!(p.has("Checkout redesign"));
    assert!(!p.has("Old launch"), "archived projects are not offered");
    p.button("Checkout redesign");
    p.seed("tasks:action", json!({"id": BUG, "status": "open", "projectId": CHECKOUT}));
    assert!(p.shows("Accepted into Checkout redesign."));
}

#[test]
fn settle_is_only_offered_once_nothing_waits_on_a_decision() {
    let mut f = task_page_fixtures(BUG, true);
    let mut waiting = filing(BUG, BUG_TITLE, source(false, true), 12);
    waiting["pending"] = json!(true);
    let assigned = json!({"id": IDEA, "taskId": IDEA, "title": IDEA_TITLE, "kind": "assigned",
        "status": "open", "unread": true, "at": ago(30), "actor": "Anmol"});
    f.push(("mytasks:mine", mine(false)));
    f.push((
        "inbox:inbox",
        json!({"items": [waiting, assigned], "counts": {"inbox": 2, "waiting": 2, "snoozed": 0, "settled": 0}}),
    ));
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (1440.0, 1100.0), false);

    assert!(!p.has("Settle"), "an undecided filing has no Settle");
    assert!(p.has("Accept") && p.has("Snooze"));
    p.harness.key_press(egui::Key::E);
    p.steps(3);
    assert!(!p.has("Settled."), "E does not settle while a decision waits");
    assert!(p.has("This one waits on you, so it stays until you act on it. S snoozes it."), "and says why");

    p.harness.key_press(egui::Key::J);
    p.steps(3);
    assert!(p.has("Settle"), "a row that only informs can be settled");
    p.harness.key_press(egui::Key::E);
    assert!(p.shows("Settled."));
}

#[test]
fn mark_all_read_clears_every_unread_row_at_once() {
    let once: Fixtures = Vec::new();
    let app = RefCell::new(None);
    let mut p = page(&app, &once, Tab::Inbox, None, (600.0, 900.0), false);
    let row = |id: &str, title: &str| {
        json!({"id": id, "taskId": id, "title": title, "kind": "assigned", "status": "open",
            "unread": true, "at": ago(30), "actor": "Anmol"})
    };
    let mut f = task_page_fixtures(BUG, true);
    f.push(("mytasks:mine", mine(false)));
    f.push((
        "inbox:inbox",
        json!({"items": [row(BUG, BUG_TITLE), row(IDEA, IDEA_TITLE)],
            "counts": {"inbox": 2, "waiting": 2, "snoozed": 0, "settled": 0}}),
    ));
    for _ in 0..2 {
        for (k, v) in &f {
            p.seed(k, v.clone());
        }
        p.steps(4);
    }
    p.button("Mark all read");
    assert!(!p.has("Mark all read"), "nothing unread is left");
    assert!(p.has(BUG_TITLE) && p.has(IDEA_TITLE), "read rows stay until settled");
}

#[test]
fn an_empty_inbox_says_what_lands_there() {
    let f = inbox_fixtures(false);
    let app = RefCell::new(None);
    let p = page(&app, &f, Tab::Inbox, None, (1440.0, 1100.0), false);
    assert!(p.has("Nothing waits on you."));
    assert!(p.has_part("Filings, agent questions, plans"));
}

#[test]
fn source_card_quotes_the_message_for_the_owner() {
    let f = task_page_fixtures(BUG, true);
    let app = RefCell::new(None);
    let p = page(&app, &f, Tab::MyTasks, Some(BUG), (1440.0, 1400.0), false);
    assert!(p.has("Source"));
    assert!(p.has(BUG_TEXT));
    assert!(p.has("Open in Slack"));
    assert!(p.has_part("Filed by Slack Agent \u{2014} looks like a bug: checkout fails for saved cards \u{00B7} 0.86"));
    assert!(p.has("Category: Bug"), "the owner can recategorise");
    assert!(p.has("Accept") && p.has("Dismiss"));
    assert!(!p.has("Accept into a project"), "no caret beside Accept");
    assert!(p.has("Triage"), "the rail's status");
}

#[test]
fn a_teammate_sees_a_dm_source_without_its_words() {
    let f = task_page_fixtures(DM, false);
    let app = RefCell::new(None);
    let p = page(&app, &f, Tab::MyTasks, Some(DM), (1440.0, 1400.0), false);
    assert!(p.has("Source"));
    assert!(!p.has(DM_TEXT));
    assert!(!p.has_part("Rahul"));
    assert!(p.has("From a direct message \u{2014} only Anmol can read it."));
    assert!(!p.has("Open in Slack"));
    assert!(!p.has("Accept") && !p.has("Dismiss"));
    assert!(p.has_part("waiting on Anmol to accept or dismiss it"));
    drop(p);

    let f = task_page_fixtures(DM, true);
    let app = RefCell::new(None);
    let p = page(&app, &f, Tab::MyTasks, Some(DM), (1440.0, 1400.0), false);
    assert!(p.has(DM_TEXT), "the owner reads their own DM");
    assert!(
        p.has("Rahul Mehta") && p.has_part("Direct message \u{00B7} "),
        "who, then where"
    );
}

#[test]
fn category_is_picked_from_its_chip() {
    let f = task_page_fixtures(BUG, true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::MyTasks, Some(BUG), (1440.0, 1400.0), false);
    p.harness.get_by_label("Category: Bug").click();
    p.steps(3);
    assert!(p.has("Question"));
    p.harness.get_by_label("Feature").click();
    p.steps(2);
    p.seed("task:details", json!({"id": BUG, "category": "feature"}));
    p.steps(3);
    assert!(p.has("Saved."));
}

#[test]
fn accept_from_the_task_page() {
    let f = task_page_fixtures(BUG, true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::MyTasks, Some(BUG), (1440.0, 1400.0), false);
    let accepts = p
        .harness
        .get_all_by(|n| {
            n.role() == egui::accesskit::Role::Button && n.label().as_deref() == Some("Accept")
        })
        .count();
    assert_eq!(accepts, 1, "one Accept");
    // Accept into another project is in the page's ⋯ menu.
    p.button("More actions");
    assert!(p.has("Accept into"));
    p.harness.key_press(egui::Key::Escape);
    p.steps(2);
    p.button("Accept");
    p.seed("tasks:action", json!({"id": BUG, "status": "open"}));
    assert!(p.shows("Accepted \u{2014} it is an open task now."));
}

#[test]
fn dismiss_from_the_task_page_asks_in_place_first() {
    let f = task_page_fixtures(BUG, true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, Some(BUG), (820.0, 1400.0), false);
    let dismiss = |p: &Page<'_>| p.harness.get_by_role_and_label(egui::accesskit::Role::Button, "Dismiss").rect();
    let trigger = dismiss(&p);
    p.button("Dismiss");
    p.steps(6);
    assert!(reason_field(&p) && p.has("Keep"), "one click asks for the reason");
    assert!(!p.has("Dismissed."), "and dismisses nothing yet");
    assert!(dismiss(&p).contains(trigger.center()), "the confirm sits under the pointer that asked for it");
}

#[test]
fn leaving_a_half_asked_dismiss_keeps_the_inbox_keys_working() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (820.0, 1400.0), false);
    row_node(&p, BUG_TITLE).click();
    p.steps(4);
    p.button("Dismiss");
    p.steps(4);
    assert!(p.has("Keep"));
    p.button("Inbox");
    p.steps(4);
    assert_eq!(p.open().1, None, "back on the list");
    p.harness.key_press(egui::Key::Enter);
    p.steps(3);
    assert_eq!(p.open().1.as_deref(), Some(BUG), "Enter still opens the selected row");
}

#[test]
fn going_back_to_the_inbox_keeps_the_row_you_opened() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (820.0, 1400.0), false);
    row_node(&p, DM_TITLE).click();
    p.steps(4);
    assert_eq!(p.open().1.as_deref(), Some(DM));
    p.button("Inbox");
    p.steps(4);
    p.harness.key_press(egui::Key::Enter);
    p.steps(3);
    assert_eq!(p.open().1.as_deref(), Some(DM), "J and K pick up from the row you came back from");
}

#[test]
fn a_narrow_inbox_still_settles_and_snoozes_the_selected_row() {
    let f = inbox_fixtures(true);
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (820.0, 1400.0), false);
    assert!(p.has("Settle") && p.has("Snooze"), "the list bar acts on the selected row");
    assert!(!p.has("Pick a day"));
    p.harness.key_press(egui::Key::S);
    p.steps(3);
    assert!(p.has("Pick a day"), "S opens the snooze menu, as the hint says");
}

#[test]
fn connect_offers_intake_as_a_role() {
    let f = base(me(ME));
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Agents, None, (1440.0, 1300.0), false);
    p.seed("agents:mine", agents(true));
    p.steps(2);
    p.button("Connect an agent");
    let label = "Creates tasks for me";
    let toggled = |p: &Page<'_>| p.harness.get_by_label(label).accesskit_node().toggled();
    assert_eq!(
        toggled(&p),
        Some(egui::accesskit::Toggled::False),
        "off unless asked for"
    );
    p.harness.get_by_label(label).click();
    p.steps(2);
    assert_eq!(toggled(&p), Some(egui::accesskit::Toggled::True));
}

#[test]
fn an_intake_agent_card_shows_what_it_filed() {
    let f = base(me(ME));
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Agents, None, (1440.0, 1300.0), false);
    p.seed("agents:mine", agents(true));
    p.steps(3);
    assert!(p.has("Files tasks"));
    assert!(p.has("in triage") && p.has("accepted") && p.has("dismissed"));
    assert!(p.has("12") && p.has("4"));
    // Its filings are standalone and labelled, not a project to open.
    assert!(p.has("Files into your Inbox, each task labelled Slack."));
}

#[test]
fn team_leaves_filings_to_the_inbox() {
    let f = home_fixtures();
    let app = RefCell::new(None);
    let p = page(&app, &f, Tab::Home, None, (1440.0, 1300.0), false);
    assert!(p.has("Team"));
    assert!(!p.has_part("accept or dismiss"), "no filings in Needs attention");
    assert!(!p.has(BUG_TITLE));
}

// -------------------------------------------------------------------- renders

const WIDTHS: [(f32, &str); 2] = [(1440.0, "1440"), (820.0, "820")];
const DIR: &str = "docs/design-mocks/render/intake";

const TRIAGE_DIR: &str = "docs/design-mocks/render/triage";

fn save(p: &mut Page<'_>, name: &str, label: &str) {
    save_in(p, DIR, name, label);
}

fn save_in(p: &mut Page<'_>, dir: &str, name: &str, label: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let path = format!("{dir}/{name}-{label}.png");
    p.harness
        .render()
        .expect("render")
        .save(&path)
        .expect("write png");
    eprintln!("wrote {path}");
}

#[test]
#[ignore = "writes PNGs: cargo test --features app --test intake_ui -- --ignored"]
fn renders() {
    for (width, label) in WIDTHS {
        let f = base(me(ME));
        let app = RefCell::new(None);
        let mut p = page(&app, &f, Tab::Agents, None, (width, 1100.0), true);
        p.seed("agents:mine", agents(true));
        p.steps(4);
        save(&mut p, "agent-card", label);
        p.button("Connect an agent");
        p.harness.get_by_label("Creates tasks for me").click();
        p.steps(20);
        save(&mut p, "connect-intake", label);
        // The page's dialog state is per thread, as the one window's is.
        p.button("Cancel");
        drop(p);

        let f = inbox_fixtures(true);
        let app = RefCell::new(None);
        let mut p = page(&app, &f, Tab::Inbox, None, (width, 1000.0), true);
        save_in(&mut p, TRIAGE_DIR, "inbox", label);
        p.harness.key_press(egui::Key::D);
        p.steps(6);
        save_in(&mut p, TRIAGE_DIR, "inbox-dismiss", label);
        drop(p);

        let f = inbox_fixtures(false);
        let app = RefCell::new(None);
        let mut p = page(&app, &f, Tab::Inbox, None, (width, 1000.0), true);
        save_in(&mut p, TRIAGE_DIR, "inbox-empty", label);
        drop(p);

        let f = task_page_fixtures(BUG, true);
        let app = RefCell::new(None);
        let mut p = page(&app, &f, Tab::MyTasks, Some(BUG), (width, 1300.0), true);
        save(&mut p, "task-source-owner", label);
        save_in(&mut p, TRIAGE_DIR, "task-page-header", label);
        p.button("More actions");
        p.steps(4);
        save_in(&mut p, TRIAGE_DIR, "task-page-more", label);
        drop(p);

        let f = task_page_fixtures(DM, false);
        let app = RefCell::new(None);
        let mut p = page(&app, &f, Tab::MyTasks, Some(DM), (width, 1300.0), true);
        save(&mut p, "task-source-dm-teammate", label);
        drop(p);

        let f = task_page_fixtures(DM, true);
        let app = RefCell::new(None);
        let mut p = page(&app, &f, Tab::MyTasks, Some(DM), (width, 1300.0), true);
        save(&mut p, "task-source-dm-owner", label);
        drop(p);

        let f = home_fixtures();
        let app = RefCell::new(None);
        let mut p = page(&app, &f, Tab::Home, None, (width, 1300.0), true);
        save(&mut p, "team", label);
    }
}

#[test]
#[ignore = "width sweep of the task page: cargo test --features app --test intake_ui task_page_width_sweep -- --ignored"]
fn task_page_width_sweep() {
    let mut f = task_page_fixtures(BUG, true);
    for (k, v) in f.iter_mut() {
        if *k == "task:one" {
            v["title"] =
                json!("Add Frontend to the Mock Interview skill options for every learner track");
            v["labels"] = json!([{"id": "l1", "name": "Slack", "colour": "purple"}]);
            v["source"]["reason"] = json!("A specific additional Mock Interview skill option was requested from the owner in the issues channel, which needs a product decision before it can be built.");
            v["projectId"] = json!("p1");
            v["projectName"] = json!("Give multiselect feature for the learner skill options picker");
        }
    }
    for (k, v) in f.iter_mut() {
        if *k == "task:artifacts" {
            *v = json!([
                {"id": "r1", "kind": "commit", "url": "https://github.com/airtribe-live/mycohort-api/commit/6f54d7dd1e2a9b", "title": "", "addedBy": {"name": "Anmol Srivastava"}, "canRemove": true},
                {"id": "r2", "kind": "pr", "url": "https://github.com/airtribe-live/mycohort-api/pull/4821", "title": "Mock interview: frontend skill option", "addedBy": {"name": "Anmol Srivastava"}, "addedByAgent": "Airtribe Agent", "canRemove": false},
            ]);
        }
    }
    // A long project name: the rail's Project picker must truncate.
    let long = json!("Give multiselect feature for the learner skill options picker");
    for (_, v) in f.iter_mut() {
        if let Some(rows) = v.as_array_mut() {
            for r in rows.iter_mut().filter(|r| r["id"] == "p1" && r.get("name").is_some()) {
                r["name"] = long.clone();
            }
        }
    }
    for w in [880.0, 960.0, 1040.0, 1120.0, 1200.0, 1400.0] {
        let app = RefCell::new(None);
        let mut p = page(&app, &f, Tab::Home, Some(BUG), (w, 900.0), true);
        let path = format!("/tmp/sweep-{}.png", w as i32);
        p.harness
            .render()
            .expect("render")
            .save(&path)
            .expect("png");
    }
}

#[test]
fn a_failed_inbox_load_offers_retry_and_retry_fetches_again() {
    let f = base(me("anmol"));
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (1440.0, 900.0), false);
    app.borrow_mut().as_mut().unwrap().net.as_mut().unwrap().results.insert(
        "inbox:inbox".into(),
        Err("The server did not answer.".into()),
    );
    p.steps(2);
    assert!(p.has_part("Could not load your inbox. The server did not answer."));

    p.button("Retry");
    let a = app.borrow();
    let net = a.as_ref().unwrap().net.as_ref().unwrap();
    assert!(net.error("inbox:inbox").is_none(), "the failure is cleared");
    assert!(net.is_loading("inbox:inbox"), "and the inbox is asked for again");
}

#[test]
fn the_team_sits_pinned_atop_the_inbox_with_what_autopilot_did() {
    let mut f = inbox_fixtures(true);
    for (key, mut value) in home_fixtures().into_iter().filter(|(k, _)| k.starts_with("home")) {
        if key == "home" {
            value["autopilot"] = json!({"accepted": 0, "plans": 2, "answered": 0, "shipped": 1, "blocked": 0, "archived": 0});
        }
        f.push((key, value));
    }
    let app = RefCell::new(None);
    let mut p = page(&app, &f, Tab::Inbox, None, (1440.0, 1100.0), false);
    p.harness.get_by_label_contains("Autopilot handled 3 in the last day").click();
    p.steps(3);
    assert!(p.has("Autopilot, last 24 hours: 2 plans approved, 1 task shipped"));
    assert!(tab(&p) == Tab::Inbox && p.open().1.is_none(), "the summary opens beside the list");
    p.harness.key_press(egui::Key::J);
    p.steps(2);
    assert!(p.has("Accept"), "J steps down to the first filing");
}
