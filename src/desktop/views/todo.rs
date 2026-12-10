//! To-do: a scratchpad for the small things — write it down, tick it off.
//! Not a task: nothing is tracked, shared or handed to an agent. It lives on
//! this Mac only, in a file beside Loop's other preferences, and the same
//! list shows whichever workspace is open.

use std::cell::RefCell;

use egui::{RichText, Sense, Vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use crate::desktop::creds;
use crate::desktop::design::{colour, glyph, motion, radius, shell, size, space, text, theme, widgets as w};
use crate::desktop::design::agent as face;

const FILE: &str = "todos.json";

#[derive(Clone, Serialize, Deserialize)]
struct Item {
    id: u64,
    text: String,
    done: bool,
}

#[derive(Default)]
struct State {
    loaded: bool,
    items: Vec<Item>,
    draft: String,
    /// The item being edited, and its text so far.
    editing: Option<(u64, String)>,
    done_open: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn load(s: &mut State) {
    if !s.loaded {
        s.items = creds::load_pref(FILE).and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default();
        s.loaded = true;
    }
}

fn save(s: &State) {
    if let Ok(raw) = serde_json::to_string(&s.items) {
        // ponytail: a failed write loses only the last change; no retry.
        let _ = creds::store_pref(FILE, &raw);
    }
}

/// How many are left, for the sidebar.
pub fn open_count() -> usize {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        s.items.iter().filter(|i| !i.done).count()
    })
}

pub fn ui(ui: &mut egui::Ui) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        page(ui, &mut s);
    });
}

enum Act {
    Toggle(u64),
    Remove(u64),
    Edit(u64, String),
    Save,
}

const COLUMN_W: f32 = 640.0;
const CHECK: f32 = 20.0;
const COMPOSER: &str = "todo:composer";
const SEEN: &str = "todo:seen";

fn semibold(s: impl Into<String>, size: f32, ink: egui::Color32) -> RichText {
    RichText::new(s).size(size).family(egui::FontFamily::Name(theme::SEMIBOLD.into())).color(ink)
}

fn page(ui: &mut egui::Ui, s: &mut State) {
    let done_n = s.items.iter().filter(|i| i.done).count();
    let open_n = s.items.len() - done_n;
    let mut clear = false;
    shell::page_title(ui, "To-do", "A scratchpad on this Mac: not tracked, not shared.", |ui| {
        if done_n > 0 && w::ghost(ui, "Clear completed").clicked() {
            clear = true;
        }
    });

    let pass = ui.ctx().cumulative_pass_nr();
    let arrived = ui.ctx().data(|d| d.get_temp::<u64>(egui::Id::new(SEEN))).is_none_or(|last| last + 1 < pass);
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(SEEN), pass));

    let mut act: Option<Act> = None;
    ui.add_space(space::XL);
    let width = ui.available_width().min(COLUMN_W);
    ui.scope(|ui| {
        ui.set_max_width(width);
        if !s.items.is_empty() {
            summary(ui, open_n, done_n);
            ui.add_space(space::MD);
        }
        let open: Vec<Item> = s.items.iter().filter(|i| !i.done).cloned().collect();
        egui::Frame::new()
            .fill(colour::SURFACE())
            .stroke(egui::Stroke::new(1.0, colour::LINE()))
            .corner_radius(radius::LG)
            .inner_margin(egui::Margin::same(space::XS as i8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if composer(ui, &mut s.draft, arrived) {
                    let text = s.draft.trim().to_owned();
                    if !text.is_empty() {
                        let id = s.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
                        s.items.insert(0, Item { id, text, done: false });
                        s.draft.clear();
                        save(s);
                    }
                }
                let clear_age = motion::cleared(ui.ctx(), "todo", open.len());
                if s.items.is_empty() {
                    empty(ui);
                } else if open.is_empty() {
                    all_clear(ui, done_n, clear_age);
                } else {
                    ui.add_space(space::XS);
                }
                for item in &open {
                    row(ui, item, &mut s.editing, &mut act);
                }
            });

        if done_n > 0 {
            ui.add_space(space::LG);
            face::disclosure(ui, egui::Id::new("todo:done"), "Done", Some(done_n), &mut s.done_open);
            if s.done_open {
                ui.add_space(space::XS);
                let done: Vec<Item> = s.items.iter().filter(|i| i.done).cloned().collect();
                for item in &done {
                    row(ui, item, &mut s.editing, &mut act);
                }
            }
        }
    });
    ui.add_space(space::XXL);

    match act {
        Some(Act::Toggle(id)) => {
            if let Some(i) = s.items.iter_mut().find(|i| i.id == id) {
                i.done = !i.done;
            }
            save(s);
        }
        Some(Act::Remove(id)) => {
            s.items.retain(|i| i.id != id);
            save(s);
        }
        Some(Act::Edit(id, text)) => s.editing = Some((id, text)),
        Some(Act::Save) => {
            if let Some((id, text)) = s.editing.take() {
                let text = text.trim().to_owned();
                if text.is_empty() {
                    s.items.retain(|i| i.id != id);
                } else if let Some(i) = s.items.iter_mut().find(|i| i.id == id) {
                    i.text = text;
                }
                save(s);
            }
        }
        None => {}
    }
    if clear {
        s.items.retain(|i| !i.done);
        save(s);
    }
}

fn summary(ui: &mut egui::Ui, open_n: usize, done_n: usize) {
    let total = open_n + done_n;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::SM;
        let (n, ink) = if open_n == 0 { (done_n, colour::OK()) } else { (open_n, colour::TEXT()) };
        ui.label(semibold(n.to_string(), text::DISPLAY, ink));
        ui.label(RichText::new(if open_n == 0 { "done, all clear" } else { "left" }).size(text::BODY).color(colour::TEXT_MUTED()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = space::SM;
            w::caption(ui, &format!("{done_n} of {total} done"));
            w::progress(ui, done_n as f32 / total.max(1) as f32, 140.0, colour::OK());
        });
    });
}

fn composer(ui: &mut egui::Ui, draft: &mut String, arrived: bool) -> bool {
    let id = egui::Id::new(COMPOSER);
    let focused = ui.memory(|m| m.has_focus(id));
    let mut submitted = false;
    egui::Frame::new()
        .fill(colour::CANVAS())
        .stroke(egui::Stroke::new(1.0, if focused { colour::ACCENT() } else { colour::LINE_SOFT() }))
        .corner_radius(radius::MD)
        .inner_margin(egui::Margin::symmetric(space::MD as i8, space::SM as i8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::SM;
                let (r, _) = ui.allocate_exact_size(Vec2::splat(CHECK), Sense::hover());
                ui.painter().circle_filled(r.center(), CHECK / 2.0, colour::ACCENT().gamma_multiply(if focused { 0.22 } else { 0.12 }));
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, icon::PLUS, egui::FontId::proportional(text::SMALL), colour::ACCENT());
                let hint_w = if draft.is_empty() { 0.0 } else { 64.0 };
                let field = ui.add(
                    egui::TextEdit::singleline(draft)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .desired_width(ui.available_width() - hint_w)
                        .font(egui::FontId::proportional(text::BODY))
                        .hint_text(RichText::new("Write it down\u{2026}").size(text::BODY).color(colour::TEXT_FAINT())),
                );
                field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "New to-do"));
                if !draft.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{} Enter", icon::KEY_RETURN)).size(text::CAPTION).color(colour::TEXT_MUTED()));
                    });
                }
                submitted = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let free = ui.memory(|m| m.focused().is_none() && m.top_modal_layer().is_none());
                if submitted || (arrived && free) {
                    field.request_focus();
                }
            });
        });
    submitted
}

fn empty(ui: &mut egui::Ui) {
    ui.add_space(space::LG);
    ui.horizontal(|ui| {
        ui.add_space(space::MD);
        ui.spacing_mut().item_spacing.x = space::MD;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 20.0, colour::ACCENT().gamma_multiply(0.14));
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, icon::NOTE_PENCIL, egui::FontId::proportional(text::TITLE), colour::ACCENT());
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::XXS;
            ui.label(semibold("A clear head", text::HEADING, colour::TEXT()));
            ui.label(
                RichText::new("Park the small stuff here: a reply to send, a link to read, a thing to check after standup.")
                    .size(text::SMALL)
                    .color(colour::TEXT_MUTED()),
            );
            ui.add_space(space::XS);
            w::caption(ui, "Enter adds it \u{00B7} double-click a line to edit \u{00B7} tick it when it\u{2019}s done");
        });
    });
    ui.add_space(space::LG);
}

fn all_clear(ui: &mut egui::Ui, done_n: usize, age: Option<f32>) {
    ui.add_space(space::MD);
    ui.horizontal(|ui| {
        ui.add_space(space::MD);
        ui.spacing_mut().item_spacing.x = space::SM;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(CHECK), Sense::hover());
        let c = r.center();
        let p = ui.painter();
        let grown = age.map_or(1.0, |a| 0.85 + 0.15 * egui::emath::easing::back_out((a / 0.32).clamp(0.0, 1.0)));
        if let Some(a) = age.filter(|a| *a >= 0.08) {
            glyph::burst(p, c, &[colour::OK(), colour::ACCENT()], 6, (CHECK / 2.0, CHECK * 1.3), 1.6, motion::ease_out(((a - 0.08) / 0.52).clamp(0.0, 1.0)));
        }
        p.circle_filled(c, CHECK / 2.0 * grown, colour::OK().gamma_multiply(0.18));
        let drawn = age.map_or(1.0, |a| motion::ease_out(((a - 0.10) / 0.24).clamp(0.0, 1.0)));
        glyph::tick_partial(p, c, CHECK * 0.55, colour::OK(), drawn);
        let fade = age.map_or(1.0, |a| motion::ease_out(((a - 0.14) / 0.24).clamp(0.0, 1.0)));
        let what = if done_n == 1 { "1 thing" } else { "everything" };
        ui.scope(|ui| {
            ui.set_opacity(fade);
            ui.label(RichText::new(format!("All clear. You ticked off {what}.")).size(text::SMALL).color(colour::TEXT_2()));
        });
    });
    ui.add_space(space::MD);
}

fn row(ui: &mut egui::Ui, item: &Item, editing: &mut Option<(u64, String)>, act: &mut Option<Act>) {
    let width = ui.available_width();
    let top = ui.cursor().top();
    let hover_id = egui::Id::new(("todo:row", item.id));
    let was_hot: bool = ui.ctx().data(|d| d.get_temp(hover_id)).unwrap_or(false);
    let bg = ui.painter().add(egui::Shape::Noop);
    let inner = ui.horizontal(|ui| {
        ui.set_width(width);
        ui.set_min_height(size::ROW + space::XS);
        ui.spacing_mut().item_spacing.x = space::SM;
        ui.add_space(space::MD);

        let (r, check) = ui.allocate_exact_size(Vec2::splat(CHECK), Sense::click());
        check.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, item.done, &item.text));
        let hot = check.hovered() || check.has_focus();
        let p = ui.painter();
        let c = r.center();
        if item.done {
            p.circle_filled(c, 9.0, colour::OK());
            p.text(c, egui::Align2::CENTER_CENTER, icon::CHECK, egui::FontId::proportional(text::CAPTION), colour::CANVAS());
        } else {
            if hot {
                p.circle_filled(c, 8.5, colour::OK().gamma_multiply(0.16));
            }
            p.circle_stroke(c, 8.5, egui::Stroke::new(1.5, if hot { colour::OK() } else { colour::TEXT_FAINT() }));
        }
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if check.clicked() {
            *act = Some(Act::Toggle(item.id));
        }

        let mine = editing.as_mut().filter(|(id, _)| *id == item.id);
        if let Some((_, draft)) = mine {
            let f = ui.add(egui::TextEdit::singleline(draft).desired_width(width - 96.0).font(egui::FontId::proportional(text::BODY)));
            if !f.has_focus() && !f.lost_focus() {
                f.request_focus();
            }
            if f.lost_focus() {
                *act = Some(Act::Save);
            }
        } else {
            let words = RichText::new(&item.text).size(text::BODY);
            let words = if item.done { words.strikethrough().color(colour::TEXT_FAINT()) } else { words.color(colour::TEXT()) };
            let l = ui.add(egui::Label::new(words).wrap().sense(Sense::click()));
            if l.double_clicked() {
                *act = Some(Act::Edit(item.id, item.text.clone()));
            }
            l.on_hover_text("Double-click to edit");
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(space::XS);
            let x = ui.add(
                egui::Button::new(RichText::new(icon::X).size(text::SMALL).color(if was_hot { colour::TEXT_MUTED() } else { colour::TRANSPARENT() }))
                    .frame(false)
                    .corner_radius(radius::SM),
            );
            x.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Remove"));
            if x.on_hover_text("Remove").clicked() {
                *act = Some(Act::Remove(item.id));
            }
        });
    });
    let rect = egui::Rect::from_min_max(egui::pos2(inner.response.rect.left(), top), inner.response.rect.max);
    let hot = ui.rect_contains_pointer(rect);
    if hot {
        ui.painter().set(bg, egui::Shape::rect_filled(rect, radius::MD, colour::SURFACE_HOVER()));
    }
    ui.ctx().data_mut(|d| d.insert_temp(hover_id, hot));
}
