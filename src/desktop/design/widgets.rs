//! The component layer.
//!
//! egui has no shadcn, so this is ours. Every widget here takes tokens and
//! nothing else — no view should be reaching for a raw colour or a bare number.

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Color32, Response, RichText, Sense, Ui, Vec2};

use super::tokens::{colour, pad, radius, size, space, text};

// ---------------------------------------------------------------- text

pub fn title(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(text::TITLE).color(colour::TEXT()));
}

pub fn heading(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(text::HEADING).color(colour::TEXT()));
}

/// A task title in a row: takes the flexible slot and truncates rather than
/// running through whatever follows it.
///
/// egui's default wrap mode in a horizontal layout is `Extend`, so a plain
/// label lets a long title overrun its trailing column and leaves the
/// right-aligned group with no width to lay out in. Every list row in the app
/// had this; the mockup's `.t{overflow:hidden;text-overflow:ellipsis}` was the
/// contract and nothing implemented it.
pub fn row_title(ui: &mut Ui, s: &str, reserve_trailing: f32) {
    let available = (ui.available_width() - reserve_trailing).max(size::ROW);
    ui.add_sized(
        [available, size::ROW],
        egui::Label::new(RichText::new(s).size(text::BODY).color(colour::TEXT()))
            .truncate()
            .halign(egui::Align::LEFT),
    );
}

pub fn body(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(text::BODY).color(colour::TEXT()));
}

pub fn muted(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(text::SMALL).color(colour::TEXT_MUTED()));
}

/// A monospaced caption: a server URL, an ordinal, anything where the glyphs
/// should line up. Both the sign-in screen and the board hand-painted this.
pub fn mono_caption(ui: &mut Ui, s: &str) {
    ui.label(
        RichText::new(s)
            .monospace()
            .size(text::CAPTION)
            .color(colour::TEXT_FAINT()),
    );
}

pub fn caption(ui: &mut Ui, s: &str) {
    caption_label(ui, s);
}

fn caption_label(ui: &mut Ui, s: &str) -> Response {
    ui.label(RichText::new(s).size(text::CAPTION).color(colour::TEXT_MUTED()))
}

/// A shortened id, monospaced, full value on hover. Full uuids are noise on
/// screen but people still need to copy them.
pub fn id(ui: &mut Ui, value: &str) -> Response {
    let short = value.get(..8).unwrap_or(value);
    let response = ui.add(
        egui::Label::new(RichText::new(short).monospace().size(text::CAPTION).color(colour::TEXT_FAINT()))
            .selectable(false)
            .sense(Sense::click()),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Copy ID {value}")));
    let response = super::motion::operable_sm(ui, response)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{value}\nClick to copy"));
    if response.clicked() {
        ui.ctx().copy_text(value.to_owned());
        toast(ui.ctx(), "ID copied.", false);
    }
    response
}

// ---------------------------------------------------------------- status

/// One line, ellipsised rather than wrapped. A label that grows a second line
/// breaks the height every control on its row agreed to.
pub fn truncated(
    ui: &Ui,
    label: &str,
    font: egui::FontId,
    ink: Color32,
    max_w: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w);
    ui.painter().layout_job(job)
}

/// A filled dot. The densest possible way to show state — used in list rows
/// where a pill would be too loud repeated forty times.
pub fn dot(ui: &mut Ui, c: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size::DOT), Sense::hover());
    ui.painter().circle_filled(rect.center(), size::DOT / 2.0 - 0.5, c);
}

/// The agent mark: a tiny still dotted globe, painted — the UI font has no
/// glyph for it, and one shape everywhere is what lets "an agent holds this"
/// read at a glance in a table, a rail and a thread alike. Unlike the full
/// avatar it has no seed to draw a gradient from, so it is one flat tint.
pub fn agent_mark(ui: &mut Ui, side: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    paint_agent_mark(ui.painter(), rect, colour::AGENT());
    response
}

pub fn paint_agent_mark(p: &egui::Painter, rect: egui::Rect, ink: Color32) {
    let center = rect.center();
    let radius = rect.width() * 0.5 * super::orb::INSET;
    super::orb::paint(p, center, radius, rect.width(), (ink, ink), 0.6, 0.4, None);
    super::orb::hairline(p, center, radius, ink);
}

/// A tinted pill. For one-off state, not for every row.
pub fn pill(ui: &mut Ui, label: &str, c: Color32) {
    let pad = Vec2::new(space::SM, space::XXS);
    let galley = truncated(
        ui,
        label,
        egui::FontId::proportional(text::CAPTION),
        c,
        (ui.available_width() - pad.x * 2.0).max(size::DOT * 4.0),
    );
    let (rect, _) = ui.allocate_exact_size(galley.size() + pad * 2.0, Sense::hover());
    ui.painter()
        .rect_filled(rect, radius::SM as f32, c.gamma_multiply(0.10));
    ui.painter().galley(rect.min + pad, galley, c);
}

/// The discipline column. Fixed width and monospaced so the titles beside it
/// line up down the page; quiet, because it appears on every single row.
pub fn discipline(ui: &mut Ui, value: &str) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(super::tokens::DISCIPLINE_W, size::ROW),
        Sense::hover(),
    );
    if value.is_empty() {
        return;
    }
    let ink = super::tokens::discipline_colour(value);
    let galley = truncated(ui, value, egui::FontId::monospace(text::CAPTION), ink, rect.width());
    ui.painter().galley(
        egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
}

/// "waiting on X" — what a blocked row says instead of a status.
///
/// A blocked task is not in a *state*, it is in a *relationship*, and naming
/// the thing it waits on is what makes the row actionable. A "blocked" pill
/// tells you to go and find out; this tells you.
pub fn blocked_by(ui: &mut Ui, what: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(format!("\u{2933} waiting on \u{201c}{what}\u{201d}"))
                .size(text::SMALL)
                .color(colour::TEXT_FAINT()),
        )
        .truncate(),
    );
}

/// A hairline progress track. Used for phase and discipline completion.
///
/// Two points tall with fully rounded caps: at this weight the bar is a rule
/// that happens to be coloured, so a page can carry four of them without any
/// one reading as a component. The track is `LINE` rather than `INSET` — a
/// well needs depth, a rule needs only to be visible.
pub fn progress(ui: &mut Ui, fraction: f32, width: f32, tint: Color32) {
    let h = space::XXS;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, h / 2.0, colour::LINE());
    let f = fraction.clamp(0.0, 1.0);
    if f > 0.0 {
        // Floored at the cap diameter: below it a rounded rect paints as a
        // lens, and one task done out of two hundred should still be a mark.
        let filled = Vec2::new((rect.width() * f).max(h), h);
        p.rect_filled(egui::Rect::from_min_size(rect.min, filled), h / 2.0, tint);
    }
}

// ---------------------------------------------------------------- surfaces

/// The glass edge: one even hairline all round, brighter on hover. No lit top
/// rim; it read as a stray border on every card.
pub fn glass_edge(ui: &Ui, rect: egui::Rect, r: f32, hovered: bool) {
    let tone = if hovered { colour::EDGE_MID_HOVER() } else { colour::EDGE_MID() };
    ui.painter().rect_stroke(rect, r, egui::Stroke::new(1.0, tone), egui::StrokeKind::Inside);
}

/// A glass card. Translucent, so the sidebar wash shows through, with a
/// hairline edge doing the work a shadow would do elsewhere.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    glass_panel(ui, false, add)
}

/// A glass card that responds to the pointer. Hover lifts the fill a little
/// and brightens the rim — felt, not announced.
pub fn glass_panel<R>(
    ui: &mut Ui,
    hovered: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let fill = if hovered { colour::GLASS_HOVER() } else { colour::GLASS() };
    let out = egui::Frame::new()
        .fill(fill)
        .corner_radius(radius::MD)
        .inner_margin(egui::Margin::symmetric(pad::CARD.0 as i8, pad::CARD.1 as i8))
        .show(ui, add);

    glass_edge(ui, out.response.rect, radius::MD as f32, hovered);
    out
}

/// A glass card holding a list of `row`s. Tighter than `card`, because rows
/// already pad themselves and a prose card's margin double-indents them. Both
/// page agents hit this gap independently, which is how it earned a token.
pub fn card_list<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let out = egui::Frame::new()
        .fill(colour::GLASS())
        .corner_radius(radius::MD)
        .inner_margin(egui::Margin::symmetric(pad::LIST.0 as i8, pad::LIST.1 as i8))
        .show(ui, add);
    glass_edge(ui, out.response.rect, radius::MD as f32, false);
    out
}

/// A card whose whole surface is clickable, hover included.
pub fn card_button<R>(
    ui: &mut Ui,
    add: impl FnOnce(&mut Ui) -> R,
) -> (Response, R) {
    let id = ui.next_auto_id();
    // Hover state comes from the previous frame: we must know it before
    // painting, but the rect only exists after. One frame of lag is invisible.
    let hovered = ui.ctx().data(|d| d.get_temp::<bool>(id).unwrap_or(false));

    let out = glass_panel(ui, hovered, add);
    let response =
        super::motion::operable(ui, out.response.interact(egui::Sense::click()), radius::MD as f32);

    ui.ctx().data_mut(|d| d.insert_temp(id, response.hovered()));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (response, out.inner)
}

/// A vertical gradient. egui has no gradient primitive, so this is a two-
/// triangle mesh with per-vertex colour.
pub fn gradient_v(ui: &Ui, rect: egui::Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// A row with a coloured spine down its left edge — used to mark a row as
/// delegated to an agent. Restored as a widget after the board port dropped it
/// for being hand-painted geometry: the signal was worth keeping, the literals
/// were not. Delegated work should be visible in a scan, not read for.
pub fn row_marked<R>(ui: &mut Ui, spine: Color32, add: impl FnOnce(&mut Ui) -> R) -> Response {
    let top = ui.cursor().top();
    let response = row(ui, add);
    let rect = egui::Rect::from_min_size(
        egui::pos2(response.rect.left(), top),
        egui::vec2(space::XXS, response.rect.height()),
    );
    ui.painter().rect_filled(rect, radius::SM as f32, spine);
    response
}

/// A clickable list row of fixed height, so columns align down the page.
/// Hover tints the background rather than moving anything.
pub fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> Response {
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, size::ROW), Sense::click());
    let response = super::motion::operable(ui, response, radius::SM as f32);

    // Eased rather than snapped: a row that lights up instantly on every
    // pointer move reads as flicker when you drag down a long list.
    let tint = super::motion::hover_fill(
        ui,
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
        Color32::TRANSPARENT,
        colour::SURFACE_HOVER(),
    );
    if tint != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, radius::SM as f32, tint);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(space::SM, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    add(&mut inner);

    response
}

// ---------------------------------------------------------------- controls

pub fn popover(ctx: &egui::Context, id: impl egui::AsId, width: f32, add: impl FnOnce(&mut egui::Ui)) -> Popover {
    let id = egui::Id::new(id);
    let pass = ctx.cumulative_pass_nr();
    let fallback = ctx.content_rect().center() - egui::vec2(width / 2.0, 80.0);
    let pointer = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(fallback);
    let (at, fresh) = match ctx.data(|d| d.get_temp::<(egui::Pos2, u64)>(id)) {
        Some((at, last)) if last + 1 >= pass => (at, false),
        _ => (pointer, true),
    };
    ctx.data_mut(|d| d.insert_temp(id, (at, pass)));
    let area = egui::Area::new(id.with("area"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .constrain_to(ctx.content_rect().shrink(space::LG))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(colour::SURFACE())
                .stroke(egui::Stroke::new(1.0, colour::LINE_STRONG()))
                .corner_radius(radius::LG)
                .inner_margin(egui::Margin::same(space::LG as i8))
                .shadow(ui.style().visuals.popup_shadow)
                .show(ui, |ui| {
                    ui.set_width(width);
                    add(ui);
                });
        });
    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    Popover { close: escape || (!fresh && area.response.clicked_elsewhere()) }
}

pub struct Popover {
    close: bool,
}

impl Popover {
    pub fn should_close(&self) -> bool {
        self.close
    }
}

// ---------------------------------------------------------------- buttons
//
// One implementation, five variants. They all allocate, read their own hover
// and press state, then paint ONCE.
//
// The previous `link` painted its label, then painted it again in a brighter
// colour on hover — two overlapping draws that read as doubled, smeared text.
// Deciding the colour before painting, rather than layering a second pass on
// top, is the whole fix and the reason this is one function.

/// How loud a button is. Exactly one `Primary` per screen: if two things are
/// filled, the eye has nowhere to land.
#[derive(Clone, Copy, PartialEq)]
pub enum Emphasis {
    /// Filled accent. The single most likely action.
    Primary,
    /// Outlined. Everything else that is a real action.
    Secondary,
    /// Outlined in danger. Destructive, available but not urged.
    Danger,
    /// No border, no fill. Tertiary navigation.
    Ghost,
    /// Text only, small. "Back", "Sign out".
    Link,
}

/// The button. Prefer the named wrappers below; reach for this when you need
/// an icon or a non-default size.
pub fn button(ui: &mut Ui, label: &str, emphasis: Emphasis, enabled: bool) -> Response {
    button_with(ui, None, label, "", emphasis, enabled)
}

/// A button with a leading icon glyph.
pub fn icon_button(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    emphasis: Emphasis,
    enabled: bool,
) -> Response {
    button_with(ui, Some(icon), label, "", emphasis, enabled)
}

/// A page's main action: filled, with its icon, and the key that does the
/// same thing set into the button itself — the one place the shortcut is
/// guaranteed to be seen. One per screen.
pub fn cta(ui: &mut Ui, icon: &str, label: &str, keys: &str) -> Response {
    button_with(ui, Some(icon), label, keys, Emphasis::Primary, true)
}

pub fn keyed(ui: &mut Ui, label: &str, keys: &str, emphasis: Emphasis, enabled: bool) -> Response {
    button_with(ui, None, label, keys, emphasis, enabled)
}

fn button_with(
    ui: &mut Ui,
    icon: Option<&str>,
    label: &str,
    keys: &str,
    emphasis: Emphasis,
    enabled: bool,
) -> Response {
    let small = emphasis == Emphasis::Link;
    let font = egui::FontId::proportional(if small { text::SMALL } else { text::BODY });

    let galley = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), colour::TEXT());
    let icon_w = if icon.is_some() { size::ICON_COL } else { 0.0 };
    // A link has no box, so it has no padding to sit inside: any inset here
    // pushes its text off the column every neighbouring value starts on.
    let (px, _) = if small { (0.0, 0.0) } else { pad::BUTTON };
    let height = if small { size::CONTROL - space::SM } else { size::CONTROL };
    let key_font = egui::FontId::proportional(text::CAPTION);
    let key_galley = (!keys.is_empty())
        .then(|| ui.painter().layout_no_wrap(keys.to_owned(), key_font, colour::TEXT()));
    let key_w = key_galley.as_ref().map_or(0.0, |g| (g.size().x + space::SM).max(KEY_MIN) + space::SM);
    let width = galley.size().x + icon_w + key_w + px * 2.0;

    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    // Painted by hand, so it names itself for the accessibility tree: a
    // screen reader, and a test that clicks a button by its label.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    // Keyboard operability, applied once here rather than at every call site.
    let response = if enabled {
        super::motion::operable(ui, response, radius::SM as f32)
    } else {
        response
    };

    let hovered = enabled && (response.hovered() || response.has_focus());
    let pressed = enabled && response.is_pointer_button_down_on();
    let press = super::motion::toward(
        ui.ctx(),
        response.id.with("press"),
        if pressed { 1.0 } else { 0.0 },
        if pressed { 0.10 } else { 0.16 },
        super::motion::ease_out,
    );
    let face = rect.shrink2(rect.size() * 0.015 * press);

    // Every colour decided here, before a single draw call.
    let (fill, stroke, fg) = match (emphasis, enabled) {
        (Emphasis::Primary, false) => (colour::ACCENT_SOFT(), Color32::TRANSPARENT, colour::TEXT_FAINT()),
        (Emphasis::Secondary | Emphasis::Danger, false) => (Color32::TRANSPARENT, colour::LINE_SOFT(), colour::TEXT_FAINT()),
        (_, false) => (Color32::TRANSPARENT, Color32::TRANSPARENT, colour::TEXT_FAINT()),
        (Emphasis::Primary, _) => {
            let f = if pressed {
                colour::ACCENT().lerp_to_gamma(Color32::BLACK, 0.14)
            } else if hovered {
                colour::ACCENT_HOVER()
            } else {
                colour::ACCENT()
            };
            (f, Color32::TRANSPARENT, colour::ON_ACCENT())
        }
        (Emphasis::Secondary, _) => (
            if pressed {
                colour::GLASS_ACTIVE()
            } else if hovered {
                colour::GLASS_HOVER()
            } else {
                colour::GLASS()
            },
            if hovered { colour::EDGE_HI_HOVER() } else { colour::EDGE_MID() },
            colour::TEXT(),
        ),
        (Emphasis::Danger, _) => (
            if hovered { colour::DANGER().gamma_multiply(0.14) } else { Color32::TRANSPARENT },
            colour::DANGER().gamma_multiply(if hovered { 0.75 } else { 0.42 }),
            colour::DANGER(),
        ),
        (Emphasis::Ghost, _) => (
            if hovered { colour::GLASS_HOVER() } else { Color32::TRANSPARENT },
            Color32::TRANSPARENT,
            if hovered { colour::TEXT() } else { colour::TEXT_MUTED() },
        ),
        (Emphasis::Link, _) => (
            Color32::TRANSPARENT,
            Color32::TRANSPARENT,
            if hovered { colour::TEXT() } else { colour::TEXT_MUTED() },
        ),
    };

    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.rect_filled(face, radius::SM as f32, fill);
    }
    if stroke != Color32::TRANSPARENT {
        p.rect_stroke(
            face,
            radius::SM as f32,
            egui::Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
    }

    let mut x = rect.left() + px;
    if let Some(glyph) = icon {
        p.text(
            egui::pos2(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            glyph,
            egui::FontId::proportional(text::HEADING),
            fg,
        );
        x += icon_w;
    }
    // One draw, one colour. No second pass on hover.
    p.text(
        egui::pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    if let Some(g) = key_galley {
        // The key sits in a chip of the button's own ink at low alpha, so it
        // reads on any accent in either palette.
        let w = (g.size().x + space::SM).max(KEY_MIN);
        let chip = egui::Rect::from_center_size(
            egui::pos2(rect.right() - px - w / 2.0, rect.center().y),
            Vec2::new(w, KEY_H),
        );
        p.rect_filled(chip, radius::SM as f32 - 1.0, fg.gamma_multiply(0.16));
        p.galley(chip.center() - g.size() / 2.0, g, fg);
    }

    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// A key hint inside a button: square for one key, wider for a chord.
const KEY_MIN: f32 = 16.0;
const KEY_H: f32 = 16.0;

pub fn primary(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    button(ui, label, Emphasis::Primary, enabled)
}

pub fn secondary(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    button(ui, label, Emphasis::Secondary, enabled)
}

pub fn danger(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    button(ui, label, Emphasis::Danger, enabled)
}

/// No border, no fill until hovered. For toolbar-ish actions.
pub fn ghost(ui: &mut Ui, label: &str) -> Response {
    button(ui, label, Emphasis::Ghost, true)
}

/// Text only. Brightens on hover; it does not recolour and it does not
/// redraw itself on top of itself.
pub fn link(ui: &mut Ui, label: &str) -> Response {
    button(ui, label, Emphasis::Link, true)
}

/// A switch: a painted track and knob, then its label and a quieter line on
/// what it means. The whole row is the target; Space or Enter flips it once
/// Tab has reached it. The knob eases across in `motion::FAST`, and simply
/// jumps with reduced motion.
pub fn switch(ui: &mut Ui, label: &str, detail: &str, on: &mut bool) -> Response {
    const TRACK: Vec2 = Vec2::new(30.0, 18.0);
    let font = egui::FontId::proportional(text::BODY);
    let title = ui.painter().layout_no_wrap(label.to_owned(), font, colour::TEXT());
    let text_w = ui.available_width() - TRACK.x - space::MD;
    let note = (!detail.is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::simple(
            detail.to_owned(),
            egui::FontId::proportional(text::SMALL),
            colour::TEXT_MUTED(),
            text_w,
        );
        job.wrap.max_width = text_w;
        ui.painter().layout_job(job)
    });
    let h = title.size().y + note.as_ref().map_or(0.0, |g| space::XXS + g.size().y);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), h.max(TRACK.y)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *on, label));
    let response = super::motion::operable(ui, response, radius::SM as f32);
    if response.clicked() {
        *on = !*on;
    }
    let hot = response.hovered() || response.has_focus();
    let t = super::motion::to(ui, response.id.with("knob"), *on, super::motion::FAST);
    let track = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.top() + (title.size().y - TRACK.y) / 2.0),
        TRACK,
    );
    let p = ui.painter();
    let off_fill = if hot { colour::LINE_STRONG() } else { colour::LINE() };
    p.rect_filled(track, radius::PILL as f32, off_fill.lerp_to_gamma(colour::ACCENT(), t));
    let r = TRACK.y / 2.0 - 2.0;
    let x = egui::lerp(track.left() + 2.0 + r..=track.right() - 2.0 - r, t);
    p.circle_filled(egui::pos2(x, track.center().y), r, colour::TEXT().lerp_to_gamma(colour::ON_ACCENT(), t));
    let x = track.right() + space::MD;
    p.galley(egui::pos2(x, rect.top()), title, colour::TEXT());
    if let Some(g) = note {
        p.galley(egui::pos2(x, rect.top() + h - g.size().y), g, colour::TEXT_MUTED());
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// A labelled input. The label sits above in caption type, which keeps forms
/// scannable without a second column.
///
/// `hint` is the placeholder shown while empty; pass `""` for none. It is a
/// required argument rather than a builder because the first port of this
/// widget silently dropped every placeholder in the sign-in form — an example
/// address and a sample setup code — and nobody noticed until the form was
/// read back. Making it explicit means forgetting it is a decision.
pub fn field(ui: &mut Ui, label: &str, value: &mut String, secret: bool, hint: &str) -> Response {
    ui.vertical(|ui| {
        let name = caption_label(ui, label);
        ui.add_space(space::XXS);
        let response = ui.add_sized(
            [ui.available_width(), size::CONTROL],
            egui::TextEdit::singleline(value)
                .password(secret)
                .hint_text(RichText::new(hint).size(text::BODY).color(colour::TEXT_FAINT()))
                .margin(egui::Margin::symmetric(pad::INPUT.0 as i8, pad::INPUT.1 as i8)),
        );
        accessible_field(ui, response, Some(name.id), value, secret)
    })
    .inner
}

pub fn inline_field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let response = ui.add_sized(
        [width, size::CONTROL],
        egui::TextEdit::singleline(value)
            .hint_text(RichText::new(hint).size(text::BODY).color(colour::TEXT_FAINT()))
            .margin(egui::Margin::symmetric(pad::INPUT.0 as i8, pad::INPUT.1 as i8)),
    );
    accessible_field(ui, response, None, value, false)
}

/// A labelled input for something with more than one line in it. Fixed at
/// `rows` rather than growing, so a form does not reflow while it is typed in.
pub fn field_multiline(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    rows: usize,
    hint: &str,
) -> Response {
    ui.vertical(|ui| {
        // An unlabelled box (a comment box, an answer box) takes no caption
        // row: an empty one left a blank line above it.
        let name = if label.is_empty() {
            None
        } else {
            let name = caption_label(ui, label);
            ui.add_space(space::XXS);
            Some(name.id)
        };
        let response = ui.add_sized(
            [ui.available_width(), size::CONTROL * rows as f32],
            egui::TextEdit::multiline(value)
                .desired_rows(rows)
                .hint_text(RichText::new(hint).size(text::BODY).color(colour::TEXT_FAINT()))
                .margin(egui::Margin::symmetric(pad::INPUT.0 as i8, pad::INPUT.1 as i8)),
        );
        accessible_field(ui, response, name, value, false)
    })
    .inner
}

const SECURE_INPUT: &str = "widgets:secure-input";
static SECURE_INPUT_ON: AtomicBool = AtomicBool::new(false);

fn accessible_field(ui: &mut Ui, response: Response, name: Option<egui::Id>, value: &mut String, secret: bool) -> Response {
    let mut response = match name {
        Some(name) => response.labelled_by(name),
        None => response,
    };
    let set = ui.input(|i| {
        i.accesskit_action_requests(response.id, egui::accesskit::Action::SetValue)
            .filter_map(|r| match &r.data {
                Some(egui::accesskit::ActionData::Value(v)) => Some(v.to_string()),
                _ => None,
            })
            .last()
    });
    if let Some(set) = set {
        *value = set;
        response.mark_changed();
        ui.ctx().request_repaint();
    }
    if secret && response.has_focus() && ui.input(|i| i.focused) {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(SECURE_INPUT), true));
    }
    let range = menu_selection(ui, &response);
    if field_menu(&response, value, range, secret) {
        response.mark_changed();
    }
    response
}

fn menu_selection(ui: &Ui, response: &Response) -> Option<egui::text_selection::CCursorRange> {
    let ctx = ui.ctx();
    let (last, menu) = (response.id.with("selection"), response.id.with("menu-selection"));
    let right_click = response.hovered() && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
    if right_click {
        let before = ctx.data(|d| d.get_temp::<Option<egui::text_selection::CCursorRange>>(last)).flatten();
        ctx.data_mut(|d| d.insert_temp(menu, before));
    } else {
        let now = egui::TextEdit::load_state(ctx, response.id).and_then(|s| s.cursor.char_range());
        ctx.data_mut(|d| d.insert_temp(last, now));
    }
    ctx.data(|d| d.get_temp::<Option<egui::text_selection::CCursorRange>>(menu)).flatten()
}

fn select(ctx: &egui::Context, id: egui::Id, range: egui::text_selection::CCursorRange) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        state.cursor.set_char_range(Some(range));
        state.store(ctx, id);
    }
    ctx.memory_mut(|m| m.request_focus(id));
}

fn byte_range(value: &str, range: egui::text_selection::CCursorRange) -> std::ops::Range<usize> {
    let chars = range.as_sorted_char_range();
    let byte = |c: usize| value.char_indices().nth(c).map_or(value.len(), |(b, _)| b);
    byte(chars.start.0)..byte(chars.end.0)
}

fn field_menu(
    response: &Response,
    value: &mut String,
    range: Option<egui::text_selection::CCursorRange>,
    secret: bool,
) -> bool {
    let (ctx, id) = (&response.ctx, response.id);
    let selected = range.filter(|r| !r.is_empty());
    let copy_why = if secret {
        Some("Passwords can\u{2019}t be copied.")
    } else if selected.is_none() {
        Some("Select some text first.")
    } else {
        None
    };
    let mut changed = false;
    super::viz::context_menu(response, |ui| {
        let cut = super::viz::menu_item(ui, "Cut", false, copy_why);
        let copy = super::viz::menu_item(ui, "Copy", false, copy_why);
        if let Some(range) = selected.filter(|_| cut || copy) {
            let bytes = byte_range(value, range);
            ctx.copy_text(value[bytes.clone()].to_owned());
            if cut {
                value.replace_range(bytes, "");
                let start = range.as_sorted_char_range().start;
                select(ctx, id, egui::text_selection::CCursorRange::one(egui::text::CCursor::new(start)));
                changed = true;
            } else {
                select(ctx, id, range);
            }
        }
        if super::viz::menu_item(ui, "Paste", false, None) {
            if let Some(range) = range {
                select(ctx, id, range);
            }
            ctx.memory_mut(|m| m.request_focus(id));
            crate::desktop::menu::paste();
            ctx.request_repaint();
        }
        super::viz::menu_rule(ui);
        if super::viz::menu_item(ui, "Select All", false, value.is_empty().then_some("Nothing to select.")) {
            let all = egui::text_selection::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(value.chars().count()),
            );
            select(ctx, id, all);
        }
    });
    changed
}

pub fn secure_input(ctx: &egui::Context) {
    let wanted = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new(SECURE_INPUT))).unwrap_or(false);
    if SECURE_INPUT_ON.swap(wanted, Ordering::Relaxed) != wanted {
        secure_event_input(wanted);
    }
}

#[cfg(target_os = "macos")]
fn secure_event_input(on: bool) {
    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn EnableSecureEventInput() -> i32;
        fn DisableSecureEventInput() -> i32;
    }
    unsafe {
        if on {
            EnableSecureEventInput();
        } else {
            DisableSecureEventInput();
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn secure_event_input(_on: bool) {}

// ---------------------------------------------------------------- states

/// Empty, loading and error are the three states every fetched thing has.
/// Naming them here means no view forgets one.
/// `detail` is a quieter second line; pass `""` for none. Empty states almost
/// always want to say what the thing is as well as that there is none of it.
pub fn empty(ui: &mut Ui, message: &str, detail: &str) {
    // No leading space: every caller already sits under a section heading that
    // spaces itself, and the pair made an empty phase taller than a full one.
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(message).size(text::SMALL).color(colour::TEXT_FAINT()));
        if !detail.is_empty() {
            ui.add_space(space::XXS);
            ui.label(
                RichText::new(detail)
                    .size(text::CAPTION)
                    .color(colour::TEXT_FAINT()),
            );
        }
    });
    ui.add_space(space::LG);
}

pub fn loading(ui: &mut Ui, what: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(text::BODY));
        ui.add_space(space::XS);
        // The ellipsis belongs to the widget, not to eight call sites that
        // each have to remember it.
        muted(ui, &format!("{what}\u{2026}"));
    });
}

pub fn error(ui: &mut Ui, message: &str) {
    error_box(ui, message, false);
}

pub fn error_retry(ui: &mut Ui, message: &str) -> bool {
    error_box(ui, message, true)
}

fn error_box(ui: &mut Ui, message: &str, retry: bool) -> bool {
    let mut retried = false;
    egui::Frame::new()
        .fill(colour::DANGER().gamma_multiply(0.06))
        .stroke(egui::Stroke::new(1.0, colour::DANGER().gamma_multiply(0.30)))
        .corner_radius(radius::SM)
        .inner_margin(egui::Margin::symmetric(pad::BUTTON.0 as i8, pad::BUTTON.1 as i8))
        .show(ui, |ui| {
            let said = RichText::new(message).size(text::SMALL).color(colour::DANGER());
            if !retry {
                ui.label(said);
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                retried = secondary(ui, "Retry", true).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(said).wrap());
                });
            });
        });
    retried
}

// ---------------------------------------------------------------- popups

const POPUPS: &str = "widgets:popups";
/// A popup's action was clicked: the task id it opens. The shell takes it.
const POPUP_OPEN: &str = "widgets:popup-open";
const POPUP_UNDO: &str = "widgets:popup-undo";

/// What a popup is about, which sets its icon and accent.
#[derive(Clone, Copy, PartialEq)]
pub enum PopTone {
    Ok,
    Error,
    Info,
    /// Something an agent did, or something handed to one.
    Agent,
}

/// A short-lived card in the bottom-right: how an action went, or something new
/// that happened. Newest on top, three at most; hovering one holds it.
#[derive(Clone)]
pub struct Popup {
    pub title: String,
    pub detail: Option<String>,
    pub tone: PopTone,
    /// ("Open", task id): a button that opens the task.
    pub action: Option<(String, String)>,
    pub undo: Option<String>,
}

impl Popup {
    pub fn new(tone: PopTone, title: impl Into<String>) -> Self {
        Self { title: title.into(), detail: None, tone, action: None, undo: None }
    }
    pub fn detail(mut self, d: impl Into<String>) -> Self {
        self.detail = Some(d.into()).filter(|d: &String| !d.trim().is_empty());
        self
    }
    pub fn open_task(mut self, label: impl Into<String>, task_id: impl Into<String>) -> Self {
        self.action = Some((label.into(), task_id.into()));
        self
    }
    pub fn undo(mut self, token: impl Into<String>) -> Self {
        self.undo = Some(token.into());
        self
    }
}

type Shown = Vec<(Popup, f64, u64, f64, Option<f64>, Option<(f32, f64)>)>;

/// Say how an action went, for a moment. The one-line form every view uses.
pub fn toast(ctx: &egui::Context, message: impl Into<String>, failed: bool) {
    popup(ctx, Popup::new(if failed { PopTone::Error } else { PopTone::Ok }, message));
}

pub fn popup(ctx: &egui::Context, p: Popup) {
    let at = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        let list = d.get_temp_mut_or_default::<Shown>(egui::Id::new(POPUPS));
        let id = list.iter().map(|x| x.2).max().unwrap_or(0) + 1;
        // The same words again (a double click, a retry) restart the one shown.
        list.retain(|x| x.0.title != p.title || x.0.undo != p.undo || x.0.action != p.action);
        list.insert(0, (p, at, id, 0.0, None, None));
        list.truncate(3);
    });
    ctx.request_repaint();
}

pub fn open_later(ctx: &egui::Context, task: String) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(POPUP_OPEN), task));
    ctx.request_repaint();
}

/// The task a popup's action asked to open, once.
pub fn take_popup_open(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new(POPUP_OPEN)))
}

pub fn take_popup_undo(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new(POPUP_UNDO)))
}

fn lasts(p: &Popup) -> f64 {
    if p.tone == PopTone::Error {
        7.0
    } else if p.detail.is_some() || p.action.is_some() || p.undo.is_some() {
        6.0
    } else {
        3.0
    }
}

const POPUP_W: f32 = 340.0;
const EXIT: f64 = 0.22;
const POPUP_ROW: f32 = 22.0;
const POPUP_ICON: f32 = 20.0;

fn popup_action_font() -> egui::FontId {
    egui::FontId::new(text::SMALL, egui::FontFamily::Name(super::theme::SEMIBOLD.into()))
}

fn popup_action_w(ui: &Ui, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.to_owned(), popup_action_font(), colour::TEXT()).size().x + space::SM * 2.0
}

fn popup_action(ui: &mut Ui, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(popup_action_w(ui, label), POPUP_ROW), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hot = response.hovered() || response.has_focus();
    let p = ui.painter();
    p.rect(
        rect,
        radius::SM,
        if hot { colour::SURFACE_HOVER() } else { colour::TRANSPARENT() },
        egui::Stroke::new(1.0, colour::LINE_STRONG()),
        egui::StrokeKind::Inside,
    );
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, popup_action_font(), if hot { colour::TEXT() } else { colour::TEXT_2() });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Draw the stack. Once a frame, from the shell.
pub fn toasts(ctx: &egui::Context) {
    let key = egui::Id::new(POPUPS);
    let now = ctx.input(|i| i.time);
    let dt = ctx.input(|i| i.unstable_dt as f64).min(0.25);
    let mut list: Shown = ctx.data(|d| d.get_temp::<Shown>(key)).unwrap_or_default();
    list.retain(|(p, at, _, held, closing, _)| match closing {
        Some(c) => now - c < EXIT,
        None => now - at - held < lasts(p),
    });
    if list.is_empty() {
        ctx.data_mut(|d| d.remove::<Shown>(key));
        return;
    }
    let calm = super::motion::still(ctx);
    let mut moving = false;
    let mut wake = f64::MAX;
    let mut close: Option<u64> = None;
    let mut open: Option<String> = None;
    let mut undo: Option<String> = None;
    let mut hovered: Option<u64> = None;
    // Bottom-right, stacking upward with the newest nearest the corner: the
    // top-right belongs to the toolbar and the notifications panel.
    let mut y = space::LG;
    for (p, at, id, held, closing, drag) in list.iter_mut() {
        let age = (now - *at) as f32;
        let left = (lasts(p) - (now - *at - *held)) as f32;
        let t_in = if calm { 1.0 } else { (age / 0.2).clamp(0.0, 1.0) };
        let t_in = 1.0 - (1.0 - t_in).powi(3);
        let t_out = if calm {
            0.0
        } else {
            let progress = match closing {
                Some(c) => (((now - *c) / EXIT) as f32).clamp(0.0, 1.0),
                None => 1.0 - (left / EXIT as f32).clamp(0.0, 1.0),
            };
            super::motion::ease_out(progress)
        };
        let alpha = t_in * (1.0 - t_out);
        let drag_id = egui::Id::new(("popup-x", *id));
        let drag_dx = match drag {
            Some((x, _)) => *x,
            None => super::motion::toward(ctx, drag_id, 0.0, 0.20, super::motion::ease_out),
        };
        let y_now = super::motion::toward(ctx, egui::Id::new(("popup-y", *id)), y, 0.20, super::motion::ease_out);
        let dx = (1.0 - t_in) * 28.0 + drag_dx + t_out * 28.0;
        let (accent, glyph) = match p.tone {
            PopTone::Ok => (colour::OK(), egui_phosphor::regular::CHECK),
            PopTone::Error => (colour::DANGER(), egui_phosphor::regular::WARNING),
            PopTone::Info => (colour::INFO(), egui_phosphor::regular::BELL_SIMPLE),
            PopTone::Agent => (colour::AGENT(), egui_phosphor::regular::SPARKLE),
        };
        let area = egui::Area::new(egui::Id::new(("popup", *id)))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-space::LG + dx, -y_now))
            .movable(false)
            .sense(if calm { Sense::hover() } else { Sense::drag() })
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                egui::Frame::new()
                    .fill(colour::SURFACE_ACTIVE())
                    .stroke(egui::Stroke::new(1.0, colour::LINE_STRONG()))
                    .corner_radius(radius::LG)
                    .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(90) })
                    .inner_margin(egui::Margin::symmetric(space::MD as i8, space::SM as i8))
                    .show(ui, |ui| {
                        let inner = POPUP_W - space::MD * 2.0;
                        ui.set_width(inner);
                        let actions: Vec<&str> =
                            p.action.iter().map(|(l, _)| l.as_str()).chain(p.undo.as_ref().map(|_| "Undo")).collect();
                        let pills_w: f32 = actions.iter().map(|l| popup_action_w(ui, l) + space::XS).sum();
                        let actions_w = pills_w + POPUP_ROW;
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = space::SM;
                            let (r, _) = ui.allocate_exact_size(Vec2::new(POPUP_ICON, POPUP_ROW), Sense::hover());
                            ui.painter().circle_filled(r.center(), POPUP_ICON / 2.0, accent.gamma_multiply(0.16));
                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, glyph, egui::FontId::proportional(text::SMALL), accent);
                            ui.vertical(|ui| {
                                ui.set_width(inner - POPUP_ICON - actions_w - space::SM * 2.0);
                                ui.spacing_mut().item_spacing.y = space::XXS;
                                ui.add_space((POPUP_ROW - text::SMALL * 1.35) / 2.0);
                                ui.add(egui::Label::new(
                                    RichText::new(&p.title).size(text::SMALL).family(egui::FontFamily::Name(super::theme::SEMIBOLD.into())).color(colour::TEXT()),
                                ).wrap());
                                if let Some(d) = &p.detail {
                                    let short: String = d.chars().take(140).collect();
                                    ui.add(egui::Label::new(RichText::new(short).size(text::CAPTION).color(colour::TEXT_MUTED())).wrap());
                                }
                            });
                            ui.allocate_ui_with_layout(Vec2::new(actions_w, POPUP_ROW), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = space::XS;
                                let (xr, x) = ui.allocate_exact_size(Vec2::splat(POPUP_ROW), Sense::click());
                                x.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Dismiss"));
                                let ink = if x.hovered() { colour::TEXT_2() } else { colour::TEXT_FAINT() };
                                ui.painter().text(xr.center(), egui::Align2::CENTER_CENTER, egui_phosphor::regular::X, egui::FontId::proportional(text::CAPTION), ink);
                                if x.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    close = Some(*id);
                                }
                                if let Some(token) = &p.undo {
                                    if popup_action(ui, "Undo").clicked() {
                                        undo = Some(token.clone());
                                        close = Some(*id);
                                    }
                                }
                                if let Some((label, task)) = &p.action {
                                    if popup_action(ui, label).clicked() {
                                        open = Some(task.clone());
                                        close = Some(*id);
                                    }
                                }
                            });
                        });
                    });
            });
        let over = area.response.hovered() || area.response.contains_pointer();
        if over {
            hovered = Some(*id);
        }
        if closing.is_none() {
            if over {
                *held += dt;
            }
            if area.response.dragged() {
                let (shown, began) = drag.unwrap_or((0.0, now));
                let raw = if shown < 0.0 { shown * 5.0 } else { shown } + area.response.drag_delta().x;
                let shown = raw.max(0.0) + raw.min(0.0) * 0.2;
                super::motion::snap(ctx, drag_id, shown);
                *drag = Some((shown, began));
            } else if area.response.drag_stopped() {
                if let Some((offset, began)) = *drag {
                    let speed = offset as f64 / ((now - began) * 1000.0).max(1.0);
                    if offset > 80.0 || speed > 0.11 {
                        *closing = Some(now);
                    } else {
                        super::motion::snap(ctx, drag_id, offset);
                        *drag = None;
                    }
                }
            }
        }
        moving |= age < 0.2 || closing.is_some() || drag.is_some() || left < EXIT as f32;
        wake = wake.min((lasts(p) - EXIT - (now - *at - *held)).max(0.0));
        if closing.is_none() {
            y += area.response.rect.height() + space::SM;
        }
    }
    if let Some(c) = close {
        if calm {
            list.retain(|x| x.2 != c);
        } else if let Some(entry) = list.iter_mut().find(|x| x.2 == c) {
            if entry.4.is_none() {
                entry.4 = Some(now);
            }
        }
    }
    if let Some(task) = open {
        open_later(ctx, task);
    }
    if let Some(token) = undo {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(POPUP_UNDO), token));
    }
    ctx.data_mut(|d| d.insert_temp(key, list));
    if calm {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    } else if moving {
        ctx.request_repaint();
    } else if hovered.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wake));
    }
}
