//! The agent's face, and the few shapes that say what it is doing.
//!
//! An agent is a dotted globe, tinted in its owner's colour — a person is a
//! solid disc with initials, an agent is a sphere of dots with none, and whose
//! agent it is reads from the gradient (`avatar::tint_pair`, the owner's hue
//! plus a second one rotated warmer). Presence is the globe's own animation
//! rather than a ring drawn beside it:
//!
//! Each state is its own motion, after libraries.dev's thinking orbs, not
//! one animation at different speeds:
//!
//! * working — the sphere turns and particles trail round three tilted
//!   orbits, passing behind it (`working`).
//! * planning (picked up, not yet started) — three bright strands plait
//!   around the turning sphere (`weaving`).
//! * needs input — a slow wave rolls down the latitudes, as if listening;
//!   the rose dot every "waiting on you" wears sits at the corner
//!   (`listening`).
//! * waiting for first contact — a constellation wires itself across the near
//!   face, a packet running down each new edge (`connecting`).
//! * idle — a very slow turn at MD and above, still below that. Unlike the
//!   moving states it never asks for its own frame — the page sleeps unless
//!   the agent is doing something — so it only advances on whatever repaint
//!   something else on the page causes anyway.
//! * offline — still, dimmer, and the gradient fades toward grey after ten
//!   minutes without a word.
//!
//! The moving states ask for a frame at 30 fps, never "as soon as possible",
//! and only while the avatar is on screen.
//!
//! With `AIRTRIBE_REDUCE_MOTION` (egui's `animation_time` at zero), every
//! state is its still frame and nothing here asks for a repaint.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use chrono::{DateTime, Utc};
use egui::{pos2, vec2, Color32, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Vec2};

use super::tokens::{colour, radius, size, space, text};
use super::{avatar, glyph, motion, orb, theme};

/// The avatar sizes: a table cell, a rail row, a page header, a card, and
/// the agent's own page.
pub const XS: f32 = 16.0;
pub const SM: f32 = 20.0;
pub const MD: f32 = 28.0;
pub const LG: f32 = 40.0;
/// An agent's own page: the face that heads it.
pub const XL: f32 = 56.0;
/// The connect flow's last step: the one place the globe is the whole screen
/// rather than a mark beside other content.
pub const XXL: f32 = 72.0;

/// One turn of the now-line spinner. Slow on purpose: it says "still going",
/// not "hurry".
const PERIOD: f64 = 1.6;
/// How often a moving shape asks to be drawn again. 30 fps is
/// indistinguishable from 60 here, at half the cost.
const TICK: Duration = Duration::from_millis(33);
/// One full turn of an idle or working globe. Slow enough to read as ambient
/// rather than a loader.
const SPIN_PERIOD: f64 = 14.0;
/// One lap of the working orbit, deliberately faster than the sphere's own
/// spin so the two motions read as separate layers.
const ORBIT_PERIOD: f64 = 2.4;
/// How fast planning's strands slide along themselves.
const WEAVE_PERIOD: f64 = 4.0;
/// One roll of the listening wave, pole to pole. Slow: it is waiting, calmly.
const LISTEN_PERIOD: f64 = 2.8;
/// One build of the connecting constellation, fade included.
const CONNECT_PERIOD: f64 = 3.6;
/// The connecting sphere turns slowly, so its constellation stays on the
/// near face for the whole build.
const CONNECT_SPIN_PERIOD: f64 = 24.0;
/// The planning sphere turns a little faster than an idle one, so the plait
/// reads as moving even at the small sizes.
const WEAVE_SPIN_PERIOD: f64 = 9.0;
/// The globe's fixed viewing angle: enough tilt that it reads as a sphere,
/// not a flat disc face-on.
const TILT: f32 = 0.42;
/// Ten minutes without a word and an agent reads as away.
const OFFLINE_AFTER_SECS: i64 = 600;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Presence {
    Idle,
    /// Picked up and planning: acknowledged, not yet working.
    Planning,
    Working,
    /// Created, not yet heard from: the connect flow's last step.
    Waiting,
    /// Waiting on you: a question, or a plan for your review.
    NeedsInput,
    Offline,
}

impl Presence {
    /// From a delegated task's `agentState` and the agent's `lastSeenAt`.
    /// Waiting on you beats everything — the agent is parked either way —
    /// and a silent agent is offline whatever it last claimed to be doing.
    pub fn of(state: &str, last_seen: Option<&str>) -> Self {
        if matches!(state, "needs_input" | "plan_review") {
            return Presence::NeedsInput;
        }
        let away = last_seen
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .is_none_or(|t| (Utc::now() - t.with_timezone(&Utc)).num_seconds() > OFFLINE_AFTER_SECS);
        if away {
            Presence::Offline
        } else if state == "working" {
            Presence::Working
        } else if state == "acknowledged" {
            Presence::Planning
        } else {
            Presence::Idle
        }
    }

    fn words(self) -> &'static str {
        match self {
            Presence::Idle => "idle",
            Presence::Planning => "planning",
            Presence::Working => "working",
            Presence::Waiting => "waiting for first contact",
            Presence::NeedsInput => "needs input",
            Presence::Offline => "offline",
        }
    }
}

/// The avatar. `name` is what a screen reader hears, with the presence.
pub fn avatar(ui: &mut Ui, seed: &str, side: f32, presence: Presence, name: &str) -> Response {
    face(ui, seed, side, presence, name, true)
}

/// The same face, still, for the second copy of an agent on a page that
/// already carries the moving one — there is one turning globe per thing that
/// is working, everywhere else shows its still frame.
pub fn avatar_still(ui: &mut Ui, seed: &str, side: f32, presence: Presence, name: &str) -> Response {
    face(ui, seed, side, presence, name, false)
}

/// The globe's still frame into a rect a caller has already placed — a small
/// mark beside other content (a timeline row) rather than its own widget.
pub fn paint_still(p: &egui::Painter, rect: Rect, seed: &str) {
    let side = rect.width();
    let center = rect.center();
    let globe_r = side * 0.5 * orb::INSET;
    let (c1, c2) = tints(seed);
    let (spin, tilt) = still_phase(seed);
    orb::paint(p, center, globe_r, side, (c1, c2), spin, tilt, None);
    orb::hairline(p, center, globe_r, c1);
}

fn face(ui: &mut Ui, seed: &str, side: f32, presence: Presence, name: &str, animate: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let label = format!("{name}, {}", presence.words());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, &label));

    let (mut c1, mut c2) = tints(seed);
    if presence == Presence::Offline {
        // Greyer and dimmer both: a hue shift alone still read as present.
        c1 = c1.lerp_to_gamma(colour::IDLE(), 0.7).gamma_multiply(0.65);
        c2 = c2.lerp_to_gamma(colour::IDLE(), 0.7).gamma_multiply(0.65);
    }

    let center = rect.center();
    let globe_r = side * 0.5 * orb::INSET;
    let dynamic = animate && ui.style().animation_time > f32::EPSILON;
    let p = ui.painter();
    let paint = |spin: f32, dim: f32, light: &dyn Fn(&orb::Dot) -> f32| {
        orb::paint_lit(p, center, globe_r, side, (c1, c2), spin, TILT, dim, light);
    };
    match presence {
        Presence::Working if dynamic => {
            let t = spin_phase(ui, ORBIT_PERIOD) / TAU;
            orb::orbits(p, center, globe_r, side, c2, t, TILT, false);
            paint(spin_phase(ui, SPIN_PERIOD), 1.0, &|_| 0.0);
            orb::orbits(p, center, globe_r, side, c2, t, TILT, true);
            keep_moving(ui, rect);
        }
        Presence::Planning if dynamic => {
            let phase = spin_phase(ui, WEAVE_PERIOD);
            paint(spin_phase(ui, WEAVE_SPIN_PERIOD), orb::PATTERN_DIM, &|d| orb::plait(d, phase));
            keep_moving(ui, rect);
        }
        Presence::NeedsInput if dynamic => {
            let phase = spin_phase(ui, LISTEN_PERIOD) / TAU;
            let (spin, _) = still_phase(seed);
            paint(spin, orb::PATTERN_DIM, &|d| orb::listen(d, phase));
            keep_moving(ui, rect);
        }
        Presence::Waiting if dynamic => {
            let now = ui.input(|i| i.time);
            let spin = spin_phase(ui, CONNECT_SPIN_PERIOD);
            // Too small for lines to read: a meridian scan says "reaching out"
            // at inline sizes instead.
            if side < SM {
                orb::paint(p, center, globe_r, side, (c1, c2), spin, TILT, Some(0.0));
            } else {
                // The sphere steps back so the figure drawn over it reads.
                paint(spin, orb::PATTERN_DIM + 0.1, &|_| 0.0);
                let cycle = (now / CONNECT_PERIOD).floor();
                let t = ((now / CONNECT_PERIOD) - cycle) as f32;
                // The longitude facing the viewer halfway through this cycle,
                // so the figure turns across the middle of the face rather
                // than drifting off one side of it.
                let mid = (((cycle + 0.5) * CONNECT_PERIOD / CONNECT_SPIN_PERIOD).rem_euclid(1.0) * TAU as f64) as f32;
                let dots = orb::project(orb::dot_count(side), spin, TILT);
                let stars = orb::stars(&dots, mid + FRAC_PI_2);
                orb::constellation(p, center, globe_r, side, c2, &dots, &stars, t);
            }
            keep_moving(ui, rect);
        }
        // Idle never asks for its own frame — "the page sleeps unless the
        // agent is working" is load-bearing elsewhere. At MD and up it still
        // reads the clock, so it drifts a little across whatever repaints the
        // rest of the page causes anyway; below that it would only ever be
        // caught mid-turn by accident, so it takes the fixed still frame.
        Presence::Idle if dynamic && side >= MD => paint(spin_phase(ui, SPIN_PERIOD), 1.0, &|_| 0.0),
        // Still frames: reduced motion, the second copy of an agent on a
        // page, and offline. Each still frame keeps a trace of its state so
        // it is not mistaken for idle.
        _ => {
            let (spin, tilt) = still_phase(seed);
            let (dim, light): (f32, &dyn Fn(&orb::Dot) -> f32) = match presence {
                Presence::Planning => (orb::PATTERN_DIM, &|d| orb::plait(d, 0.0)),
                Presence::NeedsInput => (orb::PATTERN_DIM, &|d| orb::listen(d, 0.25)),
                _ => (1.0, &|_| 0.0),
            };
            orb::paint_lit(p, center, globe_r, side, (c1, c2), spin, tilt, dim, light);
            if presence == Presence::Working {
                orb::orbits(p, center, globe_r, side, c2, 0.15, tilt, true);
            }
        }
    }
    orb::hairline(p, center, globe_r, c1);

    if presence == Presence::NeedsInput {
        let rad = (side * 0.15).clamp(3.0, 5.0);
        let c = rect.right_top() + vec2(-rad * 0.3, rad * 0.3);
        p.circle_filled(c, rad + 1.5, colour::CANVAS());
        p.circle_filled(c, rad, colour::ASK());
    }
    response.on_hover_text(label)
}

/// The owner's two tints, deepened on the light palette: they are pastels
/// tuned for the dark canvas and wash out on a light one.
fn tints(seed: &str) -> (Color32, Color32) {
    let (c1, c2) = avatar::tint_pair(seed);
    if colour::is_light() {
        let ink = colour::TEXT();
        (c1.lerp_to_gamma(ink, 0.3), c2.lerp_to_gamma(ink, 0.3))
    } else {
        (c1, c2)
    }
}

/// A continuous turn, in radians, bounded to `[0, TAU)` so it never loses
/// precision over a long session the way an ever-growing angle would.
fn spin_phase(ui: &Ui, period: f64) -> f32 {
    (((ui.input(|i| i.time) / period).rem_euclid(1.0)) * TAU as f64) as f32
}

/// A fixed spin and tilt for a globe that isn't turning — a small per-seed
/// offset so a list of still agents doesn't read as one shape repeated, the
/// way distinct hues already keep a row of initials discs from doing.
fn still_phase(seed: &str) -> (f32, f32) {
    let h = seed.bytes().fold(2166136261u32, |acc, b| (acc ^ b as u32).wrapping_mul(16777619));
    let spin = (h % 1000) as f32 / 1000.0 * TAU;
    let tilt = 0.32 + ((h / 1000) % 100) as f32 / 100.0 * 0.22;
    (spin, tilt)
}

/// Where the now-line spinner's clock is, 0→1 through a turn, or `None` with
/// motion off.
fn clock(ui: &Ui) -> Option<f32> {
    if ui.style().animation_time <= f32::EPSILON {
        return None;
    }
    Some(((ui.input(|i| i.time) % PERIOD) / PERIOD) as f32)
}

/// Ask for the next frame of a moving shape — only while it can be seen.
fn keep_moving(ui: &Ui, rect: Rect) {
    if ui.is_rect_visible(rect) {
        ui.ctx().request_repaint_after(TICK);
    }
}

/// The now line's mark: a short arc turning on a faint circle, in step with
/// the ring on the same page. Still, it is a dot.
pub fn spinner(ui: &mut Ui, side: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let c = rect.center();
    let rad = side * 0.34;
    let p = ui.painter();
    let Some(t) = clock(ui) else {
        p.circle_filled(c, rad * 0.6, colour::INFO());
        return response;
    };
    p.circle_stroke(c, rad, Stroke::new(1.4, colour::INFO().gamma_multiply(0.2)));
    let start = t * TAU - FRAC_PI_2;
    let arc: Vec<Pos2> = (0..=10).map(|i| c + Vec2::angled(start + i as f32 / 10.0 * FRAC_PI_2 * 1.2) * rad).collect();
    p.add(egui::Shape::line(arc, Stroke::new(1.4, colour::INFO())));
    keep_moving(ui, rect);
    response
}

// ------------------------------------------------------------------ stepper

/// One stage of a stepper: its name, and when it was reached, for the hover.
pub struct Step {
    pub label: String,
    pub when: Option<String>,
}

const NODE: f32 = 14.0;
const LINK_W: f32 = 20.0;

/// Stages in a row joined by hairlines: past ones ticked, the current one
/// ringed in `tone` with its name in full ink, the rest hollow and faint.
/// `complete` ticks the current one too, in green — the end was reached.
pub fn stepper(ui: &mut Ui, key: &str, steps: &[Step], current: usize, complete: bool, tone: Color32) {
    let ctx = ui.ctx().clone();
    let id = egui::Id::new(("stepper", key));
    let now = ctx.input(|i| i.time);
    let seen = ctx.data(|d| d.get_temp::<(usize, bool, u64)>(id));
    let pass = ctx.cumulative_pass_nr();
    let mut moment = ctx.data(|d| d.get_temp::<(usize, bool, f64)>(id.with("moment")));
    if let Some((was_at, was_done, last_pass)) = seen {
        let advanced = current > was_at || (complete && !was_done);
        if advanced && last_pass + 1 >= pass && !motion::still(&ctx) {
            let fired = (current, complete && !was_done, now);
            moment = Some(fired);
            ctx.data_mut(|d| d.insert_temp(id.with("moment"), fired));
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, (current, complete, pass)));
    let age = moment.map(|(_, _, at)| (now - at) as f32).filter(|a| *a < 0.8);
    if age.is_some() {
        ctx.request_repaint();
    }
    let finishing = moment.is_some_and(|(_, done, _)| done) && age.is_some();
    let moment_at = moment.map(|(at, _, _)| at);
    let moment_done = moment.is_some_and(|(_, done, _)| done);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::SM;
        for (i, step) in steps.iter().enumerate() {
            let done = i < current || (complete && i == current);
            let now = i == current && !complete;
            let (font, ink) = if now {
                (egui::FontId::new(text::SMALL, egui::FontFamily::Name(theme::SEMIBOLD.into())), colour::TEXT())
            } else if done {
                (egui::FontId::proportional(text::SMALL), colour::TEXT_2())
            } else {
                (egui::FontId::proportional(text::SMALL), colour::TEXT_FAINT())
            };
            let galley = ui.painter().layout_no_wrap(step.label.clone(), font, ink);
            let (rect, response) = ui.allocate_exact_size(
                vec2(NODE + space::XS + galley.size().x, NODE.max(galley.size().y)),
                Sense::hover(),
            );
            let state = if done { "done" } else if now { "current" } else { "next" };
            let name = format!("{}: {state}", step.label);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &name));

            let c = pos2(rect.left() + NODE / 2.0, rect.center().y);
            let p = ui.painter();
            let fresh_age = age.filter(|_| moment_at == Some(i));
            let pop = fresh_age.map_or(1.0, |a| 0.6 + 0.4 * egui::emath::easing::back_out(((a - 0.20) / 0.32).clamp(0.0, 1.0)));
            if done {
                let (fill, mark) = if complete && i == current {
                    (colour::OK_BG(), colour::OK())
                } else {
                    (colour::SURFACE_ACTIVE(), colour::TEXT_2())
                };
                if let Some(a) = fresh_age.filter(|a| finishing && *a >= 0.30) {
                    let b = motion::ease_out(((a - 0.30) / 0.45).clamp(0.0, 1.0));
                    p.circle_stroke(c, NODE / 2.0 + (NODE * 1.6 - NODE / 2.0) * b, Stroke::new(1.5, colour::OK().gamma_multiply(0.6 * (1.0 - b))));
                    for k in 0..8 {
                        let angle = (k as f32) * std::f32::consts::FRAC_PI_4 + std::f32::consts::FRAC_PI_8;
                        let spark = if k % 2 == 0 { colour::OK() } else { colour::ACCENT() };
                        p.circle_filled(c + Vec2::angled(angle) * (NODE * (0.6 + 0.9 * b)), 1.6 * (1.0 - b), spark);
                    }
                }
                p.circle_filled(c, NODE / 2.0 * pop, fill);
                match fresh_age.filter(|_| finishing) {
                    Some(a) => glyph::tick_partial(p, c, NODE * 0.62, mark, motion::ease_out(((a - 0.30) / 0.24).clamp(0.0, 1.0))),
                    None => glyph::tick(p, c, NODE * 0.62, mark),
                }
            } else if now {
                p.circle_stroke(c, (NODE / 2.0 - 0.75) * pop, Stroke::new(1.5, tone));
                p.circle_filled(c, NODE * 0.2 * pop, tone);
            } else {
                p.circle_stroke(c, NODE / 2.0 - 0.5, Stroke::new(1.0, colour::LINE_STRONG()));
            }
            p.galley(pos2(rect.left() + NODE + space::XS, rect.center().y - galley.size().y / 2.0), galley, ink);
            if let Some(when) = &step.when {
                response.on_hover_text(when);
            }

            if i + 1 < steps.len() {
                let (link, _) = ui.allocate_exact_size(vec2(LINK_W, NODE), Sense::hover());
                let ink = if i < current { colour::LINE_STRONG() } else { colour::LINE() };
                let drawing = age.filter(|_| !moment_done && moment_at == Some(i + 1));
                match drawing {
                    Some(a) => {
                        let reach = link.left() + link.width() * motion::ease_in_out((a / 0.30).clamp(0.0, 1.0));
                        ui.painter().hline(link.x_range(), link.center().y, Stroke::new(1.0, colour::LINE()));
                        ui.painter().hline(link.left()..=reach, link.center().y, Stroke::new(1.0, colour::LINE_STRONG()));
                    }
                    None => {
                        ui.painter().hline(link.x_range(), link.center().y, Stroke::new(1.0, ink));
                    }
                }
            }
        }
    });
}

// ------------------------------------------------------------------- pieces

/// A placeholder block where content is on its way: a still shape of roughly
/// the right size, so the page does not jump when it lands.
pub fn skeleton(ui: &mut Ui, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width.min(ui.available_width()), height), Sense::hover());
    ui.painter().rect_filled(rect, radius::SM as f32, colour::SURFACE_HOVER());
}

/// Fourteen days of activity as tiny bars, oldest first. An empty day is a
/// stub, so a quiet fortnight still reads as a fortnight.
pub fn activity(ui: &mut Ui, days: &[f32]) -> Response {
    let (bar, gap, h) = (4.0, 2.0, 16.0);
    let width = days.len() as f32 * (bar + gap) - gap;
    let (rect, response) = ui.allocate_exact_size(vec2(width.max(0.0), h), Sense::hover());
    let total: f32 = days.iter().sum();
    let words = format!("{} updates in the last {} days", total as i64, days.len());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, &words));
    let peak = days.iter().copied().fold(1.0_f32, f32::max);
    let p = ui.painter();
    for (i, v) in days.iter().enumerate() {
        let x = rect.left() + i as f32 * (bar + gap);
        let (hh, ink) = if *v > 0.0 { ((v / peak * h).max(3.0), colour::AGENT().gamma_multiply(0.85)) } else { (2.0, colour::LINE_STRONG()) };
        p.rect_filled(Rect::from_min_size(pos2(x, rect.bottom() - hh), vec2(bar, hh)), 1.0, ink);
    }
    response.on_hover_text(words)
}

/// One line of a checklist: a painted tick, cross or dash, then what it is.
/// `None` is "not reported" — an older agent kit that says nothing about it.
pub fn check(ui: &mut Ui, label: &str, ok: Option<bool>, detail: &str) -> Response {
    let (mark, ink) = match ok {
        Some(true) => (1, colour::OK()),
        Some(false) => (2, colour::DANGER()),
        None => (0, colour::TEXT_FAINT()),
    };
    let r = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(text::BODY), Sense::hover());
            let p = ui.painter();
            match mark {
                1 => glyph::tick(p, rect.center(), rect.width() * 0.8, ink),
                2 => glyph::cross(p, rect.center(), rect.width(), ink),
                _ => glyph::dash(p, rect.center(), rect.width(), ink),
            }
            ui.label(RichText::new(label).size(text::SMALL).color(if ok.is_some() { colour::TEXT_2() } else { colour::TEXT_MUTED() }));
            if !detail.is_empty() {
                ui.label(RichText::new(detail).size(text::SMALL).color(colour::TEXT_MUTED()));
            }
        })
        .response;
    let state = match ok {
        Some(true) => "yes",
        Some(false) => "no",
        None => "not reported",
    };
    let name = format!("{label}: {state}");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &name));
    r
}

pub const PRIVATE: &str = "Only you can see this";

pub fn private_label(ui: &mut Ui) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(text::CAPTION + 1.0), Sense::hover());
    glyph::lock(ui.painter(), rect.center(), rect.width(), colour::TEXT_MUTED());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, PRIVATE));
    response.on_hover_text(PRIVATE);
}

/// A row that opens and closes what is under it: an eased caret, a label, a
/// count. Keyboard-operable; says whether it is open.
pub fn disclosure(ui: &mut Ui, id: egui::Id, label: &str, count: Option<usize>, open: &mut bool) -> Response {
    let font = egui::FontId::new(text::SMALL, egui::FontFamily::Name(theme::MEDIUM.into()));
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, colour::TEXT_MUTED());
    let count_g = count.map(|n| {
        ui.painter().layout_no_wrap(n.to_string(), egui::FontId::proportional(text::SMALL), colour::TEXT_FAINT())
    });
    let w = space::LG + galley.size().x + count_g.as_ref().map_or(0.0, |g| space::XS + g.size().x) + space::SM;
    let (rect, response) = ui.allocate_exact_size(vec2(w, size::CONTROL), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, *open, label));
    let response = motion::operable(ui, response, radius::SM as f32);
    if response.clicked() {
        *open = !*open;
    }
    let hot = response.hovered() || response.has_focus();
    let ink = if hot { colour::TEXT() } else { colour::TEXT_MUTED() };
    let turn = motion::to(ui, id.with("caret"), *open, motion::FAST);
    let p = ui.painter();
    glyph::caret(p, pos2(rect.left() + space::XS + 4.0, rect.center().y), text::SMALL, turn, ink);
    let x = rect.left() + space::LG;
    p.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley.clone(), ink);
    if let Some(g) = count_g {
        p.galley(pos2(x + galley.size().x + space::XS, rect.center().y - g.size().y / 2.0), g, colour::TEXT_FAINT());
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_reads_state_and_silence() {
        let now = Utc::now().to_rfc3339();
        let old = (Utc::now() - chrono::Duration::minutes(30)).to_rfc3339();
        assert_eq!(Presence::of("working", Some(&now)), Presence::Working);
        assert_eq!(Presence::of("acknowledged", Some(&now)), Presence::Planning);
        assert_eq!(Presence::of("working", Some(&old)), Presence::Offline);
        assert_eq!(Presence::of("needs_input", Some(&old)), Presence::NeedsInput);
        assert_eq!(Presence::of("in_review", Some(&now)), Presence::Idle);
        assert_eq!(Presence::of("working", None), Presence::Offline);
    }
}
