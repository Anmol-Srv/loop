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
        Do::Archive => {
            t.get("canArchive").and_then(Value::as_bool).unwrap_or(false)
                && (!super::menus::held(t) || str_at(t, "assigneePersonId") == viewer.me)
        }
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
                        if viz::icon_action(ui, egui_phosphor::regular::X, "Clear selection (Esc)").clicked() {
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
    d: Do,
    sent: Vec<String>,
    stayed: usize,
    back: Vec<(String, Back)>,
    pending: Vec<String>,
    failed: Vec<String>,
    undoing: bool,
}

impl Batch {
    fn new(d: Do, sent: Vec<String>, stayed: usize, back: Vec<(String, Back)>) -> Self {
        Self { d, sent, stayed, back, pending: Vec::new(), failed: Vec::new(), undoing: false }
    }
}

#[derive(Clone)]
struct Confirm {
    held: Vec<(String, String, String)>,
    free: Vec<String>,
    stayed: usize,
}

const CONFIRM: &str = "bulk:confirm";

fn archive_now(net: &mut Net, id: &str) -> Back {
    net.drop_where(|x| str_at(x, "id") == id);
    net.merge(&json!({ "id": id, "archivedAt": chrono::Utc::now().to_rfc3339() }));
    net.post(&key(id), &format!("/api/user/tasks/{id}/archive"), json!({}));
    Back::Restore
}

fn phrase(d: &Do, n: usize, ok: bool) -> String {
    let n = tasks(n);
    let who = |label: &str| label.split(" \u{00B7} ").next().unwrap_or(label).to_owned();
    let (done, verb) = match d {
        Do::Status(to) => (format!("Moved {n} to {}.", status_label(to)), format!("move {n} to {}", status_label(to))),
        Do::Priority(p) => (format!("Set {n} to P{p}."), format!("set {n} to P{p}")),
        Do::Assignee(Some((_, label, _))) => (format!("Gave {n} to {}.", who(label)), format!("give {n} to {}", who(label))),
        Do::Assignee(None) => (format!("Unassigned {n}."), format!("unassign {n}")),
        Do::Archive => (format!("Archived {n}."), format!("archive {n}")),
        Do::Clear => ("Undone.".to_owned(), "undo it".to_owned()),
    };
    if ok { done } else { format!("Couldn\u{2019}t {verb}.") }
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
    if picked.is_empty() {
        w::toast(ctx, "Nothing changed: none of these could.", true);
        return;
    }
    if matches!(d, Do::Archive) && picked.iter().any(|t| super::menus::held(t)) {
        let held = picked
            .iter()
            .filter(|t| super::menus::held(t))
            .map(|t| {
                let agent = t.get("delegate").map(|a| str_at(a, "name")).filter(|n| !n.is_empty()).unwrap_or("its agent");
                (str_at(t, "id").to_owned(), str_at(t, "title").to_owned(), agent.to_owned())
            })
            .collect();
        let free = picked.iter().filter(|t| !super::menus::held(t)).map(|t| str_at(t, "id").to_owned()).collect();
        ctx.data_mut(|m| m.insert_temp(egui::Id::new(CONFIRM), Confirm { held, free, stayed }));
        return;
    }
    let mut sent = Vec::new();
    let mut back = Vec::new();
    for t in &picked {
        let id = str_at(t, "id").to_owned();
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
            Do::Archive => back.push((id.clone(), archive_now(net, &id))),
            Do::Clear => {}
        }
        sent.push(id);
    }
    ctx.data_mut(|m| m.insert_temp(egui::Id::new(BATCH), Batch::new(d.clone(), sent, stayed, back)));
}

fn confirm(ctx: &egui::Context, net: &mut Net) {
    let Some(c) = ctx.data(|m| m.get_temp::<Confirm>(egui::Id::new(CONFIRM))) else { return };
    let (mut go, mut close) = (false, false);
    let modal = w::popover(ctx, CONFIRM, super::agents::DIALOG_W * 0.8, |ui| {
        let heading = match c.held.as_slice() {
            [(_, title, agent)] => format!("Take \u{201c}{title}\u{201d} back from {agent} and archive it?"),
            many => format!("Take {} back from their agents and archive them?", tasks(many.len())),
        };
        super::agents::heading(ui, &heading);
        ui.add_space(space::XS);
        let mut body = "The agent stops and loses access to the task. Its updates stay in Activity.".to_owned();
        if !c.free.is_empty() {
            body.push_str(&format!(" The other {} archive as they are.", tasks(c.free.len())));
        }
        w::muted(ui, &body);
        ui.add_space(space::XL);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = space::SM;
            go = w::danger(ui, "Take back and archive", true).clicked();
            close = w::ghost(ui, "Cancel").clicked();
        });
    });
    if !go && !close && !modal.should_close() {
        return;
    }
    ctx.data_mut(|m| m.remove::<Confirm>(egui::Id::new(CONFIRM)));
    if !go {
        return;
    }
    let back = c.free.iter().map(|id| (id.clone(), archive_now(net, id))).collect();
    let mut pending = Vec::new();
    for (id, _, _) in &c.held {
        net.merge(&json!({ "id": id, "delegate": null }));
        net.post(&key(id), &format!("/api/user/tasks/{id}/takeback"), json!({}));
        pending.push(id.clone());
    }
    let sent = c.free.iter().cloned().chain(pending.iter().cloned()).collect();
    let mut b = Batch::new(Do::Archive, sent, c.stayed, back);
    b.pending = pending;
    ctx.data_mut(|m| m.insert_temp(egui::Id::new(BATCH), b));
}

fn tasks(n: usize) -> String {
    if n == 1 { "1 task".to_owned() } else { format!("{n} tasks") }
}

pub(super) fn settle(ctx: &egui::Context, net: &mut Net) {
    confirm(ctx, net);
    let Some(mut b) = ctx.data(|m| m.get_temp::<Batch>(egui::Id::new(BATCH))) else { return };
    if b.sent.iter().any(|id| net.is_loading(&key(id))) {
        return;
    }
    if !b.pending.is_empty() {
        for id in std::mem::take(&mut b.pending) {
            let reply = net.peek(&key(&id)).cloned();
            net.invalidate(&key(&id));
            match reply {
                Some(Ok(v)) => {
                    net.merge(&v);
                    let restore = archive_now(net, &id);
                    b.back.push((id, restore));
                }
                Some(Err(e)) => {
                    b.failed.push(e);
                    b.sent.retain(|x| *x != id);
                }
                None => b.sent.retain(|x| *x != id),
            }
        }
        ctx.data_mut(|m| m.insert_temp(egui::Id::new(BATCH), b));
        return;
    }
    let mut failed = std::mem::take(&mut b.failed);
    let mut back = Vec::new();
    let mut ok = 0;
    for id in &b.sent {
        match net.peek(&key(id)).cloned() {
            Some(Ok(v)) => {
                if str_at(&v, "status") != "proposed" {
                    net.merge(&v);
                }
                back.extend(b.back.iter().filter(|(x, _)| x == id).cloned());
                ok += 1;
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
    match failed.first() {
        Some(e) if ok == 0 => detail.push(e.clone()),
        Some(e) => detail.push(format!("{} failed: {e}", tasks(failed.len()))),
        None => {}
    }
    if b.stayed > 0 {
        detail.push(format!("{} stayed: off their track, already there, or not yours to change.", tasks(b.stayed)));
    }
    let title = if ok > 0 { phrase(&b.d, ok, true) } else { phrase(&b.d, failed.len().max(1), false) };
    let tone = if ok > 0 { w::PopTone::Ok } else { w::PopTone::Error };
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
    let mut b = Batch::new(Do::Clear, sent, 0, Vec::new());
    b.undoing = true;
    ctx.data_mut(|m| m.insert_temp(egui::Id::new(BATCH), b));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_says_what_did_not_happen() {
        assert_eq!(phrase(&Do::Archive, 1, true), "Archived 1 task.");
        assert_eq!(phrase(&Do::Archive, 1, false), "Couldn\u{2019}t archive 1 task.");
        assert_eq!(phrase(&Do::Status("shipped"), 2, false), "Couldn\u{2019}t move 2 tasks to Shipped.");
        assert_eq!(phrase(&Do::Clear, 3, false), "Couldn\u{2019}t undo it.");
    }
}
