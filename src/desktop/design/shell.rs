//! The dashboard shell: a fixed sidebar, a content header, and a body.
//!
//! Views do not lay themselves out. They hand the shell a title, optional
//! actions, and a body closure — so every screen agrees on gutters, header
//! height and content width, and a new view is a `NavItem` plus a match arm
//! rather than a new layout.

use std::cell::{Cell, RefCell};

use egui::{Align, Layout, Response, RichText, Ui};

use super::tokens::{colour, pad, radius, size, space, text};

/// Vertical room for the macOS traffic lights, which overlay the content when
/// the title bar is hidden.
const TRAFFIC_LIGHTS: f32 = size::ROW;

/// Where the wash's bounds are stashed, so a notch can sample the exact colour
/// behind it. The gradient is painted before the items, and the items need to
/// know it — one value, and it never leaves this module.
/// One entry in the sidebar.
///
/// `badge` is an attention count and is drawn in the accent; `count` is
/// ambient and is drawn faint. A pending-review count is a badge; the number
/// of projects is a count. Conflating them makes everything shout.
pub struct NavItem<'a> {
    pub icon: &'a str,
    pub label: &'a str,
    pub selected: bool,
    pub badge: usize,
    pub count: Option<String>,
    /// A coloured dot instead of an icon — used for project and agent rows.
    pub dot: Option<egui::Color32>,
}

impl<'a> NavItem<'a> {
    pub fn new(icon: &'a str, label: &'a str, selected: bool) -> Self {
        Self { icon, label, selected, badge: 0, count: None, dot: None }
    }
    pub fn badge(mut self, n: usize) -> Self {
        self.badge = n;
        self
    }
    pub fn count(mut self, s: impl Into<String>) -> Self {
        self.count = Some(s.into());
        self
    }
    pub fn dot(mut self, c: egui::Color32) -> Self {
        self.dot = Some(c);
        self
    }
}

/// A group of nav items under a small muted heading.
pub struct NavGroup<'a> {
    pub label: &'a str,
    pub items: Vec<NavItem<'a>>,
}

/// Draws the sidebar and returns the index of a clicked item, if any.
/// The sidebar: a brand row, a search affordance, grouped navigation, and the
/// signed-in person pinned at the foot.
///
/// Returns `(group, item)` of whatever was clicked, and whether search was.
/// Grouping is the point: a flat list of four items in 232px reads as an
/// accident, and the group labels are what let projects and agents live here
/// without competing with the primary destinations.
///
/// The footer is drawn at both widths; it reads `ui.available_width()` to
/// decide how much of itself fits. Hiding it when collapsed left a narrow
/// window with no way to sign out.
pub fn sidebar(
    ui: &mut Ui,
    brand: &Brand<'_>,
    groups: &[NavGroup<'_>],
    tail: &[NavItem<'_>],
    footer: impl FnOnce(&mut Ui),
) -> (Option<(usize, usize)>, bool, Response) {
    let mut clicked = None;
    let mut search = false;
    let mut switcher = None;
    let narrow = ui.max_rect().width() < size::SIDEBAR_COLLAPSE_AT;
    let width = if narrow { size::SIDEBAR_W_NARROW } else { size::SIDEBAR_W };

    egui::Panel::left("sidebar")
        .exact_size(width)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(colour::CHROME())
                .inner_margin(egui::Margin::symmetric(pad::SIDEBAR.0 as i8, pad::SIDEBAR.1 as i8)),
        )
        .show(ui, |ui| {
            // Room for the traffic lights, which float over this corner
            // because the window has no title bar.
            ui.add_space(TRAFFIC_LIGHTS);

            if !narrow {
                let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), MARK_SIZE + space::MD), egui::Sense::hover());
                let slot = egui::Rect::from_min_max(egui::pos2(row.right() - row.height(), row.top()), row.max);
                let brand_rect = row.with_max_x(slot.left() - space::XXS);
                switcher = Some(ui.scope_builder(egui::UiBuilder::new().max_rect(brand_rect), |ui| workspace_button(ui, brand, false)).inner);
                search = search_button(ui, slot).clicked();
                ui.add_space(space::MD);
            } else {
                switcher = Some(workspace_button(ui, brand, true));
                // The box has no room, so search becomes one more icon row
                // and its hover text carries the shortcut.
                let item = NavItem::new(egui_phosphor::regular::MAGNIFYING_GLASS, "Search (\u{2318}K)", false);
                ui.add_space(space::XS);
                search = nav_item(ui, &item, true, false).clicked();
                ui.add_space(space::SM);
            }

            let pill = ui.painter().add(egui::Shape::Noop);
            let mut selected_rect: Option<egui::Rect> = None;
            for (g, group) in groups.iter().enumerate() {
                if !narrow && !group.label.is_empty() {
                    ui.add_space(space::SM);
                    ui.label(
                        RichText::new(group.label)
                            .size(text::CAPTION)
                            .family(egui::FontFamily::Name(super::theme::BOLD.into()))
                            .color(colour::TEXT_FAINT()),
                    );
                    ui.add_space(space::XXS);
                }
                for (i, item) in group.items.iter().enumerate() {
                    let resp = nav_item(ui, item, narrow, false);
                    if item.selected {
                        selected_rect = Some(resp.rect);
                    }
                    if resp.clicked() {
                        clicked = Some((g, i));
                        note_nav_click(ui);
                    }
                }
                ui.add_space(space::SM);
            }

            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.add_space(space::SM);
                footer(ui);
                ui.add_space(space::MD);
                let line = ui.available_rect_before_wrap();
                ui.painter().hline(
                    line.x_range(),
                    ui.cursor().top(),
                    egui::Stroke::new(1.0, colour::LINE_SOFT()),
                );
                if !tail.is_empty() {
                    ui.add_space(space::SM);
                    for (i, item) in tail.iter().enumerate().rev() {
                        let resp = nav_item(ui, item, narrow, false);
                        if item.selected {
                            selected_rect = Some(resp.rect);
                        }
                        if resp.clicked() {
                            clicked = Some((groups.len(), i));
                            note_nav_click(ui);
                        }
                    }
                }
            });

            if let Some(target) = selected_rect {
                let ctx = ui.ctx().clone();
                let id = egui::Id::new("shell:nav-pill");
                let clicked_recently = ctx
                    .data(|d| d.get_temp::<u64>(id.with("clicked")))
                    .is_some_and(|p| p + 2 >= ctx.cumulative_pass_nr());
                let moved = ctx.data(|d| d.get_temp::<f32>(id.with("target"))).is_some_and(|t| t != target.top());
                ctx.data_mut(|d| d.insert_temp(id.with("target"), target.top()));
                if moved && !clicked_recently {
                    super::motion::snap(&ctx, id, target.top());
                }
                let top = super::motion::toward(&ctx, id, target.top(), 0.18, super::motion::ease_in_out);
                let rect = egui::Rect::from_min_size(egui::pos2(target.left(), top), target.size());
                ui.painter().set(pill, egui::Shape::rect_filled(rect, radius::SM as f32, colour::SURFACE_ACTIVE()));
            }
        });

    (clicked, search, switcher.expect("drawn above"))
}

fn note_nav_click(ui: &Ui) {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("shell:nav-pill").with("clicked"), pass));
}

fn badge_pop(ctx: &egui::Context, label: &str, badge: usize) -> Option<(f32, f32)> {
    let id = egui::Id::new(("nav-badge", label));
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let (last, last_pass) = ctx.data(|d| d.get_temp::<(usize, u64)>(id)).unwrap_or((badge, pass));
    ctx.data_mut(|d| d.insert_temp(id, (badge, pass)));
    if badge > last && last_pass + 1 >= pass && !super::motion::still(ctx) {
        ctx.data_mut(|d| d.insert_temp(id.with("pop"), now));
    }
    let start = ctx.data(|d| d.get_temp::<f64>(id.with("pop")))?;
    let age = (now - start) as f32;
    if age >= 0.5 {
        return None;
    }
    ctx.request_repaint();
    let scale = if age < 0.32 {
        1.0 + 0.18 * (std::f32::consts::PI * super::motion::ease_out(age / 0.32)).sin()
    } else {
        1.0
    };
    Some((scale, super::motion::ease_out(age / 0.5)))
}

/// The product mark: the orange loop, in its own colours on either palette,
/// cut from the same art as the app icon (`scripts/make-icon.py`). 128px,
/// so it stays crisp at 26pt on a Retina display.
const MARK: &[u8] = include_bytes!("../../../assets/logo-small.png");
const MARK_SIZE: f32 = 26.0;

/// Decode once, then hand out the same handle every frame.
///
/// The lookup and the load are deliberately separate statements: `data_mut`
/// holds the context's write lock for the whole closure, and `load_texture`
/// reaches for that same lock, so doing the load inside the closure
/// deadlocks the first frame and the window never appears. It did.
fn mark_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("brand:mark");
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return handle;
    }

    let decoded = image::load_from_memory(MARK).expect("the mark is baked in").to_rgba8();
    let (w, h) = decoded.dimensions();
    let pixels: Vec<egui::Color32> = decoded
        .pixels()
        .map(|p| egui::Color32::from_rgba_unmultiplied(p.0[0], p.0[1], p.0[2], p.0[3]))
        .collect();
    let handle = ctx.load_texture(
        "brand:mark",
        egui::ColorImage {
            size: [w as usize, h as usize],
            pixels,
            source_size: egui::vec2(w as f32, h as f32),
        },
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    handle
}

/// The workspace on screen, as the sidebar's brand row shows it.
pub struct Brand<'a> {
    pub name: &'a str,
    /// The server's host, or where a private workspace lives.
    pub detail: &'a str,
    /// Only on this Mac: the mark wears a lock.
    pub private: bool,
    /// More than one workspace to switch between: the caret only promises a
    /// menu worth opening.
    pub switchable: bool,
}

/// The workspace switcher: the mark, the workspace's name and where it lives,
/// and a caret. The caller opens the menu under it. Collapsed, it is the mark
/// alone, named for the accessibility tree and the hover.
fn workspace_button(ui: &mut Ui, brand: &Brand<'_>, narrow: bool) -> Response {
    let h = if narrow { size::NAV_ROW + space::XS } else { MARK_SIZE + space::MD };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::click());
    let label = format!("Workspace: {}", brand.name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let response = super::motion::operable(ui, response, radius::MD as f32);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let hot = response.hovered() || response.has_focus();
    let fill = if open {
        colour::SURFACE_ACTIVE()
    } else {
        super::motion::hover_fill(ui, response.id.with("fill"), hot, colour::TRANSPARENT(), colour::SURFACE_HOVER())
    };
    if fill != colour::TRANSPARENT() {
        ui.painter().rect_filled(rect, radius::MD as f32, fill);
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let mark_c = if narrow {
        rect.center()
    } else {
        egui::pos2(rect.left() + space::XS + MARK_SIZE / 2.0, rect.center().y)
    };
    let texture = mark_texture(ui.ctx());
    let mark = egui::Rect::from_center_size(mark_c, egui::Vec2::splat(MARK_SIZE));
    ui.painter().image(texture.id(), mark, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    if brand.private {
        paint_lock_badge(ui.painter(), mark.right_bottom() - egui::vec2(2.0, 2.0));
    }
    if narrow {
        return if open { response } else { response.on_hover_text(format!("{} \u{00B7} {}", brand.name, brand.detail)) };
    }

    let caret_w = if brand.switchable { size::ICON_COL } else { 0.0 };
    let x = mark.right() + space::SM;
    let room = (rect.right() - space::XS - caret_w - x).max(0.0);
    let name = super::widgets::truncated(
        ui,
        brand.name,
        egui::FontId::new(text::BODY, egui::FontFamily::Name(super::theme::SEMIBOLD.into())),
        colour::TEXT(),
        room,
    );
    let top = rect.center().y - name.size().y / 2.0;
    let p = ui.painter();
    p.galley(egui::pos2(x, top), name, colour::TEXT());
    if brand.switchable {
        p.text(
            egui::pos2(rect.right() - space::XS - caret_w / 2.0, rect.center().y),
            egui::Align2::CENTER_CENTER,
            egui_phosphor::regular::CARET_UP_DOWN,
            egui::FontId::proportional(text::BODY),
            if hot || open { colour::TEXT_2() } else { colour::TEXT_FAINT() },
        );
    }
    response
}

/// The mark into `rect`, with the private lock at its corner when asked —
/// the switcher's rows draw it at their own size.
pub fn paint_mark(ui: &Ui, rect: egui::Rect, private: bool) {
    let texture = mark_texture(ui.ctx());
    ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    if private {
        paint_lock_badge(ui.painter(), rect.right_bottom() - egui::vec2(1.0, 1.0));
    }
}

/// A small lock on a disc of the chrome colour, at `c` — the mark's corner
/// in a private workspace, and the private rows of the switcher.
pub fn paint_lock_badge(p: &egui::Painter, c: egui::Pos2) {
    p.circle_filled(c, 6.5, colour::CHROME());
    p.circle_filled(c, 5.5, colour::SURFACE_ACTIVE());
    super::glyph::lock(p, c, 8.0, colour::TEXT_2());
}

/// The palette's front door. Drawn as a box rather than a button because
/// that is where people look for search, and the shortcut chip teaches ⌘K.
fn search_button(ui: &mut Ui, rect: egui::Rect) -> Response {
    let response = ui.interact(rect, egui::Id::new("shell:search"), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Search"));
    let response = super::motion::operable(ui, response, radius::MD as f32);
    let hot = response.hovered() || response.has_focus();
    let fill = super::motion::hover_fill(ui, response.id.with("fill"), hot, colour::TRANSPARENT(), colour::SURFACE_HOVER());
    let p = ui.painter();
    if fill != colour::TRANSPARENT() {
        p.rect_filled(rect, radius::MD as f32, fill);
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        egui_phosphor::regular::MAGNIFYING_GLASS,
        egui::FontId::proportional(text::BODY),
        if hot { colour::TEXT_2() } else { colour::TEXT_FAINT() },
    );
    response.on_hover_text("Search  \u{2318}K")
}

/// One sidebar row, for a sidebar that is not the app's own — the Settings
/// window's section list — so both sidebars are the same component.
pub fn nav_row(ui: &mut Ui, item: &NavItem<'_>) -> Response {
    nav_item(ui, item, false, true)
}

fn nav_item(ui: &mut Ui, item: &NavItem<'_>, narrow: bool, own_pill: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), size::NAV_ROW),
        egui::Sense::click(),
    );
    // Named, and selected when it is the page showing: a screen reader (and a
    // test) finds a destination by what it says.
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, true, item.label);
        info.selected = Some(item.selected);
        info.value = (item.badge > 0).then_some(item.badge as f64);
        info
    });
    let response = super::motion::operable(ui, response, radius::SM as f32);

    let r = radius::SM as f32;
    let hov = super::motion::to(
        ui,
        response.id.with("hov"),
        response.hovered() || response.has_focus(),
        super::motion::FAST,
    );
    if own_pill {
        let sel = super::motion::to(ui, response.id.with("sel"), item.selected, super::motion::BASE);
        let p = ui.painter();
        if sel > 0.001 {
            p.rect_filled(rect, r, colour::SURFACE_ACTIVE().gamma_multiply(sel));
        } else if hov > 0.001 {
            p.rect_filled(rect, r, colour::SURFACE().gamma_multiply(hov));
        }
    } else if !item.selected && hov > 0.001 {
        ui.painter().rect_filled(rect, r, colour::SURFACE().gamma_multiply(hov));
    }
    let pop = if item.badge > 0 { badge_pop(ui.ctx(), item.label, item.badge) } else { None };
    let (pop_scale, pop_ring) = pop.unwrap_or((1.0, 0.0));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let fg = if item.selected { colour::TEXT() } else { colour::TEXT_MUTED() };
    let p = ui.painter();

    if narrow {
        if let Some(c) = item.dot {
            p.circle_filled(rect.center(), 3.5, c);
        } else {
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                item.icon,
                egui::FontId::proportional(text::HEADING),
                fg,
            );
        }
        // No room for the number: an accent dot says something waits here,
        // and the hover says how much.
        if item.badge > 0 {
            let dot = rect.center() + egui::vec2(space::SM, -space::SM);
            p.circle_filled(dot, 3.5 * pop_scale, colour::ACCENT());
            if pop.is_some() {
                p.circle_stroke(
                    dot,
                    3.5 + 6.0 * pop_ring,
                    egui::Stroke::new(1.5, colour::ACCENT().gamma_multiply(0.5 * (1.0 - pop_ring))),
                );
            }
            return response.on_hover_text(format!("{} \u{00B7} {}", item.label, item.badge));
        }
        return response.on_hover_text(item.label);
    }

    let x = rect.left() + space::SM;
    if let Some(c) = item.dot {
        p.circle_filled(egui::pos2(x + 6.0, rect.center().y), 3.5, c);
    } else {
        p.text(
            egui::pos2(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            item.icon,
            egui::FontId::proportional(text::HEADING),
            fg,
        );
    }
    // A badge demands attention and takes the accent; a count is ambient and
    // stays faint. Both right-aligned, never both present. Measured before the
    // label is painted, so a long name truncates into what is left of the rail
    // instead of running under them.
    let trailing = if item.badge > 0 {
        Some((
            p.layout_no_wrap(
                item.badge.to_string(),
                egui::FontId::proportional(text::CAPTION * pop_scale),
                colour::ON_ACCENT(),
            ),
            true,
        ))
    } else {
        item.count.as_ref().map(|count| {
            (
                p.layout_no_wrap(
                    count.clone(),
                    egui::FontId::proportional(text::CAPTION),
                    colour::TEXT_FAINT(),
                ),
                false,
            )
        })
    };
    let trailing_w = trailing
        .as_ref()
        .map(|(g, badge)| g.size().x + if *badge { space::MD } else { 0.0 } + space::SM)
        .unwrap_or(0.0);

    let label_x = x + size::ICON_COL;
    let label = super::widgets::truncated(
        ui,
        item.label,
        egui::FontId::proportional(text::BODY),
        fg,
        (rect.right() - space::SM - trailing_w - label_x).max(0.0),
    );
    p.galley(egui::pos2(label_x, rect.center().y - label.size().y / 2.0), label, fg);

    match trailing {
        Some((galley, true)) => {
            let w = galley.size().x + space::MD * pop_scale;
            let badge = egui::Rect::from_center_size(
                egui::pos2(rect.right() - space::SM - w / pop_scale / 2.0, rect.center().y),
                egui::vec2(w, size::BADGE_H * pop_scale),
            );
            // The accent, as the comment above promises: white on the
            // danger red it used to be was 2.6:1.
            p.rect_filled(badge, radius::PILL as f32, colour::ACCENT());
            if pop.is_some() {
                p.rect_stroke(
                    badge.expand(6.0 * pop_ring),
                    radius::PILL as f32,
                    egui::Stroke::new(1.5, colour::ACCENT().gamma_multiply(0.5 * (1.0 - pop_ring))),
                    egui::StrokeKind::Outside,
                );
            }
            p.galley(badge.center() - galley.size() / 2.0, galley, colour::ON_ACCENT());
        }
        Some((galley, false)) => {
            let at = egui::pos2(
                rect.right() - space::SM - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            );
            p.galley(at, galley, colour::TEXT_FAINT());
        }
        None => {}
    }

    response
}

struct Bar {
    lead: Ui,
    trail: Ui,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    static SIDE: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static WANTS_SIDE: Cell<bool> = const { Cell::new(false) };
    static TITLE_SEEN: Cell<Option<bool>> = const { Cell::new(None) };
    static ROOMY: Cell<bool> = const { Cell::new(false) };
    static PANE: Cell<bool> = const { Cell::new(false) };
}

pub const LIST_W: f32 = 380.0;
const PROPS_KEY: &str = "shell:properties";

pub fn split(ui: &mut Ui, list: impl FnOnce(&mut Ui), detail: impl FnOnce(&mut Ui)) {
    split_at(ui, None, list, detail);
}

pub fn split_at(ui: &mut Ui, list_w: Option<f32>, list: impl FnOnce(&mut Ui), detail: impl FnOnce(&mut Ui)) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(colour::CANVAS()))
        .show(ui, |ui| {
            let full = ui.max_rect();
            ROOMY.set(false);
            let list_w = list_w.unwrap_or_else(|| (full.width() * 0.38).clamp(300.0, LIST_W));
            let left = full.with_max_x(full.left() + list_w);
            let right = full.with_min_x(left.right() + 1.0);
            ui.painter().rect_filled(left, 0.0, colour::CHROME());
            pane(ui, left, "shell:list", space::SM, list);
            ui.painter().vline(left.right() + 0.5, full.y_range(), egui::Stroke::new(1.0, colour::LINE_SOFT()));
            PANE.set(true);
            pane(ui, right, "shell:detail", space::XXL, detail);
            PANE.set(false);
            WANTS_SIDE.set(false);
            TITLE_SEEN.take();
        });
}

pub fn in_pane() -> bool {
    PANE.get()
}

fn pane(ui: &mut Ui, rect: egui::Rect, salt: &'static str, margin: f32, body: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let bar = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), size::TOOLBAR));
    let drag = ui.interact(bar, egui::Id::new((salt, "drag")), egui::Sense::click_and_drag());
    if drag.drag_started() {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    let inset = margin.max(space::LG);
    let row = egui::Rect::from_x_y_ranges(
        egui::Rangef::new(rect.left() + inset, rect.right() - inset),
        bar.y_range(),
    );
    let trail_key = egui::Id::new((TRAIL_KEY, salt));
    let trail_w = ctx.data(|d| d.get_temp::<f32>(trail_key)).unwrap_or(0.0);
    let lead_right = row.right() - if trail_w > 0.0 { trail_w + space::LG } else { 0.0 };
    let mut slot = |name: &str, r: egui::Rect, layout: Layout| {
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt((salt, name)).max_rect(r).layout(layout));
        child.spacing_mut().item_spacing.x = space::SM;
        child
    };
    let lead = slot("lead", row.with_max_x(lead_right.max(row.left())), Layout::left_to_right(Align::Center));
    let trail = slot("trail", row, Layout::right_to_left(Align::Center));
    let outer = BAR.replace(Some(Bar { lead, trail }));

    let below = egui::Rect::from_min_max(egui::pos2(rect.left(), bar.bottom()), rect.max);
    let mut scroller = ui.new_child(egui::UiBuilder::new().id_salt((salt, "body")).max_rect(below).layout(Layout::top_down(Align::Min)));
    let out = egui::ScrollArea::vertical()
        .id_salt((salt, "scroll"))
        .auto_shrink(false)
        .content_margin(egui::Margin {
            left: margin as i8,
            right: margin as i8,
            top: space::MD as i8,
            bottom: space::XXL as i8,
        })
        .show(&mut scroller, |ui| {
            centred(ui, body);
            edge_scroll(ui);
        });
    let line = if out.state.offset.y > 0.5 { colour::LINE() } else { colour::LINE_SOFT() };
    ui.painter().hline(rect.x_range(), bar.bottom() - 0.5, egui::Stroke::new(1.0, line));

    if let Some(Bar { trail, .. }) = BAR.replace(outer) {
        let used = (row.right() - trail.min_rect().left()).max(0.0);
        if (used - trail_w).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(trail_key, used));
            ctx.request_discard("pane toolbar");
        }
    }
}

fn centred(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    if avail > size::CONTENT_MAX {
        let side = (avail - size::CONTENT_MAX) / 2.0;
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_max_width(size::CONTENT_MAX);
                body(ui);
            });
        });
    } else {
        body(ui);
    }
}

const SIDE_KEY: &str = "shell:side";
const TRAIL_KEY: &str = "shell:trail-w";
const TITLE_KEY: &str = "shell:title-seen";
const SIDE_W: f32 = size::RAIL_W + 2.0 * space::LG;

fn column(main: egui::Rect) -> egui::Rangef {
    let inner = main.width() - 2.0 * space::XXL;
    let side = ((inner - size::CONTENT_MAX) / 2.0).max(0.0);
    let left = main.left() + space::XXL + side;
    egui::Rangef::new(left, left + inner.min(size::CONTENT_MAX))
}

pub fn content(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(colour::CANVAS()))
        .show(ui, |ui| {
            let ctx = ui.ctx().clone();
            let full = ui.max_rect();
            let roomy = full.width() >= RAIL_AT + 2.0 * space::XXL;
            ROOMY.set(roomy);
            let side_on = roomy && ctx.data(|d| d.get_temp::<bool>(egui::Id::new(SIDE_KEY))).unwrap_or(false);
            let main = if side_on { full.with_max_x(full.right() - SIDE_W) } else { full };

            let bar = egui::Rect::from_min_size(main.min, egui::vec2(main.width(), size::TOOLBAR));
            let drag = ui.interact(bar, egui::Id::new("shell:toolbar"), egui::Sense::click_and_drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag.double_clicked() {
                let zoomed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!zoomed));
            }

            let row = egui::Rect::from_x_y_ranges(column(main), bar.y_range());
            let trail_w = ctx.data(|d| d.get_temp::<f32>(egui::Id::new(TRAIL_KEY))).unwrap_or(0.0);
            let lead_right = row.right() - if trail_w > 0.0 { trail_w + space::LG } else { 0.0 };
            let mut slot = |salt: &str, rect: egui::Rect, layout: Layout| {
                let mut child = ui.new_child(egui::UiBuilder::new().id_salt(salt).max_rect(rect).layout(layout));
                child.spacing_mut().item_spacing.x = space::SM;
                child
            };
            let lead = slot("shell:lead", row.with_max_x(lead_right.max(row.left())), Layout::left_to_right(Align::Center));
            let trail = slot("shell:trail", row, Layout::right_to_left(Align::Center));
            BAR.set(Some(Bar { lead, trail }));

            if side_on {
                let pane = full.with_min_x(main.right());
                ui.painter().rect_filled(pane, 0.0, colour::CHROME());
                ui.painter().vline(pane.left() + 0.5, pane.y_range(), egui::Stroke::new(1.0, colour::LINE_SOFT()));
                let inner = pane.with_min_x(pane.left() + 1.0);
                SIDE.set(Some(ui.new_child(egui::UiBuilder::new().id_salt(SIDE_KEY).max_rect(inner).layout(Layout::top_down(Align::Min)))));
            }

            let below = egui::Rect::from_min_max(egui::pos2(main.left(), bar.bottom()), main.max);
            let mut scroller = ui.new_child(egui::UiBuilder::new().id_salt("shell:body").max_rect(below).layout(Layout::top_down(Align::Min)));
            let out = egui::ScrollArea::vertical()
                .auto_shrink(false)
                .content_margin(egui::Margin {
                    left: space::XXL as i8,
                    right: space::XXL as i8,
                    top: space::MD as i8,
                    bottom: space::XXL as i8,
                })
                .show(&mut scroller, |ui| {
                    centred(ui, body);
                    edge_scroll(ui);
                });
            let line = if out.state.offset.y > 0.5 { colour::LINE() } else { colour::LINE_SOFT() };
            ui.painter().hline(main.x_range(), bar.bottom() - 0.5, egui::Stroke::new(1.0, line));

            let mut discard = false;
            if let Some(Bar { trail, .. }) = BAR.take() {
                let used = (row.right() - trail.min_rect().left()).max(0.0);
                discard |= (used - trail_w).abs() > 0.5;
                ctx.data_mut(|d| d.insert_temp(egui::Id::new(TRAIL_KEY), used));
            }
            SIDE.take();
            let wants = WANTS_SIDE.replace(false);
            discard |= roomy && wants != side_on;
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new(SIDE_KEY), wants);
                match TITLE_SEEN.take() {
                    Some(seen) => {
                        d.insert_temp(egui::Id::new(TITLE_KEY), seen);
                    }
                    None => {
                        d.remove::<bool>(egui::Id::new(TITLE_KEY));
                    }
                }
            });
            if discard {
                ctx.request_discard("shell layout");
            }
        });
}

pub fn side_fits() -> bool {
    ROOMY.get()
}

fn in_bar<R>(ui: &mut Ui, trailing: bool, f: impl FnOnce(&mut Ui) -> R) -> R {
    match BAR.take() {
        Some(mut bar) => {
            let r = f(if trailing { &mut bar.trail } else { &mut bar.lead });
            BAR.set(Some(bar));
            r
        }
        None if trailing => ui.with_layout(Layout::right_to_left(Align::Center), f).inner,
        None => ui.horizontal(f).inner,
    }
}

pub fn toolbar<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    in_bar(ui, false, f)
}

pub fn toolbar_trailing<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    in_bar(ui, true, f)
}

pub fn title_seen(ui: &Ui, title: egui::Rect) {
    TITLE_SEEN.set(Some(title.bottom() > ui.clip_rect().top() + space::XS));
}

pub fn crumbs(ui: &mut Ui, back: &str, current: &str) -> bool {
    let seen = ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new(TITLE_KEY))).unwrap_or(false);
    toolbar(ui, |ui| {
        let clicked = back_button(ui, back).clicked();
        let t = super::motion::to(ui, egui::Id::new("shell:crumb-title"), !seen, super::motion::BASE);
        if t > 0.001 && !current.is_empty() {
            ui.label(RichText::new("/").size(text::BODY).color(colour::TEXT_FAINT().gamma_multiply(t)));
            ui.add(
                egui::Label::new(
                    RichText::new(current)
                        .size(text::BODY)
                        .family(egui::FontFamily::Name(super::theme::SEMIBOLD.into()))
                        .color(colour::TEXT().gamma_multiply(t)),
                )
                .truncate()
                .selectable(false),
            );
        }
        clicked
    })
}

fn back_button(ui: &mut Ui, label: &str) -> Response {
    let font = egui::FontId::proportional(text::BODY);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, colour::TEXT_MUTED());
    let w = space::XS + size::ICON_COL + galley.size().x + space::SM;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(w, size::CONTROL), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let response = super::motion::operable(ui, response, radius::SM as f32);
    let hot = response.hovered() || response.has_focus();
    let fill = super::motion::hover_fill(ui, response.id.with("fill"), hot, colour::TRANSPARENT(), colour::SURFACE_HOVER());
    let ink = if hot { colour::TEXT() } else { colour::TEXT_MUTED() };
    let p = ui.painter();
    if fill != colour::TRANSPARENT() {
        p.rect_filled(rect, radius::SM as f32, fill);
    }
    p.text(
        egui::pos2(rect.left() + space::XS + size::ICON_COL / 2.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        egui_phosphor::regular::CARET_LEFT,
        egui::FontId::proportional(text::HEADING),
        ink,
    );
    p.galley(egui::pos2(rect.left() + space::XS + size::ICON_COL, rect.center().y - galley.size().y / 2.0), galley, ink);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

const EDGE_SCROLL_GAIN: f32 = 10.0;
const EDGE_SCROLL_MIN: f32 = 120.0;
const EDGE_SCROLL_MAX: f32 = 3000.0;

pub fn edge_scroll(ui: &Ui) {
    let ctx = ui.ctx();
    if !drag_selecting(ctx) {
        return;
    }
    let Some(pointer) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let view = ui.clip_rect();
    let past = if pointer.y < view.top() {
        pointer.y - view.top()
    } else if pointer.y > view.bottom() {
        pointer.y - view.bottom()
    } else {
        0.0
    };
    let wheel = if view.contains(pointer) {
        ctx.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y))
    } else {
        0.0
    };
    let edge = if past == 0.0 {
        0.0
    } else {
        let speed = (past.abs() * EDGE_SCROLL_GAIN).clamp(EDGE_SCROLL_MIN, EDGE_SCROLL_MAX);
        -past.signum() * speed * ctx.input(|i| i.stable_dt)
    };
    if edge + wheel != 0.0 {
        ui.scroll_with_delta_animation(egui::vec2(0.0, edge + wheel), egui::style::ScrollAnimation::none());
    }
}

fn drag_selecting(ctx: &egui::Context) -> bool {
    let Some(dragged) = ctx.dragged_id() else { return false };
    let labels = ctx
        .plugin_opt::<egui::text_selection::LabelSelectionState>()
        .is_some_and(|p| p.lock().has_selection());
    labels || (ctx.text_edit_focused() && ctx.memory(|m| m.focused()) == Some(dragged))
}

pub fn selectable(ui: &mut Ui, label: egui::Label) -> (egui::Pos2, std::sync::Arc<egui::Galley>, Response) {
    let (pos, galley, response) = label.selectable(true).layout_in_ui(ui);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), galley.text()));
    let view = ui.clip_rect();
    let unreached = ui.ctx().pointer_interact_pos().is_some_and(|p| {
        (p.y > view.bottom() && response.rect.top() > p.y) || (p.y < view.top() && response.rect.bottom() < p.y)
    });
    if !unreached {
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            &response,
            pos,
            galley.clone(),
            ui.visuals().text_color(),
            egui::Stroke::NONE,
        );
    }
    (pos, galley, response)
}

pub fn page_title(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    trailing: impl FnOnce(&mut Ui),
) {
    toolbar(ui, |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(title)
                    .size(text::CARD)
                    .family(egui::FontFamily::Name(super::theme::SEMIBOLD.into()))
                    .color(colour::TEXT()),
            )
            .truncate()
            .selectable(false),
        );
        if !subtitle.is_empty() {
            ui.add(
                egui::Label::new(RichText::new(subtitle).size(text::SMALL).color(colour::TEXT_MUTED()))
                    .truncate()
                    .selectable(false),
            );
        }
    });
    toolbar_trailing(ui, trailing);
}

/// A section heading with something trailing on the right — a count, a live
/// pill, an action. The task view rebuilt this inline because `section` takes
/// a label and nothing else.
pub fn section_with(ui: &mut Ui, label: &str, trailing: impl FnOnce(&mut Ui)) {
    ui.add_space(space::LG);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(text::SMALL)
                .family(egui::FontFamily::Name(super::theme::MEDIUM.into()))
                .color(colour::TEXT_MUTED()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), trailing);
    });
    ui.add_space(space::SM);
}

/// A section heading with a count beside it, the count a shade fainter.
///
/// Two views folded the count into the label string because nothing offered
/// this; the result was a count in the same tone as its heading, which reads
/// as part of the title.
pub fn section_count(ui: &mut Ui, label: &str, count: usize) {
    section_count_with(ui, label, count, |_| {});
}

/// A section heading, its count, and something on the right.
///
/// The trailing slot is why this went unused: two views needed a "View all"
/// or a matched-disciplines note beside the heading, `section_count` offered
/// nowhere to put it, so both hand-rolled the whole thing and lost the fainter
/// count in the process.
pub fn section_count_with(
    ui: &mut Ui,
    label: &str,
    count: usize,
    trailing: impl FnOnce(&mut Ui),
) {
    ui.add_space(space::LG);
    ui.horizontal(|ui| {
        // The count belongs to its label; at the page's default spacing the
        // two drifted apart and read as a heading and a stray number.
        ui.spacing_mut().item_spacing.x = space::XS;
        ui.label(
            RichText::new(label)
                .size(text::SMALL)
                .family(egui::FontFamily::Name(super::theme::MEDIUM.into()))
                .color(colour::TEXT_MUTED()),
        );
        ui.label(
            RichText::new(count.to_string())
                .size(text::SMALL)
                .color(colour::TEXT_FAINT()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), trailing);
    });
    ui.add_space(space::SM);
}

/// A section heading inside a page body.
/// A hairline between two stacked sections.
///
/// A labelled heading alone was not enough separation on the task page: four
/// sections down one column at the same weight read as one long column with
/// words in it. The rule is what says "this is a different thing".
pub fn divider(ui: &mut Ui) {
    ui.add_space(space::LG);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 1.0),
        egui::Sense::hover(),
    );
    ui.painter().hline(rect.x_range(), rect.center().y, egui::Stroke::new(1.0, colour::LINE()));
}

/// Which half of a railed page's content is being asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The title and its actions.
    Header,
    /// Everything under them.
    Body,
}

/// A page split into a content column and a properties rail.
///
/// The rail is Linear's shape and it earns its place: status, priority and
/// owner are facts you glance at, not prose you read, so they do not belong
/// in the reading column.
///
/// Below `RAIL_AT` there is not room for both, and the rail goes between the
/// page's header and its body — title first, so you know what you are looking
/// at; then its properties, which are what you opened it to check; then the
/// long part. Putting the rail above everything worked for a task's six rows
/// and buried a project's name a full screen down under its people list.
///
/// `content` is called twice, `Header` then `Body`, which is what lets the
/// rail sit between them without either half borrowing the page's state
/// twice.
pub fn with_rail(
    ui: &mut Ui,
    mut content: impl FnMut(&mut Ui, Part),
    rail: impl FnOnce(&mut Ui),
) {
    if PANE.get() {
        content(ui, Part::Header);
        properties(ui, rail);
        content(ui, Part::Body);
        return;
    }
    WANTS_SIDE.set(true);
    match SIDE.take() {
        Some(mut side) => {
            content(ui, Part::Header);
            content(ui, Part::Body);
            egui::ScrollArea::vertical()
                .id_salt(SIDE_KEY)
                .auto_shrink(false)
                .content_margin(egui::Margin {
                    left: space::LG as i8,
                    right: space::LG as i8,
                    top: ((size::TOOLBAR - size::CONTROL) / 2.0) as i8,
                    bottom: space::LG as i8,
                })
                .show(&mut side, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().interact_size.x = size::PICKER_W;
                    rail(ui);
                });
        }
        None => {
            content(ui, Part::Header);
            properties(ui, rail);
            content(ui, Part::Body);
        }
    }
}

fn properties(ui: &mut Ui, rail: impl FnOnce(&mut Ui)) {
    let key = egui::Id::new(PROPS_KEY);
    let open = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    ui.add_space(space::LG);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), size::ROW), egui::Sense::click());
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Properties");
        info.selected = Some(open);
        info
    });
    let response = super::motion::operable(ui, response, radius::SM as f32);
    let hot = response.hovered() || response.has_focus();
    let turn = super::motion::to(ui, key.with("turn"), open, super::motion::FAST);
    let ink = if hot { colour::TEXT() } else { colour::TEXT_MUTED() };
    let p = ui.painter();
    super::glyph::caret(p, egui::pos2(rect.left() + 5.0, rect.center().y), text::BODY, turn, ink);
    p.text(
        egui::pos2(rect.left() + space::LG, rect.center().y),
        egui::Align2::LEFT_CENTER,
        "Properties",
        egui::FontId::new(text::SMALL, egui::FontFamily::Name(super::theme::MEDIUM.into())),
        ink,
    );
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(key, !open));
    }
    if open {
        ui.add_space(space::XS);
        rail_surface(ui, rail);
    }
    ui.add_space(space::SM);
    let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(line.x_range(), line.center().y, egui::Stroke::new(1.0, colour::LINE_SOFT()));
}

/// Content width at which the properties rail sits beside the content rather
/// than under it. Below this the reading column would be narrower than the
/// rail, which is the wrong way round.
const RAIL_AT: f32 = 760.0;

fn rail_surface(ui: &mut Ui, rail: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.set_width(ui.available_width());
        // Every picker in the rail is one width, so Status, Priority, the
        // dates and Labels line up as a column of equal controls.
        ui.spacing_mut().interact_size.x = size::PICKER_W;
        rail(ui);
    });
}

/// One row of the properties rail: a muted label, then the value.
///
/// The label column is fixed so every value in the rail starts at the same x
/// — a ragged left edge down a list of facts is the thing that makes a rail
/// look like a pile.
pub fn property(ui: &mut Ui, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(size::CONTROL);
        ui.spacing_mut().item_spacing.x = space::SM;
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(PROPERTY_LABEL_W, size::CONTROL),
            egui::Sense::hover(),
        );
        ui.painter().text(
            egui::pos2(rect.left(), rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(text::SMALL),
            colour::TEXT_MUTED(),
        );
        value(ui);
    });
    ui.add_space(space::XS);
}

/// Wide enough for "Department", which is the longest label the rail carries.
const PROPERTY_LABEL_W: f32 = 82.0;

pub fn section(ui: &mut Ui, label: &str) {
    ui.add_space(space::LG);
    ui.label(
        RichText::new(label)
            .size(text::SMALL)
            .family(egui::FontFamily::Name(super::theme::MEDIUM.into()))
            .color(colour::TEXT_MUTED()),
    );
    ui.add_space(space::SM);
}
