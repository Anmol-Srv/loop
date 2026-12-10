use std::cell::RefCell;

use chrono::{DateTime, Datelike, Duration, Local, NaiveTime, TimeZone, Utc, Weekday};
use egui_phosphor::regular as icon;
use serde_json::{json, Value};

use crate::desktop::design::{colour, glyph, motion, radius, shell, size, space, status_label, text, theme, viz, widgets as w};
use crate::desktop::net::Net;
use crate::desktop::App;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum View {
    #[default]
    Inbox,
    Snoozed,
    Settled,
}

impl View {
    fn key(self) -> &'static str {
        match self {
            View::Inbox => LIST,
            View::Snoozed => "inbox:snoozed",
            View::Settled => "inbox:settled",
        }
    }

    fn path(self) -> &'static str {
        match self {
            View::Inbox => "/api/user/inbox?view=inbox",
            View::Snoozed => "/api/user/inbox?view=snoozed",
            View::Settled => "/api/user/inbox?view=settled",
        }
    }

    fn title(self) -> &'static str {
        match self {
            View::Inbox => "Inbox",
            View::Snoozed => "Snoozed",
            View::Settled => "Settled",
        }
    }

    fn count(self) -> &'static str {
        match self {
            View::Inbox => "inbox",
            View::Snoozed => "snoozed",
            View::Settled => "settled",
        }
    }
}

pub const LIST: &str = "inbox:inbox";
const ACT: &str = "inbox:act";
const READ: &str = "inbox:read";
const VIEWS: [View; 3] = [View::Inbox, View::Snoozed, View::Settled];
const ROW_H: f32 = 54.0;
const TEAM: &str = "__team";
const SPLIT_AT: f32 = 720.0;
const DOT_X: f32 = 8.0;
const GLYPH_X: f32 = 16.0;
const TEXT_X: f32 = GLYPH_X + size::ICON_COL + space::XS;

#[derive(Default)]
struct State {
    view: View,
    selected: Option<String>,
    sent: bool,
    put_away: Option<(usize, Value, View)>,
    leaving: Vec<(usize, Value, f64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn view() -> View {
    STATE.with(|s| s.borrow().view)
}

pub fn open(view: View) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.view != view {
            s.view = view;
            s.selected = None;
        }
    });
}

#[derive(Default, Clone, Copy)]
pub struct Counts {
    pub inbox: usize,
    pub waiting: usize,
    pub snoozed: usize,
    pub settled: usize,
}

pub fn counts(net: &mut Net) -> Counts {
    net.get_once(LIST, View::Inbox.path());
    let c = net.data(LIST).and_then(|d| d.get("counts"));
    let n = |k: &str| c.and_then(|c| c.get(k)).and_then(Value::as_u64).unwrap_or(0) as usize;
    Counts {
        inbox: n("inbox"),
        waiting: n("waiting"),
        snoozed: n("snoozed"),
        settled: n("settled"),
    }
}

fn leave(ctx: &egui::Context, net: &Net, id: &str) {
    let keyed = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })));
    if keyed || motion::still(ctx) {
        return;
    }
    let Some((at, row)) = net
        .data(View::Inbox.key())
        .and_then(|d| d.get("items"))
        .and_then(Value::as_array)
        .and_then(|a| a.iter().position(|i| str_at(i, "taskId") == id).map(|at| (at, a[at].clone())))
    else {
        return;
    };
    let now = ctx.input(|i| i.time);
    STATE.with(|s| s.borrow_mut().leaving.push((at, row, now)));
}

fn ghost_row(ui: &mut egui::Ui, r: &Value, view: View, age: f32) {
    let slide = motion::ease_out((age / 0.14).clamp(0.0, 1.0));
    let fold = motion::ease_in_out(((age - 0.10) / 0.18).clamp(0.0, 1.0));
    let h = ROW_H * (1.0 - fold);
    let (slot, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
    let face = egui::Rect::from_min_size(slot.min + egui::vec2(-16.0 * slide, 0.0), egui::vec2(slot.width(), ROW_H));
    let mut ghost = ui.new_child(egui::UiBuilder::new().id_salt(("leaving", str_at(r, "taskId"))).max_rect(face));
    ghost.set_clip_rect(slot.intersect(ui.clip_rect()));
    ghost.set_opacity(1.0 - slide);
    ghost.disable();
    let _ = row(&mut ghost, r, view, false, false);
}

pub(super) fn handled(net: &mut Net, id: &str) {
    settle(net, vec![id.to_owned()]);
}

pub fn replies(ctx: &egui::Context, net: &mut Net) {
    if !STATE.with(|s| s.borrow().sent) || net.is_loading(ACT) {
        return;
    }
    STATE.with(|s| s.borrow_mut().sent = false);
    if let Some(e) = net.error(ACT) {
        w::toast(ctx, format!("Could not update your inbox. {e}"), true);
    }
    net.invalidate(ACT);
    for v in VIEWS {
        if net.data(v.key()).is_some() {
            net.refresh(v.key());
        }
    }
}

fn settle(net: &mut Net, ids: Vec<String>) {
    shift(net, View::Settled, &ids);
    send(net, "settle", json!({ "taskIds": ids }));
}

fn snooze(net: &mut Net, ids: Vec<String>, until: DateTime<Utc>) {
    shift(net, View::Snoozed, &ids);
    send(net, "snooze", json!({ "taskIds": ids, "until": until.to_rfc3339() }));
}

pub fn undo(net: &mut Net, id: String) {
    STATE.with(|s| s.borrow_mut().leaving.retain(|(_, r, _)| str_at(r, "taskId") != id));
    let Some((at, row, went)) = STATE.with(|s| s.borrow_mut().put_away.take_if(|(_, r, _)| str_at(r, "taskId") == id)) else {
        return restore(net, vec![id]);
    };
    for v in VIEWS.into_iter().filter(|v| *v != View::Inbox) {
        net.edit(v.key(), |d| {
            if let Some(items) = d.get_mut("items").and_then(Value::as_array_mut) {
                items.retain(|i| str_at(i, "taskId") != id);
            }
        });
    }
    let waiting = i64::from(flag(&row, "unread") || flag(&row, "pending"));
    net.edit(View::Inbox.key(), |d| {
        if let Some(items) = d.get_mut("items").and_then(Value::as_array_mut) {
            items.insert(at.min(items.len()), row.clone());
        }
    });
    for v in VIEWS {
        net.edit(v.key(), |d| {
            let Some(c) = d.get_mut("counts") else { return };
            add(c, View::Inbox.count(), 1);
            add(c, went.count(), -1);
            add(c, "waiting", waiting);
        });
    }
    STATE.with(|s| s.borrow_mut().selected = Some(id.clone()));
    send(net, "restore", json!({ "taskIds": [id] }));
}

fn restore(net: &mut Net, ids: Vec<String>) {
    shift(net, View::Inbox, &ids);
    send(net, "restore", json!({ "taskIds": ids }));
}

fn send(net: &mut Net, verb: &str, body: Value) {
    net.invalidate(ACT);
    net.post(ACT, &format!("/api/user/inbox/{verb}"), body);
    STATE.with(|s| s.borrow_mut().sent = true);
}

fn shift(net: &mut Net, to: View, ids: &[String]) {
    if to != View::Inbox {
        let mut seen = None;
        net.edit(View::Inbox.key(), |d| {
            let items = d.get("items").and_then(Value::as_array);
            seen = items
                .and_then(|a| a.iter().position(|i| ids.iter().any(|id| id == str_at(i, "taskId"))).map(|at| (at, a[at].clone(), to)));
        });
        STATE.with(|s| s.borrow_mut().put_away = seen);
    }
    let mut moved: Vec<(View, i64, i64)> = Vec::new();
    for from in VIEWS.into_iter().filter(|v| *v != to) {
        let (mut n, mut waiting) = (0, 0);
        net.edit(from.key(), |d| {
            if let Some(items) = d.get_mut("items").and_then(Value::as_array_mut) {
                items.retain(|i| {
                    let hit = ids.iter().any(|id| id == str_at(i, "taskId"));
                    if hit {
                        n += 1;
                        waiting += i64::from(flag(i, "unread") || flag(i, "pending"));
                    }
                    !hit
                });
            }
        });
        if n > 0 {
            moved.push((from, n, waiting));
        }
    }
    for v in VIEWS {
        net.edit(v.key(), |d| {
            let Some(c) = d.get_mut("counts") else { return };
            for (from, n, waiting) in &moved {
                add(c, from.count(), -n);
                add(c, to.count(), *n);
                if *from == View::Inbox {
                    add(c, "waiting", -waiting);
                }
                if to == View::Inbox {
                    add(c, "waiting", *waiting);
                }
            }
        });
    }
    if to != View::Inbox && net.data(to.key()).is_some() {
        net.refresh(to.key());
    }
}

fn mark_read(net: &mut Net, view: View, id: &str) {
    let mut pending = false;
    net.edit(view.key(), |d| {
        if let Some(i) = d
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|a| a.iter_mut().find(|i| str_at(i, "taskId") == id))
        {
            pending = flag(i, "pending");
            i["unread"] = json!(false);
        }
    });
    if view == View::Inbox && !pending {
        net.edit(LIST, |d| {
            if let Some(c) = d.get_mut("counts") {
                add(c, "waiting", -1);
            }
        });
    }
    net.post(READ, "/api/user/inbox/read", json!({ "taskIds": [id] }));
    super::notifications::seen_task(net, id);
}

fn read_all(net: &mut Net, ids: Vec<String>) {
    let mut cleared = 0;
    net.edit(LIST, |d| {
        for i in d.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten() {
            if flag(i, "unread") {
                cleared += i64::from(!flag(i, "pending"));
                i["unread"] = json!(false);
            }
        }
        if let Some(c) = d.get_mut("counts") {
            add(c, "waiting", -cleared);
        }
    });
    for id in &ids {
        super::notifications::seen_task(net, id);
    }
    net.post(READ, "/api/user/inbox/read", json!({ "taskIds": ids }));
}

fn add(c: &mut Value, key: &str, by: i64) {
    let now = c.get(key).and_then(Value::as_i64).unwrap_or(0);
    c[key] = json!((now + by).max(0));
}

enum Act {
    Select(String),
    Open(String),
    Settle(String),
    Snooze(String, DateTime<Utc>),
    Restore(String),
    ReadAll(Vec<String>),
    Retry,
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let (view, wanted) = STATE.with(|s| {
        let s = s.borrow();
        (s.view, s.selected.clone())
    });
    let net = app.net.as_mut().expect("signed in");
    net.get_once(view.key(), view.path());
    let data = net.shared(view.key());
    let error = net.error(view.key()).map(str::to_owned);
    let loading = net.is_loading(view.key());
    let counts = counts(net);
    let digest = (view == View::Inbox).then(|| super::home::digest(&ctx, net));
    let rows: &[Value] = data
        .as_deref()
        .and_then(|d| d.get("items"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let team = view == View::Inbox && wanted.as_deref() == Some(TEAM);
    let at = wanted
        .as_deref()
        .and_then(|id| rows.iter().position(|r| str_at(r, "taskId") == id))
        .or((!rows.is_empty() && !team).then_some(0));
    let selected = if team { Some(TEAM.to_owned()) } else { at.map(|i| str_at(&rows[i], "taskId").to_owned()) };
    let wide = ui.available_width() >= SPLIT_AT;
    let going = super::task::dismissing().filter(|id| wide && selected.as_deref() == Some(id.as_str()));

    let mut act: Option<Act> = None;
    let keys_free = !ctx.egui_wants_keyboard_input()
        && ctx.memory(|m| m.top_modal_layer().is_none() && m.focused().is_none())
        && going.is_none()
        && !app.palette.open
        && !egui::Popup::is_any_open(&ctx);
    let mut snooze_key = false;
    if keys_free {
        let (down, up, e, s, enter) = ctx.input(|i| {
            let plain = i.modifiers.is_none();
            (
                plain && (i.key_pressed(egui::Key::J) || i.key_pressed(egui::Key::ArrowDown)),
                plain && (i.key_pressed(egui::Key::K) || i.key_pressed(egui::Key::ArrowUp)),
                plain && i.key_pressed(egui::Key::E),
                plain && i.key_pressed(egui::Key::S),
                plain && i.key_pressed(egui::Key::Enter),
            )
        });
        if team && down && !rows.is_empty() {
            act = Some(Act::Select(str_at(&rows[0], "taskId").to_owned()));
        } else if team && enter && !wide {
            act = Some(Act::Open(TEAM.to_owned()));
        }
        if let Some(i) = at {
            if up && i == 0 && view == View::Inbox {
                act = Some(Act::Select(TEAM.to_owned()));
            } else if down && i + 1 < rows.len() {
                act = Some(Act::Select(str_at(&rows[i + 1], "taskId").to_owned()));
            } else if up && i > 0 {
                act = Some(Act::Select(str_at(&rows[i - 1], "taskId").to_owned()));
            } else if e && view != View::Settled && flag(&rows[i], "pending") {
                w::popup(&ctx, w::Popup::new(w::PopTone::Info, "This one waits on you, so it stays until you act on it. S snoozes it."));
            } else if e && view != View::Settled {
                act = Some(Act::Settle(str_at(&rows[i], "taskId").to_owned()));
            } else if enter {
                act = Some(Act::Open(str_at(&rows[i], "taskId").to_owned()));
            }
            snooze_key = s && view != View::Settled;
        }
    }

    let unread_selected = at.is_some_and(|i| flag(&rows[i], "unread"));
    let mut from_list = None;
    let mut from_bar = None;
    let settled_down = rows.is_empty() && error.is_none() && !(loading && data.is_none());
    let clear_age = match view {
        View::Inbox if data.is_some() && error.is_none() => motion::cleared(&ctx, "inbox", rows.len()),
        _ => None,
    };
    if wide {
        shell::split(
            ui,
            |ui| from_list = list_pane(ui, view, rows, selected.as_deref(), going.as_deref(), None, digest.as_deref(), counts, &error, loading),
            |ui| {
                let Some(id) = selected.as_deref() else {
                    if settled_down {
                        empty(ui, view, clear_age);
                    }
                    return;
                };
                if id == TEAM {
                    super::home::ui(app, ui);
                    return;
                }
                if going.as_deref() != Some(id) {
                    from_bar = detail_bar(ui, view, &rows[at.expect("selected is a row")], snooze_key);
                }
                super::task::pane(app, ui, id);
            },
        );
    } else {
        shell::content(ui, |ui| {
            let bar = at.map(|i| (&rows[i], snooze_key));
            from_list = list_pane(ui, view, rows, selected.as_deref(), going.as_deref(), bar, digest.as_deref(), counts, &error, loading)
                .map(|a| match a {
                    Act::Select(id) => Act::Open(id),
                    other => other,
                });
            if settled_down {
                empty(ui, view, clear_age);
            }
        });
    }
    let act = act.or(from_bar).or(from_list);

    let net = app.net.as_mut().expect("signed in");
    if let Some(id) = selected.as_deref().filter(|_| wide && unread_selected && view != View::Settled) {
        mark_read(net, view, id);
    }
    let next = |id: &str| -> Option<String> {
        let i = rows.iter().position(|r| str_at(r, "taskId") == id)?;
        rows.get(i + 1).or_else(|| i.checked_sub(1).and_then(|j| rows.get(j))).map(|r| str_at(r, "taskId").to_owned())
    };
    let pick = match act {
        Some(Act::Select(id)) => Some(id),
        Some(Act::Open(id)) if id == TEAM => {
            app.tab = crate::desktop::Tab::Home;
            None
        }
        Some(Act::Open(id)) => {
            app.task = Some(id.clone());
            Some(id)
        }
        Some(Act::Settle(id)) => {
            leave(&ctx, net, &id);
            let n = next(&id);
            w::popup(&ctx, w::Popup::new(w::PopTone::Ok, "Settled.").undo(id.clone()));
            settle(net, vec![id]);
            n
        }
        Some(Act::Snooze(id, until)) => {
            leave(&ctx, net, &id);
            let n = next(&id);
            w::popup(&ctx, w::Popup::new(w::PopTone::Ok, format!("Snoozed until {}.", when(until))).undo(id.clone()));
            snooze(net, vec![id], until);
            n
        }
        Some(Act::Restore(id)) => {
            let n = next(&id);
            restore(net, vec![id]);
            w::toast(&ctx, "Back in your Inbox.", false);
            n
        }
        Some(Act::ReadAll(ids)) => {
            read_all(net, ids);
            selected.clone()
        }
        Some(Act::Retry) => {
            net.invalidate(view.key());
            selected.clone()
        }
        None => selected.clone(),
    };
    STATE.with(|s| s.borrow_mut().selected = pick);
}

#[allow(clippy::too_many_arguments)]
fn list_pane(
    ui: &mut egui::Ui,
    view: View,
    rows: &[Value],
    selected: Option<&str>,
    going: Option<&str>,
    bar: Option<(&Value, bool)>,
    digest: Option<&str>,
    counts: Counts,
    error: &Option<String>,
    loading: bool,
) -> Option<Act> {
    let mut bulk = None;
    let n = match view {
        View::Inbox => counts.inbox,
        View::Snoozed => counts.snoozed,
        View::Settled => counts.settled,
    };
    shell::toolbar(ui, |ui| {
        if bar.is_some() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(view.title())
                        .size(text::CARD)
                        .family(egui::FontFamily::Name(theme::SEMIBOLD.into()))
                        .color(colour::TEXT()),
                )
                .selectable(false),
            );
            if n > 0 {
                ui.label(egui::RichText::new(n.to_string()).size(text::SMALL).color(colour::TEXT_FAINT()));
            }
        } else {
            ui.spacing_mut().item_spacing.x = space::XXS;
            for v in VIEWS {
                let count = match v {
                    View::Inbox => counts.inbox,
                    View::Snoozed => counts.snoozed,
                    View::Settled => counts.settled,
                };
                if v != View::Inbox && v != view && count == 0 {
                    continue;
                }
                if super::home::count_tab(ui, v.title(), count, v == view, false).clicked() && v != view {
                    open(v);
                }
            }
        }
        if let Some((r, snooze_key)) = bar {
            ui.add_space(space::SM);
            bulk = row_actions(ui, view, r, snooze_key);
        }
        let unread: Vec<String> =
            rows.iter().filter(|r| view == View::Inbox && flag(r, "unread")).map(|r| str_at(r, "taskId").to_owned()).collect();
        if !unread.is_empty() {
            shell::toolbar_trailing(ui, |ui| {
                if w::button(ui, "Mark all read", w::Emphasis::Ghost, true).clicked() {
                    bulk = Some(Act::ReadAll(unread));
                }
            });
        }
    });
    if let Some(err) = error {
        ui.add_space(space::SM);
        if w::error_retry(ui, &format!("Could not load your {}. {err}", view.title().to_lowercase())) {
            return Some(Act::Retry);
        }
        return bulk;
    }
    let mut act = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    if let Some(digest) = digest {
        ui.add_space(space::XS);
        if team_row(ui, digest, selected == Some(TEAM)).clicked() {
            act = Some(Act::Select(TEAM.to_owned()));
        }
    }
    let now = ui.ctx().input(|i| i.time);
    let ghosts: Vec<(usize, Value, f64)> = match view {
        View::Inbox => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.leaving.retain(|(_, _, t)| now - t < 0.28);
            s.leaving.clone()
        }),
        _ => Vec::new(),
    };
    if !ghosts.is_empty() {
        ui.ctx().request_repaint();
    }
    if rows.is_empty() && ghosts.is_empty() {
        if loading {
            ui.add_space(space::SM);
            w::loading(ui, &format!("Loading your {}", view.title().to_lowercase()));
        }
        return bulk.or(act);
    }

    let today = Local::now().date_naive();
    let mut heading: Option<&str> = None;
    for (i, r) in rows.iter().enumerate() {
        for (_, gone, t) in ghosts.iter().filter(|(at, _, _)| *at == i) {
            ghost_row(ui, gone, view, (now - t) as f32);
        }
        if view == View::Inbox {
            let day = stamp(str_at(r, "at")).map(|t| t.with_timezone(&Local).date_naive());
            let group = if day == Some(today) { "Today" } else { "Earlier" };
            if heading != Some(group) {
                group_label(ui, group, heading.is_none());
                heading = Some(group);
            }
        }
        let id = str_at(r, "taskId");
        let response = row(ui, r, view, selected == Some(id), going == Some(id));
        if response.clicked() {
            act = Some(Act::Select(id.to_owned()));
        }
        if response.double_clicked() {
            act = Some(Act::Open(id.to_owned()));
        }
        viz::context_menu(&response, |ui| {
            if viz::menu_item(ui, "Open", false, None) {
                act = Some(Act::Open(id.to_owned()));
            }
            match view {
                View::Settled => {
                    if viz::menu_item(ui, "Move to Inbox", false, None) {
                        act = Some(Act::Restore(id.to_owned()));
                    }
                }
                _ => {
                    if !flag(r, "pending") && viz::menu_item_with(ui, icon::CHECK, "Settle", "E") {
                        act = Some(Act::Settle(id.to_owned()));
                    }
                    viz::submenu(ui, "Snooze", None, |ui| {
                        if let Some(until) = snooze_items(ui) {
                            act = Some(Act::Snooze(id.to_owned(), until));
                        }
                    });
                    if view == View::Snoozed && viz::menu_item(ui, "Move to Inbox", false, None) {
                        act = Some(Act::Restore(id.to_owned()));
                    }
                }
            }
            viz::menu_rule(ui);
            if viz::menu_item(ui, "Copy title", false, None) {
                ui.ctx().copy_text(str_at(r, "title").to_owned());
            }
        });
    }
    for (_, gone, t) in ghosts.iter().filter(|(at, _, _)| *at >= rows.len()) {
        ghost_row(ui, gone, view, (now - t) as f32);
    }
    bulk.or(act)
}

fn group_label(ui: &mut egui::Ui, label: &str, first: bool) {
    ui.add_space(if first { space::XS } else { space::LG });
    ui.horizontal(|ui| {
        ui.add_space(space::SM);
        ui.label(
            egui::RichText::new(label)
                .size(text::CAPTION)
                .family(egui::FontFamily::Name(theme::MEDIUM.into()))
                .color(colour::TEXT_FAINT()),
        );
    });
    ui.add_space(space::XS);
}

fn row(ui: &mut egui::Ui, r: &Value, view: View, selected: bool, going: bool) -> egui::Response {
    let title = str_at(r, "title");
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), egui::Sense::click());
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title);
        info.selected = Some(selected);
        info
    });
    let response = motion::operable(ui, response, radius::MD as f32);
    let hot = response.hovered() || response.has_focus();
    let fill = if going {
        colour::DANGER_BG()
    } else if selected {
        colour::SURFACE_ACTIVE()
    } else {
        motion::hover_fill(ui, response.id.with("fill"), hot, colour::TRANSPARENT(), colour::SURFACE_HOVER())
    };
    let p = ui.painter();
    if fill != colour::TRANSPARENT() {
        p.rect_filled(rect, radius::MD as f32, fill);
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let unread = flag(r, "unread") && view != View::Settled;
    let line1 = rect.top() + ROW_H * 0.34;
    let line2 = rect.top() + ROW_H * 0.68;
    if unread {
        p.circle_filled(egui::pos2(rect.left() + DOT_X, line1), 3.0, colour::ACCENT());
    }
    let (glyph, ink) = glyph(r);
    p.text(
        egui::pos2(rect.left() + GLYPH_X + size::ICON_COL / 2.0, line1),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(text::HEADING),
        ink,
    );

    let age = match view {
        View::Inbox => short_age(str_at(r, "at")),
        View::Snoozed => stamp(str_at(r, "snoozedUntil")).map(when).unwrap_or_default(),
        View::Settled => short_age(str_at(r, "settledAt")),
    };
    let age = p.layout_no_wrap(age, egui::FontId::proportional(text::CAPTION), colour::TEXT_FAINT());
    let right = rect.right() - space::SM;
    let x = rect.left() + TEXT_X;
    let title_font = if unread {
        egui::FontId::new(text::BODY, egui::FontFamily::Name(theme::SEMIBOLD.into()))
    } else {
        egui::FontId::proportional(text::BODY)
    };
    let title_ink = if unread || selected { colour::TEXT() } else { colour::TEXT_2() };
    let room = (right - age.size().x - space::SM - x).max(0.0);
    let t = w::truncated(ui, title, title_font, title_ink, room);
    let why = w::truncated(
        ui,
        &reason(r),
        egui::FontId::proportional(text::SMALL),
        colour::TEXT_MUTED(),
        (right - x).max(0.0),
    );
    let p = ui.painter();
    p.galley(egui::pos2(x, line1 - t.size().y / 2.0), t, title_ink);
    p.galley(egui::pos2(x, line2 - why.size().y / 2.0), why, colour::TEXT_MUTED());
    p.galley(egui::pos2(right - age.size().x, line1 - age.size().y / 2.0), age, colour::TEXT_FAINT());
    response
}

fn team_row(ui: &mut egui::Ui, digest: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), egui::Sense::click());
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Team: {digest}"));
        info.selected = Some(selected);
        info
    });
    let response = motion::operable(ui, response, radius::MD as f32);
    let hot = response.hovered() || response.has_focus();
    let fill = if selected {
        colour::SURFACE_ACTIVE()
    } else {
        motion::hover_fill(ui, response.id.with("fill"), hot, colour::TRANSPARENT(), colour::SURFACE_HOVER())
    };
    if fill != colour::TRANSPARENT() {
        ui.painter().rect_filled(rect, radius::MD as f32, fill);
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let line1 = rect.top() + ROW_H * 0.34;
    let line2 = rect.top() + ROW_H * 0.68;
    let x = rect.left() + TEXT_X;
    let room = (rect.right() - space::SM - x).max(0.0);
    let title = w::truncated(ui, "Team", egui::FontId::new(text::BODY, egui::FontFamily::Name(theme::SEMIBOLD.into())), colour::TEXT(), room);
    let line = w::truncated(ui, digest, egui::FontId::proportional(text::SMALL), colour::TEXT_MUTED(), room);
    let p = ui.painter();
    p.text(
        egui::pos2(rect.left() + GLYPH_X + size::ICON_COL / 2.0, line1),
        egui::Align2::CENTER_CENTER,
        icon::USERS_THREE,
        egui::FontId::proportional(text::HEADING),
        colour::ACCENT(),
    );
    p.galley(egui::pos2(x, line1 - title.size().y / 2.0), title, colour::TEXT());
    p.galley(egui::pos2(x, line2 - line.size().y / 2.0), line, colour::TEXT_MUTED());
    response
}

fn glyph(r: &Value) -> (&'static str, egui::Color32) {
    if flag(r, "back") {
        return (icon::ARROW_U_UP_LEFT, colour::TEXT_MUTED());
    }
    let pending = flag(r, "pending");
    match str_at(r, "kind") {
        "filing" => (icon::TRAY_ARROW_DOWN, colour::TEXT_MUTED()),
        "question" if pending => (icon::CHAT_CIRCLE_DOTS, colour::ASK()),
        "question" => (icon::CHAT_CIRCLE_DOTS, colour::TEXT_MUTED()),
        "plan" => (icon::LIST_NUMBERS, colour::TEXT_MUTED()),
        "review" | "submitted" => (icon::EYE, colour::TEXT_MUTED()),
        "assigned" => (icon::USER_PLUS, colour::TEXT_MUTED()),
        "status" => (icon::ARROW_RIGHT, colour::TEXT_MUTED()),
        "unblocked" => (icon::LOCK_SIMPLE_OPEN, colour::TEXT_MUTED()),
        _ => (icon::CHAT_TEXT, colour::TEXT_MUTED()),
    }
}

fn reason(r: &Value) -> String {
    let actor = str_at(r, "actor");
    let who = |fallback: &str| if actor.is_empty() { fallback.to_owned() } else { actor.to_owned() };
    let detail = str_at(r, "detail").lines().next().unwrap_or("").trim();
    let words = match str_at(r, "kind") {
        "filing" => filing(r),
        "question" if flag(r, "pending") => format!("{} is waiting on your answer", who("Your agent")),
        "question" => format!("{} asked you a question", who("Your agent")),
        "plan" if flag(r, "pending") => format!("{} sent a plan to approve", who("Your agent")),
        "plan" => format!("{} sent a plan", who("Your agent")),
        "review" | "submitted" => format!("{} submitted it for review", who("Your agent")),
        "assigned" => format!("{} assigned it to you", who("Someone")),
        "status" => format!("{} moved it to {}", who("Someone"), status_label(detail)),
        "note" if detail.is_empty() => format!("{} commented", who("Someone")),
        "note" => format!("{}: {detail}", who("Someone")),
        "unblocked" if detail.is_empty() => "Unblocked".to_owned(),
        "unblocked" => format!("Unblocked: {detail} is done"),
        _ => detail.to_owned(),
    };
    if !flag(r, "back") {
        return words;
    }
    let from = if r.get("settledAt").is_some_and(|v| !v.is_null()) { "Settled" } else { "Snoozed" };
    format!("Back from {from}: {words}")
}

fn filing(r: &Value) -> String {
    let src = r.get("source").filter(|s| s.is_object());
    let field = |k: &str| src.and_then(|s| s.get(k)).and_then(Value::as_str).filter(|s| !s.is_empty());
    match (field("author"), field("channelName")) {
        (Some(a), Some(c)) => format!("{a} in #{c}"),
        (Some(a), None) => format!("{a} in a direct message"),
        (None, Some(c)) => format!("Filed from #{c}"),
        (None, None) => match field("agent") {
            Some(agent) => format!("{agent} filed it for you"),
            None => "Filed for you".to_owned(),
        },
    }
}

fn detail_bar(ui: &mut egui::Ui, view: View, r: &Value, snooze_key: bool) -> Option<Act> {
    let mut act = None;
    shell::toolbar(ui, |ui| {
        act = row_actions(ui, view, r, snooze_key);
        if viz::icon_action(ui, icon::ARROW_SQUARE_OUT, "Open the full page (Enter)").clicked() {
            act = Some(Act::Open(str_at(r, "taskId").to_owned()));
        }
    });
    act
}

fn row_actions(ui: &mut egui::Ui, view: View, r: &Value, snooze_key: bool) -> Option<Act> {
    let id = str_at(r, "taskId");
    let mut act = None;
    if view == View::Settled {
        if w::keyed(ui, "Move to Inbox", "", w::Emphasis::Ghost, true).clicked() {
            act = Some(Act::Restore(id.to_owned()));
        }
        return act;
    }
    if !flag(r, "pending")
        && w::keyed(ui, "Settle", "E", w::Emphasis::Ghost, true)
            .on_hover_text("Clear it from your Inbox until something new happens on it")
            .clicked()
    {
        act = Some(Act::Settle(id.to_owned()));
    }
    let snooze = w::keyed(ui, "Snooze", "S", w::Emphasis::Ghost, true);
    if snooze_key {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&snooze));
    }
    viz::click_menu(&snooze, |ui| {
        if let Some(until) = snooze_items(ui) {
            act = Some(Act::Snooze(id.to_owned(), until));
        }
    });
    if view == View::Snoozed {
        if let Some(until) = stamp(str_at(r, "snoozedUntil")) {
            w::caption(ui, &format!("Until {}", when(until)));
        }
        if w::keyed(ui, "Move to Inbox", "", w::Emphasis::Ghost, true).clicked() {
            act = Some(Act::Restore(id.to_owned()));
        }
    }
    act
}

fn snooze_items(ui: &mut egui::Ui) -> Option<DateTime<Utc>> {
    let mut picked = None;
    for (label, at) in snooze_options(Local::now()) {
        if viz::menu_item_with(ui, icon::CLOCK, label, &when(at)) {
            picked = Some(at);
        }
    }
    viz::menu_rule(ui);
    ui.horizontal(|ui| {
        ui.add_space(space::SM);
        w::caption(ui, "Pick a day");
    });
    ui.add_space(space::XS);
    let start = Local::now().date_naive();
    egui::Grid::new("inbox:snooze-days").spacing(egui::vec2(space::XXS, space::XXS)).show(ui, |ui| {
        for week in 0..2 {
            for d in 0..7 {
                let day = start + Duration::days(1 + week * 7 + d);
                let label = format!("{} {}", &day.weekday().to_string()[..2], day.day());
                if day_button(ui, &label) {
                    picked = at_nine(day);
                    ui.close();
                }
            }
            ui.end_row();
        }
    });
    ui.add_space(space::XS);
    picked
}

fn day_button(ui: &mut egui::Ui, label: &str) -> bool {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), egui::FontId::proportional(text::CAPTION), colour::TEXT_2());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(galley.size().x.max(30.0) + space::XS, size::ROW - 4.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hot = response.hovered() || response.has_focus();
    if hot {
        ui.painter().rect_filled(rect, radius::SM as f32, colour::SURFACE_HOVER());
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let ink = if hot { colour::TEXT() } else { colour::TEXT_2() };
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    response.clicked()
}

fn snooze_options(now: DateTime<Local>) -> Vec<(&'static str, DateTime<Utc>)> {
    let today = now.date_naive();
    let mut out = vec![("In 1 hour", (now + Duration::hours(1)).with_timezone(&Utc))];
    if let Some(evening) = local_at(today, 20).filter(|t| *t > now + Duration::hours(1)) {
        out.push(("This evening", evening.with_timezone(&Utc)));
    }
    if let Some(t) = at_nine(today + Duration::days(1)) {
        out.push(("Tomorrow morning", t));
    }
    let to_monday = match today.weekday() {
        Weekday::Mon => 7,
        d => 7 - i64::from(d.num_days_from_monday()),
    };
    if let Some(t) = at_nine(today + Duration::days(to_monday)) {
        out.push(("Next week", t));
    }
    out
}

fn local_at(day: chrono::NaiveDate, hour: u32) -> Option<DateTime<Local>> {
    Local.from_local_datetime(&day.and_time(NaiveTime::from_hms_opt(hour, 0, 0)?)).earliest()
}

fn at_nine(day: chrono::NaiveDate) -> Option<DateTime<Utc>> {
    local_at(day, 9).map(|t| t.with_timezone(&Utc))
}

fn when(at: DateTime<Utc>) -> String {
    let local = at.with_timezone(&Local);
    if local.date_naive() == Local::now().date_naive() {
        local.format("%-I:%M %p").to_string()
    } else {
        local.format("%a %-I:%M %p").to_string()
    }
}

fn short_age(raw: &str) -> String {
    let Some(then) = stamp(raw) else { return String::new() };
    let secs = (Utc::now() - then).num_seconds().max(0);
    match secs {
        s if s < 60 => "now".to_owned(),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s if s < 7 * 86_400 => then.with_timezone(&Local).format("%a").to_string(),
        _ => then.with_timezone(&Local).format("%-d %b").to_string(),
    }
}

fn empty(ui: &mut egui::Ui, view: View, age: Option<f32>) {
    ui.add_space(space::XXL * 2.0);
    let (title, detail) = match view {
        View::Inbox => (
            "Nothing waits on you.",
            "Filings, agent questions, plans, reviews and changes to your tasks land here. Settle one with E and it stays away until something new happens on it.",
        ),
        View::Snoozed => ("Nothing snoozed.", "Press S on an Inbox row to bring it back at a time you pick."),
        View::Settled => ("Nothing settled yet.", "Rows you settle wait here, and come back to the Inbox on news."),
    };
    let phase = |from: f32, len: f32| age.map_or(1.0, |a| motion::ease_out(((a - from) / len).clamp(0.0, 1.0)));
    ui.vertical_centered(|ui| {
        ui.set_max_width(420.0);
        if view == View::Inbox {
            let (slot, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
            let c = slot.center();
            let p = ui.painter();
            let grown = age.map_or(1.0, |a| 0.85 + 0.15 * egui::emath::easing::back_out((a / 0.36).clamp(0.0, 1.0)));
            if let Some(a) = age.filter(|a| *a >= 0.10) {
                let inks = [colour::OK(), colour::ACCENT(), colour::INFO(), colour::WARN()];
                glyph::burst(p, c, &inks, 10, (22.0, 54.0), 2.2, motion::ease_out(((a - 0.10) / 0.60).clamp(0.0, 1.0)));
            }
            p.circle_filled(c, 22.0 * grown, colour::OK().gamma_multiply(0.16));
            glyph::tick_partial(p, c, 22.0, colour::OK(), phase(0.12, 0.28));
            ui.add_space(space::MD);
        }
        let rise = phase(0.16, 0.24);
        ui.scope(|ui| {
            ui.set_opacity(rise);
            ui.add_space(8.0 * (1.0 - rise));
            ui.label(egui::RichText::new(title).size(text::HEADING).family(egui::FontFamily::Name(theme::SEMIBOLD.into())).color(colour::TEXT()));
        });
        ui.add_space(space::XS);
        let rise = phase(0.22, 0.24);
        ui.scope(|ui| {
            ui.set_opacity(rise);
            ui.add_space(8.0 * (1.0 - rise));
            ui.label(egui::RichText::new(detail).size(text::SMALL).color(colour::TEXT_MUTED()));
        });
    });
}

fn stamp(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw).ok().map(|t| t.with_timezone(&Utc))
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn str_at<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snooze_offers_real_times_in_order() {
        let wed_3pm = Local.with_ymd_and_hms(2026, 12, 9, 15, 0, 0).unwrap();
        let options = snooze_options(wed_3pm);
        let labels: Vec<&str> = options.iter().map(|(l, _)| *l).collect();
        assert_eq!(labels, ["In 1 hour", "This evening", "Tomorrow morning", "Next week"]);
        assert!(options.windows(2).all(|w| w[0].1 < w[1].1));
        let monday = options[3].1.with_timezone(&Local);
        assert_eq!((monday.weekday(), monday.day()), (Weekday::Mon, 14));

        let late = Local.with_ymd_and_hms(2026, 12, 14, 21, 0, 0).unwrap();
        let options = snooze_options(late);
        assert!(!options.iter().any(|(l, _)| *l == "This evening"));
        assert_eq!(options.last().unwrap().1.with_timezone(&Local).day(), 21);
    }

    #[test]
    fn reasons_say_who_and_where() {
        let filed = |src: Value| reason(&serde_json::json!({"kind": "filing", "source": src}));
        assert_eq!(filed(serde_json::json!({"author": "Priya", "channelName": "bugs"})), "Priya in #bugs");
        assert_eq!(filed(serde_json::json!({"author": "Rahul"})), "Rahul in a direct message");
        assert_eq!(filed(serde_json::json!({"agent": "Slack Agent"})), "Slack Agent filed it for you");
        assert_eq!(filed(Value::Null), "Filed for you");
        let r = serde_json::json!({"kind": "plan", "pending": true, "actor": "Hermes", "back": true, "settledAt": "2026-12-09T10:00:00Z"});
        assert_eq!(reason(&r), "Back from Settled: Hermes sent a plan to approve");
        assert_eq!(reason(&serde_json::json!({"kind": "plan", "actor": "Hermes"})), "Hermes sent a plan");
        assert_eq!(reason(&serde_json::json!({"kind": "question", "pending": true})), "Your agent is waiting on your answer");
        assert_eq!(reason(&serde_json::json!({"kind": "question"})), "Your agent asked you a question");
    }
}
