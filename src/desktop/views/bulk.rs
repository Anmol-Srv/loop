//! Many tasks at once: the selection a list keeps, the tick on each row, the
//! bar that floats over a selection, the same actions on its right-click, and
//! one Undo for the lot. Every change goes through the per-task endpoint the
//! single-task menus use, so the server's rules hold for each task alone.

use egui::{Key, Modifiers, Sense, Vec2};
use serde_json::{json, Value};

use super::board::{after_archive, archived, str_at};
use super::menus::Viewer;
use super::projects::{person_option, PEOPLE_KEY};
use crate::desktop::design::{colour, glyph, radius, space, status_label, text, theme, viz, widgets as w};
use crate::desktop::net::Net;

const STATUSES: [&str; 8] = ["open", "in_progress", "research", "handoff", "shipped", "completed", "blocked", "dropped"];
const BATCH: &str = "bulk:batch";
const UNDOS: &str = "bulk:undos";
const TICK: f32 = 16.0;
const MENU_W: f32 = 240.0;

#[derive(Clone, Default)]
pub(super) struct Sel {
    pub ids: Vec<String>,
    anchor: Option<String>,
}

impl Sel {
    pub(super) fn load(ctx: &egui::Context, scope: &str) -> Self {
        ctx.data(|d| d.get_temp(egui::Id::new(("bulk", scope)))).unwrap_or_default()
    }

    pub(super) fn store(self, ctx: &egui::Context, scope: &str) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(("bulk", scope)), self));
    }

    pub(super) fn has(&self, id: &str) -> bool {
        self.ids.iter().any(|x| x == id)
    }

    pub(super) fn toggle(&mut self, id: &str) {
        if self.has(id) {
            self.ids.retain(|x| x != id);
        } else {
            self.ids.push(id.to_owned());
        }
        self.anchor = Some(id.to_owned());
    }

    fn extend(&mut self, order: &[&str], id: &str) {
        let at = |x: &str| order.iter().position(|o| *o == x);
        let (Some(from), Some(to)) = (self.anchor.as_deref().and_then(at), at(id)) else {
            return self.toggle(id);
        };
        for o in &order[from.min(to)..=from.max(to)] {
            if !self.has(o) {
                self.ids.push((*o).to_owned());
            }
        }
    }

    pub(super) fn keep(&mut self, order: &[&str]) {
        self.ids.retain(|x| order.contains(&x.as_str()));
    }

    pub(super) fn clicked(&mut self, ctx: &egui::Context, order: &[&str], id: &str) -> bool {
        let m = ctx.input(|i| i.modifiers);
        if m.shift {
            self.extend(order, id);
        } else if m.command {
            self.toggle(id);
        } else {
            return false;
        }
        true
    }

    pub(super) fn keys(&mut self, ctx: &egui::Context, order: &[&str], hovered: Option<&str>) {
        let free = !ctx.egui_wants_keyboard_input() && ctx.memory(|m| m.top_modal_layer().is_none());
        if !free {
            return;
        }
        if let Some(h) = hovered {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::X)) {
                self.toggle(h);
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.ids = order.iter().map(|o| (*o).to_owned()).collect();
        }
    }

    pub(super) fn escape(&mut self, ctx: &egui::Context) {
        let free = !ctx.egui_wants_keyboard_input() && ctx.memory(|m| m.top_modal_layer().is_none());
        if free
            && !self.ids.is_empty()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.ids.clear();
        }
    }
}

pub(super) fn tick(ui: &mut egui::Ui, on: bool, shown: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(TICK), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, "Select"));
    let hot = response.hovered();
    if on {
        ui.painter().rect_filled(rect, radius::SM, colour::ACCENT());
        glyph::tick(ui.painter(), rect.center(), TICK * 0.7, colour::ON_ACCENT());
    } else if shown || hot {
        let ink = if hot { colour::TEXT_MUTED() } else { colour::LINE_STRONG() };
        ui.painter().rect_stroke(rect.shrink(0.5), radius::SM, egui::Stroke::new(1.0, ink), egui::StrokeKind::Inside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Clone)]
pub(super) enum Do {
    Status(&'static str),
    Priority(i64),
    Assignee(Option<(String, String, String)>),
    Archive,
    Clear,
}

pub(super) struct Kit {
    tracks: Option<Value>,
    people: Vec<(String, String, String)>,
}

impl Kit {
    pub(super) fn of(net: &mut Net) -> Self {
        net.get_once(super::task::TRACKS_KEY, "/api/user/tracks");
        net.get_once(PEOPLE_KEY, "/api/user/people");
        let people = super::board::array(net.data(PEOPLE_KEY))
            .iter()
            .map(|p| {
                let (id, label) = person_option(p);
                (id, label, str_at(p, "email").to_owned())
            })
            .collect();
        Self { tracks: net.data(super::task::TRACKS_KEY).cloned(), people }
    }

    fn on_track(&self, t: &Value, to: &str) -> bool {
        let needs_change = t.get("needsChange").and_then(Value::as_bool).unwrap_or(true);
        let track = if str_at(t, "discipline") == "design" { "design" } else { "eng" };
        let key = if needs_change { track.to_owned() } else { format!("{track}NoChange") };
        let from = str_at(t, "status");
        match self.tracks.as_ref().and_then(|x| x.get(key.as_str())) {
            Some(moves) => moves
                .get(from)
                .and_then(Value::as_array)
                .is_some_and(|a| a.iter().any(|s| s.as_str() == Some(to))),
            None => from != to,
        }
    }
}

fn may_move(t: &Value, viewer: &Viewer) -> bool {
    viewer.admin || (!viewer.me.is_empty() && str_at(t, "assigneePersonId") == viewer.me)
}

fn can(d: &Do, t: &Value, viewer: &Viewer, kit: &Kit) -> bool {
    if !viewer.can_write || archived(t) {
        return false;
    }
    match d {
        Do::Status(to) => may_move(t, viewer) && kit.on_track(t, to),
        Do::Priority(p) => t.get("priority").and_then(Value::as_i64) != Some(*p),
        Do::Assignee(who) => {
            let to = who.as_ref().map_or("", |(id, _, _)| id.as_str());
            str_at(t, "assigneePersonId") != to
        }
        Do::Archive => t.get("canArchive").and_then(Value::as_bool).unwrap_or(false),
        Do::Clear => false,
    }
}

fn of_n(label: &str, k: usize, n: usize) -> String {
    if k == n {
        label.to_owned()
    } else {
        format!("{label} \u{00B7} {k} of {n} can")
    }
}

fn items(ui: &mut egui::Ui, rows: &[&Value], viewer: &Viewer, kit: &Kit, what: &str) -> Option<Do> {
    let n = rows.len();
    let count = |d: &Do| rows.iter().filter(|t| can(d, t, viewer, kit)).count();
    let mut pick = None;
    match what {
        "status" => {
            for s in STATUSES {
                let d = Do::Status(s);
                if !rows.iter().any(|t| kit.on_track(t, s) || str_at(t, "status") == s) {
                    continue;
                }
                let k = count(&d);
                let why = (k == 0).then_some("None of these can move there: it is off their track, or not yours to move.");
                if viz::menu_item(ui, &of_n(status_label(s), k, n), false, why) {
                    pick = Some(d);
                }
            }
        }
        "priority" => {
            for p in 0..=4 {
                if viz::menu_item(ui, &format!("P{p}"), false, None) {
                    pick = Some(Do::Priority(p));
                }
            }
        }
        _ => {
            if viz::menu_item(ui, "No one", false, None) {
                pick = Some(Do::Assignee(None));
            }
            for p in &kit.people {
                if viz::menu_item(ui, &p.1, false, None) {
                    pick = Some(Do::Assignee(Some(p.clone())));
                }
            }
        }
    }
    pick
}

fn archive_item(ui: &mut egui::Ui, rows: &[&Value], viewer: &Viewer, kit: &Kit) -> bool {
    let k = rows.iter().filter(|t| can(&Do::Archive, t, viewer, kit)).count();
    let why = (k == 0).then_some("Only whoever created a task or its project, or an admin, can archive it.");
    viz::menu_item(ui, &of_n("Archive", k, rows.len()), false, why)
}

pub(super) fn menu(ui: &mut egui::Ui, rows: &[&Value], viewer: &Viewer, kit: &Kit) -> Option<Do> {
    let read_only = (!viewer.can_write).then_some("Your access is read-only.");
    let mut pick = None;
    for (label, what) in [("Status", "status"), ("Priority", "priority"), ("Assignee", "assignee")] {
        viz::submenu(ui, label, read_only, |ui| pick = items(ui, rows, viewer, kit, what).or(pick.take()));
    }
    viz::menu_rule(ui);
    if archive_item(ui, rows, viewer, kit) {
        pick = Some(Do::Archive);
    }
    pick
}

pub(super) fn bar(ctx: &egui::Context, rows: &[&Value], viewer: &Viewer, kit: &Kit) -> Option<Do> {
    let mut pick = None;
    egui::Area::new(egui::Id::new("bulk:bar"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -space::XL))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(colour::SURFACE_ACTIVE())
                .stroke(egui::Stroke::new(1.0, colour::LINE_STRONG()))
                .corner_radius(radius::LG)
                .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: egui::Color32::from_black_alpha(90) })
                .inner_margin(egui::Margin::symmetric(space::MD as i8, space::SM as i8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::SM;
                        ui.label(
                            egui::RichText::new(format!("{} selected", rows.len()))
                                .size(text::SMALL)
                                .family(egui::FontFamily::Name(theme::SEMIBOLD.into()))
                                .color(colour::TEXT()),
                        );
                        ui.add_space(space::XS);
                        for (label, what) in [("Status", "status"), ("Priority", "priority"), ("Assignee", "assignee")] {
                            let r = w::ghost(ui, label);
                            if viewer.can_write {
                                viz::menu_above(&r, MENU_W, |ui| pick = items(ui, rows, viewer, kit, what).or(pick.take()));
                            }
                        }
                        let k = rows.iter().filter(|t| can(&Do::Archive, t, viewer, kit)).count();
                        if w::ghost(ui, &of_n("Archive", k, rows.len())).clicked() && k > 0 {
                            pick = Some(Do::Archive);
                        }
                        ui.add_space(space::XS);
                        if w::ghost(ui, "Esc").on_hover_text("Clear the selection").clicked() {
                            pick = Some(Do::Clear);
                        }
                    });
                });
        });
    pick
}

#[derive(Clone)]
enum Back {
    Status(String, String),
    Details(Value),
    Restore,
}

#[derive(Clone)]
struct Batch {
    sent: Vec<String>,
    title: String,
    stayed: usize,
    back: Vec<(String, Back)>,
    undoing: bool,
}

fn key(id: &str) -> String {
    format!("bulk:task:{id}")
}

fn send(net: &mut Net, id: &str, b: &Back) {
    let path = format!("/api/user/tasks/{id}");
    match b {
        Back::Status(to, from) => {
            net.merge(&json!({ "id": id, "status": to }));
            net.patch(&key(id), &path, json!({ "status": to, "expectedStatus": from }));
        }
        Back::Details(body) => {
            let mut shown = body.clone();
            shown["id"] = json!(id);
            if let Some(who) = shown.as_object_mut().and_then(|o| o.remove("assigneeId")) {
                shown["assigneePersonId"] = who;
            }
            net.merge(&shown);
            net.patch(&key(id), &format!("{path}/details"), body.clone());
        }
        Back::Restore => {
            net.merge(&json!({ "id": id, "archivedAt": null }));
            net.post(&key(id), &format!("{path}/restore"), json!({}));
        }
    }
}

pub(super) fn apply(ctx: &egui::Context, net: &mut Net, rows: &[&Value], d: &Do, viewer: &Viewer, kit: &Kit) {
    let picked: Vec<&Value> = rows.iter().copied().filter(|t| can(d, t, viewer, kit)).collect();
    let stayed = rows.len() - picked.len();
    let mut sent = Vec::new();
    let mut back = Vec::new();
    for t in &picked {
        let id = str_at(t, "id").to_owned();
        let path = format!("/api/user/tasks/{id}");
        match d {
            Do::Status(to) => {
                let from = str_at(t, "status").to_owned();
                send(net, &id, &Back::Status((*to).to_owned(), from.clone()));
                back.push((id.clone(), Back::Status(from, (*to).to_owned())));
            }
            Do::Priority(p) => {
                send(net, &id, &Back::Details(json!({ "priority": p })));
                back.push((id.clone(), Back::Details(json!({ "priority": t.get("priority").cloned().unwrap_or(Value::Null) }))));
            }
            Do::Assignee(who) => {
                let (to, name, email) = match who {
                    Some((id, label, email)) => (json!(id), json!(label.split(" \u{00B7} ").next()), json!(email)),
                    None => (Value::Null, Value::Null, Value::Null),
                };
                send(net, &id, &Back::Details(json!({ "assigneeId": to })));
                net.merge(&json!({ "id": id, "assigneeName": name, "assigneeEmail": email }));
                let was = t.get("assigneePersonId").cloned().unwrap_or(Value::Null);
                back.push((id.clone(), Back::Details(json!({ "assigneeId": was }))));
            }
            Do::Archive => {
                net.drop_where(|x| str_at(x, "id") == id);
                net.merge(&json!({ "id": id, "archivedAt": chrono::Utc::now().to_rfc3339() }));
                net.post(&key(&id), &format!("{path}/archive"), json!({}));
                back.push((id.clone(), Back::Restore));
            }
            Do::Clear => {}
        }
        sent.push(id);
    }
    let n = picked.len();
    let title = match d {
        Do::Status(to) => format!("Moved {} to {}.", tasks(n), status_label(to)),
        Do::Priority(p) => format!("Set {} to P{p}.", tasks(n)),
        Do::Assignee(Some((_, label, _))) => format!("Gave {} to {}.", tasks(n), label.split(" \u{00B7} ").next().unwrap_or(label)),
        Do::Assignee(None) => format!("Unassigned {}.", tasks(n)),
        Do::Archive => format!("Archived {}.", tasks(n)),
        Do::Clear => return,
    };
    if sent.is_empty() {
        w::toast(ctx, "Nothing changed: none of these could.", true);
        return;
    }
    ctx.data_mut(|m| m.insert_temp(egui::Id::new(BATCH), Batch { sent, title, stayed, back, undoing: false }));
}

fn tasks(n: usize) -> String {
    if n == 1 { "1 task".to_owned() } else { format!("{n} tasks") }
}

pub(super) fn settle(ctx: &egui::Context, net: &mut Net) {
    let Some(b) = ctx.data(|m| m.get_temp::<Batch>(egui::Id::new(BATCH))) else { return };
    if b.sent.iter().any(|id| net.is_loading(&key(id))) {
        return;
    }
    let mut failed: Vec<String> = Vec::new();
    let mut back = Vec::new();
    for id in &b.sent {
        match net.peek(&key(id)).cloned() {
            Some(Ok(v)) => {
                if str_at(&v, "status") != "proposed" {
                    net.merge(&v);
                }
                back.extend(b.back.iter().filter(|(x, _)| x == id).cloned());
            }
            Some(Err(e)) => failed.push(e),
            None => {}
        }
        net.invalidate(&key(id));
    }
    ctx.data_mut(|m| m.remove::<Batch>(egui::Id::new(BATCH)));
    after_archive(net);
    super::task::invalidate_after_move(net);

    let mut detail = Vec::new();
    if b.stayed > 0 {
        detail.push(format!("{} stayed: off their track, already there, or not yours to change.", tasks(b.stayed)));
    }
    if let Some(e) = failed.first() {
        detail.push(format!("{} failed: {e}", tasks(failed.len())));
    }
    let title = if b.undoing { "Undone.".to_owned() } else { b.title };
    let tone = if back.is_empty() { w::PopTone::Error } else { w::PopTone::Ok };
    let mut pop = w::Popup::new(tone, title).detail(detail.join(" "));
    if !b.undoing && !back.is_empty() {
        let token = format!("bulk:{}", ctx.input(|i| i.time).to_bits());
        ctx.data_mut(|m| m.insert_temp(egui::Id::new((UNDOS, token.as_str())), back));
        pop = pop.undo(token);
    }
    w::popup(ctx, pop);
}

pub(super) fn undo(ctx: &egui::Context, net: &mut Net, token: &str) -> bool {
    if !token.starts_with("bulk:") {
        return false;
    }
    let id = egui::Id::new((UNDOS, token));
    let Some(back) = ctx.data(|m| m.get_temp::<Vec<(String, Back)>>(id)) else { return true };
    ctx.data_mut(|m| m.remove::<Vec<(String, Back)>>(id));
    for (task, b) in &back {
        send(net, task, b);
    }
    let sent = back.iter().map(|(t, _)| t.clone()).collect();
    ctx.data_mut(|m| {
        m.insert_temp(egui::Id::new(BATCH), Batch { sent, title: String::new(), stayed: 0, back: Vec::new(), undoing: true })
    });
    true
}
