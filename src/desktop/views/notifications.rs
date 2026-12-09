//! Notifications: a popup when something new arrives, and the poll that
//! keeps the Inbox and the macOS notifications current.
//!
//! The server writes them (migration 20261007000027) when someone else acts
//! on your work: assigns you, moves or notes on your task, your agent asks,
//! plans or submits, or a task you were waiting on finishes. The app asks for
//! the newest fifty, plus every older unread one, every 30 seconds — an ETag'd
//! GET, so a quiet poll is a 304.

use std::cell::RefCell;

use egui_phosphor::regular as icon;
use serde_json::{json, Value};

use crate::desktop::design::{colour, status_label, widgets as w};
use crate::desktop::App;

const KEY: &str = "notifications";
const READ_KEY: &str = "notifications:read";
pub(crate) const PATH: &str = "/api/user/notifications";
/// Seconds between polls.
const EVERY: f64 = 30.0;

#[derive(Default)]
struct State {
    /// The server these belong to: a workspace switch starts over.
    server: String,
    polled_at: Option<f64>,
    /// The reply last looked at, by generation.
    seen_gen: u64,
    /// The newest id already announced; `None` until the first reply, which
    /// sets it without popping anything up.
    newest: Option<i64>,
    /// The task open last frame, so opening one marks its notifications read.
    opened: Option<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn items(app: &App) -> (Vec<Value>, i64) {
    let Some(d) = app.net.as_ref().and_then(|n| n.data(KEY)) else { return (Vec::new(), 0) };
    let items = d.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    (items, d.get("unread").and_then(Value::as_i64).unwrap_or(0))
}

fn str_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// The sentence a notification reads as, and its mark.
fn words(n: &Value) -> (String, &'static str, egui::Color32) {
    let actor = str_of(n, "actor").unwrap_or("Someone");
    let detail = str_of(n, "detail").unwrap_or_default();
    match str_of(n, "kind").unwrap_or_default() {
        "assigned" => (format!("{actor} assigned you"), icon::USER_PLUS, colour::INFO()),
        "status" => (format!("{actor} moved it to {}", status_label(detail)), icon::ARROWS_LEFT_RIGHT, colour::TEXT_MUTED()),
        "note" => (format!("{actor} left a note"), icon::CHAT_CIRCLE_TEXT, colour::TEXT_MUTED()),
        "question" => (format!("{actor} has a question"), icon::QUESTION, colour::WARN()),
        "plan" => (format!("{actor} sent a plan to review"), icon::LIST_CHECKS, colour::AGENT()),
        "submitted" => (format!("{actor} submitted it for review"), icon::ARROW_FAT_UP, colour::AGENT()),
        "unblocked" => (format!("{detail} is done \u{2014} you\u{2019}re unblocked"), icon::LOCK_OPEN, colour::OK()),
        _ => (format!("{actor} updated it"), icon::BELL_SIMPLE, colour::TEXT_MUTED()),
    }
}

/// The second line: the note or plan's words, where there are any.
fn excerpt(n: &Value) -> Option<String> {
    match str_of(n, "kind")? {
        "note" | "question" | "plan" | "submitted" => {
            let flat = str_of(n, "detail")?.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(flat).filter(|s| !s.is_empty())
        }
        _ => None,
    }
}

pub(crate) fn unseen(list: &[Value], seen: i64) -> Vec<&Value> {
    list.iter()
        .filter(|n| n.get("id").and_then(Value::as_i64).is_some_and(|id| id > seen))
        .filter(|n| n.get("unread").and_then(Value::as_bool).unwrap_or(false))
        .collect()
}

pub(crate) fn lines(n: &Value) -> (String, String) {
    let (title, _, _) = words(n);
    let task = str_of(n, "taskTitle").unwrap_or("A task");
    let detail = match excerpt(n) {
        Some(e) => format!("{task} \u{00B7} {e}"),
        None => task.to_owned(),
    };
    (title, detail)
}

fn read(d: &mut Value, ids: Option<&[i64]>) {
    let mut cleared = 0;
    for n in d.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten() {
        let picked = ids.is_none_or(|ids| n.get("id").and_then(Value::as_i64).is_some_and(|id| ids.contains(&id)));
        if picked && n.get("unread").and_then(Value::as_bool) == Some(true) {
            n["unread"] = json!(false);
            cleared += 1;
        }
    }
    if let Some(unread) = d.get("unread").and_then(Value::as_i64) {
        d["unread"] = json!(if ids.is_some() { (unread - cleared).max(0) } else { 0 });
    }
}

pub(super) fn seen_task(net: &mut crate::desktop::net::Net, task: &str) {
    let ids: Vec<i64> = net
        .data(KEY)
        .and_then(|d| d.get("items"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|n| str_of(n, "taskId") == Some(task))
        .filter(|n| n.get("unread").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|n| n.get("id").and_then(Value::as_i64))
        .collect();
    if !ids.is_empty() {
        net.edit(KEY, |d| read(d, Some(&ids)));
        crate::desktop::notify::withdraw(&ids);
    }
}

/// Poll, and announce what is new. Once a frame, before the page draws.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let Some(net) = app.net.as_mut() else { return };
    let now = ctx.input(|i| i.time);
    let server = net.base_url.clone();
    let poll = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.server != server {
            *s = State { server, ..State::default() };
        }
        let due = s.polled_at.is_none_or(|t| now - t >= EVERY);
        if due {
            s.polled_at = Some(now);
        }
        due
    });
    if poll && !net.is_loading(KEY) {
        net.get(KEY, PATH);
    }
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(EVERY));

    // A task was just opened, from anywhere: what it was telling you is read.
    let opened = app.task.clone();
    if STATE.with(|s| std::mem::replace(&mut s.borrow_mut().opened, opened.clone())) != opened {
        if let Some(task) = opened {
            let ids: Vec<i64> = items(app)
                .0
                .iter()
                .filter(|n| str_of(n, "taskId") == Some(task.as_str()))
                .filter(|n| n.get("unread").and_then(Value::as_bool).unwrap_or(false))
                .filter_map(|n| n.get("id").and_then(Value::as_i64))
                .collect();
            if !ids.is_empty() {
                let net = app.net.as_mut().expect("signed in");
                net.edit(KEY, |d| read(d, Some(&ids)));
                crate::desktop::notify::withdraw(&ids);
                net.invalidate(READ_KEY);
                net.post(READ_KEY, "/api/user/notifications/read", json!({ "ids": ids }));
            }
        }
    }
    let net = app.net.as_mut().expect("signed in");

    // A mark-read landed: read the list again so the counts follow.
    if !net.is_loading(READ_KEY) && net.peek(READ_KEY).is_some() {
        net.invalidate(READ_KEY);
        net.get(KEY, PATH);
    }

    let generation = net.generation(KEY);
    let fresh = STATE.with(|s| {
        let mut s = s.borrow_mut();
        (s.seen_gen != generation).then(|| {
            s.seen_gen = generation;
        })
    });
    if fresh.is_none() {
        return;
    }
    let (list, _) = items(app);
    let top = list.iter().filter_map(|n| n.get("id").and_then(Value::as_i64)).max();
    let newest = STATE.with(|s| s.borrow().newest);
    let Some(seen) = newest else {
        STATE.with(|s| s.borrow_mut().newest = top.or(Some(0)));
        return;
    };
    let new = unseen(&list, seen);
    if !new.is_empty() {
        let net = app.net.as_mut().expect("signed in");
        net.refresh(super::inbox::LIST);
    }
    if let Some(top) = top {
        STATE.with(|s| s.borrow_mut().newest = Some(top.max(seen)));
    }
    if new.len() > 3 {
        w::popup(ctx, w::Popup::new(w::PopTone::Info, format!("{} new in your Inbox", new.len())));
        return;
    }
    for n in new.iter().rev() {
        let (title, detail) = lines(n);
        let tone = match str_of(n, "kind") {
            Some("question" | "plan" | "submitted") => w::PopTone::Agent,
            _ => w::PopTone::Info,
        };
        let mut p = w::Popup::new(tone, title).detail(detail);
        if let Some(id) = str_of(n, "taskId") {
            p = p.open_task("Open task", id);
        }
        w::popup(ctx, p);
    }
}
