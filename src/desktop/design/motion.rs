//! Motion and focus.
//!
//! Two jobs that belong together: both are about making state legible.
//!
//! **Motion budget.** 150ms for feedback, 200ms for a transition between
//! views. There is no page-load sequence and there will not be one.
//!
//! **Reduced motion.** `theme::follow` reads macOS Reduce Motion (or
//! `AIRTRIBE_REDUCE_MOTION`) and sets egui's `Style::animation_time` to zero,
//! which disables every animation in the framework. Every helper here respects
//! that knob, so it genuinely turns everything off rather than leaving
//! hand-rolled animations running.

use egui::{Color32, Id, Response, Ui};

use super::tokens::{colour, radius};

/// Feedback: a hover tint, a press. Short enough to feel immediate.
pub const FAST: f32 = 0.12;
/// A transition between states: a section opening, a filter applying.
pub const BASE: f32 = 0.18;

/// 0→1 eased toward `on`, or an instant flip when the user asked for less
/// motion. The value is meant to drive a colour lerp or an offset, never a
/// layout property.
pub fn to(ui: &Ui, id: Id, on: bool, secs: f32) -> f32 {
    toward(ui.ctx(), id, if on { 1.0 } else { 0.0 }, secs, ease_out)
}

#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    at: f64,
    secs: f32,
    curve: fn(f32) -> f32,
}

impl Tween {
    fn value(&self, now: f64) -> f32 {
        let p = if self.secs <= f32::EPSILON { 1.0 } else { (((now - self.at) as f32) / self.secs).clamp(0.0, 1.0) };
        if p >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * (self.curve)(p)
    }
}

pub fn toward(ctx: &egui::Context, id: Id, target: f32, secs: f32, curve: fn(f32) -> f32) -> f32 {
    let key = id.with("motion:tween");
    if still(ctx) {
        snap(ctx, id, target);
        return target;
    }
    let now = ctx.input(|i| i.time);
    let tween = ctx.data_mut(|d| {
        let next = match d.get_temp::<Tween>(key) {
            Some(t) if t.to == target => t,
            Some(t) => Tween { from: t.value(now), to: target, at: now, secs, curve },
            None => Tween { from: target, to: target, at: now, secs, curve },
        };
        d.insert_temp(key, next);
        next
    });
    let v = tween.value(now);
    if v != tween.to {
        ctx.request_repaint();
    }
    v
}

pub fn snap(ctx: &egui::Context, id: Id, value: f32) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(id.with("motion:tween"), Tween { from: value, to: value, at: now, secs: 0.0, curve: ease_out }));
}

pub fn still(ctx: &egui::Context) -> bool {
    ctx.global_style().animation_time <= f32::EPSILON
}

pub fn grow(ctx: &egui::Context, layer: egui::LayerId, origin: egui::Pos2, from: f32, secs: f32) -> f32 {
    let key = Id::new(("motion:grow", layer.id));
    let now = ctx.input(|i| i.time);
    if !ctx.memory(|m| m.areas().visible_last_frame(&layer)) {
        ctx.data_mut(|d| d.insert_temp(key, now));
    }
    let opened = ctx.data(|d| d.get_temp::<f64>(key)).unwrap_or(now);
    let t = if still(ctx) { 1.0 } else { ease_out((((now - opened) as f32) / secs).clamp(0.0, 1.0)) };
    let s = from + (1.0 - from) * t;
    let transform = if t >= 1.0 {
        egui::emath::TSTransform::IDENTITY
    } else {
        ctx.request_repaint();
        egui::emath::TSTransform::new(origin.to_vec2() * (1.0 - s), s)
    };
    ctx.set_transform_layer(layer, transform);
    t
}

pub fn cleared(ctx: &egui::Context, key: &str, count: usize) -> Option<f32> {
    let id = Id::new(("motion:cleared", key));
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let last = ctx.data(|d| d.get_temp::<(usize, u64)>(id));
    if let Some((was, at)) = last {
        if was > 0 && count == 0 && at + 1 >= pass && !still(ctx) {
            ctx.data_mut(|d| d.insert_temp(id.with("at"), now));
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, (count, pass)));
    let age = ctx.data(|d| d.get_temp::<f64>(id.with("at"))).map(|at| (now - at) as f32).filter(|a| *a < 0.8);
    if age.is_some() {
        ctx.request_repaint();
    }
    age
}

pub fn ease_out(t: f32) -> f32 {
    bezier(0.23, 1.0, 0.32, 1.0, t)
}

pub fn ease_in_out(t: f32) -> f32 {
    bezier(0.77, 0.0, 0.175, 1.0, t)
}

fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t;
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

/// A hover tint that eases rather than snapping. Returns the colour to paint.
pub fn hover_fill(ui: &Ui, id: Id, hovered: bool, from: Color32, to_c: Color32) -> Color32 {
    let t = to(ui, id, hovered, FAST);
    from.lerp_to_gamma(to_c, t)
}

/// The focus ring.
///
/// Drawn for keyboard focus only — a mouse user who has just clicked does not
/// need a ring, and drawing one on every click is the reason people disable
/// focus styles and break keyboard access for everyone. egui tracks this for
/// us: `Response::has_focus` is true only while the widget holds focus, and we
/// suppress it when the pointer is what put it there.
pub fn focus_ring(ui: &Ui, response: &Response, r: f32) {
    if !response.has_focus() || !keyboard_mode(ui) {
        return;
    }
    let rect = response.rect.expand(2.0);
    ui.painter().rect_stroke(
        rect,
        r + 2.0,
        egui::Stroke::new(2.0, colour::ACCENT()),
        egui::StrokeKind::Outside,
    );
}

/// Make a response keyboard-operable.
///
/// The audit found that not one control in this app was focusable: everything
/// used `Sense::click()`, so Tab reached nothing and there was no ring to see.
/// This adds the focus sense, draws the ring, and reports a keyboard
/// activation (Space or Enter) as a click — which is what a user pressing
/// Space on a focused button expects, and what egui does not do for a
/// hand-painted widget.
pub fn operable(ui: &mut Ui, mut response: Response, r: f32) -> Response {
    // Hand-painted widgets allocate with Sense::click(); adding focusable here
    // keeps every call site from having to remember.
    ui.memory_mut(|m| m.interested_in_focus(response.id, ui.layer_id()));

    if response.has_focus() {
        let activated = ui.input(|i| {
            i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter)
        });
        if activated {
            // The synthetic-click flag `clicked()` already honours, rather
            // than CLICKED, which is reserved for a real pointer press.
            response.flags |= egui::response::Flags::FAKE_PRIMARY_CLICKED;
        }
    }
    // A click does not take focus. It used to, and every button then wore
    // the ring until something else was clicked — the ring is for finding
    // where Tab has got to, and a mouse user already knows.
    focus_ring(ui, &response, r);
    response
}

/// Whether the last thing the user did was press Tab. egui does not know how
/// focus arrived, so this remembers: a Tab turns the flag on, a click turns
/// it off, and the ring is drawn only while it is on. The flag lives in the
/// temp store under one id, so every widget reads the same answer per frame.
fn keyboard_mode(ui: &Ui) -> bool {
    let id = Id::new("motion:keyboard-mode");
    let (tabbed, clicked) = ui.input(|i| (i.key_pressed(egui::Key::Tab), i.pointer.any_pressed()));
    ui.ctx().data_mut(|d| {
        let on = d.get_temp::<bool>(id).unwrap_or(false);
        let next = if tabbed { true } else if clicked { false } else { on };
        d.insert_temp(id, next);
        next
    })
}

/// Convenience for the common case: a control with the small radius.
pub fn operable_sm(ui: &mut Ui, response: Response) -> Response {
    operable(ui, response, radius::SM as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_at_zero_end_at_one_and_never_go_back() {
        for curve in [ease_out as fn(f32) -> f32, ease_in_out] {
            assert!(curve(0.0).abs() < 1e-3);
            assert!((curve(1.0) - 1.0).abs() < 1e-3);
            let mut last = 0.0;
            for i in 0..=100 {
                let v = curve(i as f32 / 100.0);
                assert!(v + 1e-4 >= last);
                last = v;
            }
        }
        assert!(ease_out(0.25) > 0.7);
        assert!((0.55..0.65).contains(&ease_in_out(0.5)));
    }
}
