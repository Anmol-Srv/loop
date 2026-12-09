# 007 — The sidebar's highlight slides, and badges pop when work arrives

- **Status**: TODO
- **Commit**: 8255085 (the working tree also has uncommitted fixes; line numbers match that tree)
- **Severity**: LOW (additive; cohesion)
- **Category**: Cohesion & tokens, Missed opportunities
- **Depends on**: 001 (`motion::toward`, `motion::snap`, `motion::ease_in_out`, `motion::ease_out`, `motion::still`)
- **Estimated scope**: 1 file (`src/desktop/design/shell.rs`), ~60 lines

## Problem

1. **The selected highlight crossfades.** Every sidebar row fades its own highlight in or out, so switching pages shows two highlights blinking, while the comment claims it reads as "one surface moving":

```rust
// src/desktop/design/shell.rs:333 — current
// The selected pill eases in, so switching tabs reads as one surface
// moving rather than two surfaces blinking.
let sel = super::motion::to(ui, response.id.with("sel"), item.selected, super::motion::BASE);
let hov = super::motion::to(
    ui,
    response.id.with("hov"),
    response.hovered() || response.has_focus(),
    super::motion::FAST,
);
let p = ui.painter();
if sel > 0.001 {
    p.rect_filled(rect, r, colour::SURFACE_ACTIVE().gamma_multiply(sel));
} else if hov > 0.001 {
    p.rect_filled(rect, r, colour::SURFACE().gamma_multiply(hov));
}
```

   The rows are drawn by the sidebar loop (`shell.rs:115-131` for the main groups and `shell.rs:143-151` for the tail rows in the bottom-up layout). The Settings page reuses `nav_item` through `nav_row` (`shell.rs:315`).

2. **Badges change silently.** When a new Inbox item arrives while the app is open, the accent badge's number just changes (`shell.rs:430-438`):

```rust
Some((galley, true)) => {
    let w = galley.size().x + space::MD;
    let badge = egui::Rect::from_center_size(
        egui::pos2(rect.right() - space::SM - w / 2.0, rect.center().y),
        egui::vec2(w, size::BADGE_H),
    );
    p.rect_filled(badge, radius::PILL as f32, colour::ACCENT());
    p.galley(badge.center() - galley.size() / 2.0, galley, colour::ON_ACCENT());
}
```

   In the narrow sidebar, the badge is an accent dot (`shell.rs:358-361`).

## Target

- **One sliding highlight** for the app sidebar:
  - Its top edge animates to the selected row's top with `motion::toward(ctx, Id::new("shell:nav-pill"), target_top, 0.18, motion::ease_in_out)` (`cubic-bezier(0.77, 0, 0.175, 1)`, 180 ms, because it moves across the screen).
  - Its height and x come from the selected row.
  - It is painted under the row contents, in `colour::SURFACE_ACTIVE()` with radius `radius::SM`.
- **It slides only when a sidebar row was clicked.** If the page changed any other way (palette, keyboard, a link, startup), it **snaps** with `motion::snap`.
- Hover tint stays per row as today. A selected row draws no hover tint, because the highlight is under it.
- The Settings page sidebar (`nav_row`) keeps today's look exactly.
- **Badge pop**, only when a row's badge number **increases** between consecutive frames while the sidebar is on screen, never on first draw:
  - The pill scales `1.0 → 1.18 → 1.0` over 320 ms: `s = 1.0 + 0.18 * (std::f32::consts::PI * motion::ease_out(age / 0.32)).sin()`. Lay out the number again at `text::CAPTION * s`.
  - A ring around the pill expands 0 → 6 px outward over 500 ms with `ease_out`. Its stroke is 1.5 px `colour::ACCENT()`, with alpha falling from 0.5 to 0.
  - The narrow sidebar dot gets the same scale and ring.
- **Reduced motion** (`motion::still(ctx)`): the highlight jumps and there is no badge pop.

## Repo conventions to follow

- Reserving paint order: add a placeholder shape first and fill it later. Use `let slot = ui.painter().add(egui::Shape::Noop);` and then `ui.painter().set(slot, egui::Shape::rect_filled(rect, r, fill));`.
- Animation values come from `motion::toward` and `motion::snap` (plan 001).
- No code comments. Delete the stale comment at `shell.rs:333-334` when you replace that code.

## Steps

1. Give `nav_item` a flag: `fn nav_item(ui: &mut Ui, item: &NavItem<'_>, narrow: bool, own_pill: bool) -> Response`.
   - `nav_row` passes `true`.
   - The sidebar's calls at `shell.rs:111`, `127` and `147` pass `false`.
   - When `own_pill` is true, keep today's `sel`/`hov` painting exactly.
   - When false: paint only the hover tint (`colour::SURFACE().gamma_multiply(hov)`) and only when `!item.selected`.
2. In the sidebar function:
   - Before the first `for (g, group)` loop (`shell.rs:115`), add `let pill = ui.painter().add(egui::Shape::Noop);` and `let mut selected_rect: Option<egui::Rect> = None;`.
   - In both loops, capture `let resp = nav_item(...)`. If `item.selected`, set `selected_rect = Some(resp.rect)`. Keep the `clicked` logic.
   - The tail loop runs inside `ui.with_layout(Layout::bottom_up(...))`. Capture `selected_rect` there too; the outer `let mut` is visible inside the closure because it is `FnOnce`.
3. After the `with_layout` block, before returning:

```rust
if let Some(target) = selected_rect {
    let ctx = ui.ctx().clone();
    let id = egui::Id::new("shell:nav-pill");
    let clicked_recently = ctx.data(|d| d.get_temp::<u64>(id.with("clicked"))).is_some_and(|p| p + 2 >= ctx.cumulative_pass_nr());
    if !clicked_recently {
        super::motion::snap(&ctx, id, target.top());
    }
    let top = super::motion::toward(&ctx, id, target.top(), 0.18, super::motion::ease_in_out);
    let rect = egui::Rect::from_min_size(egui::pos2(target.left(), top), target.size());
    ui.painter().set(pill, egui::Shape::rect_filled(rect, radius::SM as f32, colour::SURFACE_ACTIVE()));
}
```

   Wherever `clicked = Some(...)` is set, also record the click: `ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("shell:nav-pill").with("clicked"), ui.ctx().cumulative_pass_nr()));`.

   `toward` returns the target on first use, so on startup the highlight starts on the selected row with no slide.

   The tail rows and the main rows live in different layouts, but both are in the sidebar's coordinate space, so the highlight may slide between them. That is intended.
4. **Badge pop** in `nav_item`, for both wide and narrow:
   - Key `egui::Id::new(("nav-badge", item.label))`. Store `(last_badge: usize, last_pass: u64)` and a pop start time `f64`.
   - When `item.badge > last_badge && last_pass + 1 >= pass && !motion::still(ctx)`, set the pop start to `now`.
   - With `age = now - start` while `age < 0.5`:
     - Scale the pill rect with `Rect::from_center_size(center, size * s)` while `age < 0.32`.
     - Lay out the number at `text::CAPTION * s`.
     - Draw the ring: `p.rect_stroke(badge.expand(6.0 * e), radius::PILL as f32, Stroke::new(1.5, colour::ACCENT().gamma_multiply(0.5 * (1.0 - e))), StrokeKind::Outside)`, where `e = motion::ease_out(age / 0.5)`.
     - Call `ctx.request_repaint()`.
   - In narrow mode, do the same with the 3.5 px dot (`circle_filled` radius `3.5 * s`, ring `circle_stroke` radius `3.5 + 6.0 * e`).

## Boundaries

- Do NOT change the Settings sidebar look, row heights, spacing, icons, labels, hover cursor or accessibility info.
- Do NOT animate on startup, workspace switch, or page changes that did not come from a sidebar click.
- No code comments, no dependencies. If the loops differ from the cited lines, STOP and report.

## Verification

- **Mechanical**: `cargo build -q --features app`. Then run the full suite (`PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast`) and confirm there are no failures beyond those already failing at the stamped commit. Several UI tests click sidebar rows by label.
- **Feel check** (run `acp-app`):
  - Click Inbox, then Agents. One highlight glides down, accelerating then settling, in under a fifth of a second, with no double highlight mid-way.
  - Click Inbox, then Projects, rapidly. The highlight retargets mid-flight without restarting from the top.
  - Press ⌘K, type "My work", Enter. The highlight jumps; no slide.
  - With the app open, have something new land in the Inbox (an agent question, or a task assigned from another client). The badge pops once with a soft ring. Nothing plays on app launch.
  - Collapse the window under the sidebar breakpoint. The narrow sidebar highlight also slides, and its dot pops.
  - For slow motion, temporarily use 1.8 s and 3.2 s (do not commit).
  - With `AIRTRIBE_REDUCE_MOTION=1`, the highlight jumps and the badges don't pop.
- **Done when**: one highlight surface ever exists in the sidebar, it slides only on clicks, and badges pop only on in-session increases.
