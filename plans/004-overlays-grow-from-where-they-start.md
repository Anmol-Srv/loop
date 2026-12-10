# 004 — Dialogs rise from the centre, menus grow from their trigger, group carets turn

- **Status**: TODO
- **Commit**: 8255085 (the working tree also has uncommitted fixes; line numbers match that tree)
- **Severity**: MEDIUM
- **Category**: Physicality & origin, Cohesion
- **Depends on**: 001 (`motion::ease_out`, `motion::still`, `motion::to`)
- **Estimated scope**: 3 files (`views/agents.rs`, `design/viz.rs`, `views/mytasks.rs`), ~70 lines

## Problem

1. **Dialogs only fade.** All 15 dialogs share one helper, and egui's `Area` default `fade_in` ramps opacity only, over `animation_time`, with no sense of depth. The backdrop is painted inside the same area, so scaling the area would also shrink the backdrop and expose the page at the edges.

```rust
// src/desktop/views/agents.rs:1184 — current
pub(super) fn dialog(
    ctx: &egui::Context,
    id: &str,
    width: f32,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::ModalResponse<()> {
    egui::Modal::new(egui::Id::new(id))
        .backdrop_color(colour::CANVAS().gamma_multiply(0.7))
        .frame(
            egui::Frame::new()
                .fill(colour::SURFACE())
                .stroke(egui::Stroke::new(1.0, colour::LINE_STRONG()))
                .corner_radius(radius::LG)
                .inner_margin(egui::Margin::same(space::XL as i8)),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            add(ui);
        })
}
```

2. **Menus only fade.** `src/desktop/design/viz.rs` opens every menu through `egui::Popup`, at seven sites: `617` (`select_styled`), `732` (tag picker), `947` (row "More actions" menu), `960` (`context_menu`), `972` (`click_menu`), `989` (`menu_above`) and `1391` (`date_picker`). Each one appears in place with an opacity fade and no origin.

3. **Group headers swap icons.** On My work, a group header (`src/desktop/views/mytasks.rs:904`) switches between two arrow icons, while the Properties header (`src/desktop/design/shell.rs:980`) and agent sections (`src/desktop/design/agent.rs:466`) rotate one painted caret:

```rust
// mytasks.rs:904 — current
p.text(
    egui::pos2(x + space::SM, rect.center().y),
    egui::Align2::CENTER_CENTER,
    if open { icon::CARET_DOWN } else { icon::CARET_RIGHT },
    egui::FontId::proportional(text::SMALL),
    if hot { colour::TEXT_2() } else { colour::TEXT_FAINT() },
);
```

## Target

- **Dialogs**: scale from **0.96 to 1.0** about the screen centre over **200 ms** with `motion::ease_out` (`cubic-bezier(0.23, 1, 0.32, 1)`). egui's existing opacity fade stays. The backdrop moves to its own layer underneath, never scales, and fades in over the same 200 ms. A centred origin is correct for dialogs.
- **Menus**: scale from **0.97 to 1.0** over **150 ms** with `motion::ease_out`, starting from the edge of the menu nearest the trigger:
  - A menu below its trigger grows from its top edge, at the trigger's centre x clamped into the menu.
  - A menu above its trigger grows from its bottom edge.
  - A context menu grows from its top-left corner, which is the pointer.
  - egui's opacity fade stays.
- **Carets**: the group header draws the same rotating caret as Properties. It turns over `motion::FAST` (0.12 s).
- **Reduced motion** (`motion::still(ctx)`): no scale. The transform stays identity, and the backdrop is painted at full strength at once.
- The palette (⌘K) stays instant (plan 001). Do not touch it.

## Repo conventions to follow

- egui 0.36.2 transforms a whole layer with `ctx.set_transform_layer(layer_id, egui::emath::TSTransform::new(translation, scaling))`, where a point `p` maps to `scaling * p + translation`. Scaling about an origin `o` by `s` is `TSTransform::new(o.to_vec2() * (1.0 - s), s)`. The transform persists until it is set again, so reset it to `TSTransform::IDENTITY` once the animation ends. It also transforms pointer input, so hit-testing stays correct mid-animation.
- To detect "opened this frame", use `!ctx.memory(|m| m.areas().visible_last_frame(&layer_id))`, then store the open time in temp data.
- Carets come from `crate::desktop::design::glyph::caret(p, centre, size, turn, ink)`. `shell.rs:980` is the exemplar: `let turn = super::motion::to(ui, key.with("turn"), open, super::motion::FAST);`.
- No code comments.

## Steps

1. In `src/desktop/design/motion.rs`, add one shared helper that the dialogs and menus both use:

```rust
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
```

2. **Dialogs** (`agents.rs:1184`):
   - Change `.backdrop_color(colour::CANVAS().gamma_multiply(0.7))` to `.backdrop_color(egui::Color32::TRANSPARENT)`, and keep the modal's response in a variable.
   - After `.show(...)`, compute `let t = super::super::design::motion::grow(ctx, modal.response.layer_id, ctx.content_rect().center(), 0.96, 0.20);`. If that path doesn't compile in this module, use the path `agents.rs` already uses for `motion`.
   - Paint the scrim on its own layer below the modal: `ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new((id, "scrim")))).rect_filled(ctx.content_rect(), 0.0, colour::CANVAS().gamma_multiply(0.7 * t));`.
   - Return the modal response unchanged. Clicking outside must still close: `ModalResponse::should_close` uses the modal's own backdrop response, which still exists, only transparent.

3. **Menus** (`viz.rs`): add a private helper next to `menu_frame`:

```rust
fn grow_menu<R>(ctx: &egui::Context, shown: &Option<egui::InnerResponse<R>>, trigger: egui::Rect) {
    let Some(r) = shown else { return };
    let menu = r.response.rect;
    let x = trigger.center().x.clamp(menu.left(), menu.right());
    let origin = if menu.top() >= trigger.center().y { egui::pos2(x, menu.top()) } else { egui::pos2(x, menu.bottom()) };
    super::motion::grow(ctx, r.response.layer_id, origin, 0.97, 0.15);
}
```

   At each of the seven sites, bind the `Option<InnerResponse<_>>` that `.show(...)` returns and call `grow_menu(ui.ctx() /* or response.ctx */, &shown, trigger_rect)` before the existing code uses it:
   - `select_styled` (617), the "More actions" menu (947), `click_menu` (972), `menu_above` (989) and `date_picker` (1391): `trigger_rect = response.rect`.
   - Tag picker (732): `trigger_rect = trigger.rect`.
   - `context_menu` (960): `trigger_rect = egui::Rect::from_min_size(r.response.rect.left_top(), egui::Vec2::ZERO)`, computed inside the `if let Some(r)`, so it grows from the pointer corner.
   - Where a site already keeps the return value (for example `let shown = egui::Popup::menu(&trigger)` at 732, or a function that returns `.is_some()`), reuse it and keep the existing return value intact.

4. **Caret** (`mytasks.rs` `group_header`): replace the `p.text(... CARET_DOWN / CARET_RIGHT ...)` call with:

```rust
let turn = motion::to(ui, response.id.with("turn"), open, motion::FAST);
crate::desktop::design::glyph::caret(
    ui.painter(),
    egui::pos2(x + space::SM, rect.center().y),
    text::SMALL,
    turn,
    if hot { colour::TEXT_2() } else { colour::TEXT_FAINT() },
);
```

   Compute `turn` before `let p = ui.painter();`, or re-borrow the painter, to satisfy the borrow checker. Remove `icon::CARET_DOWN` and `icon::CARET_RIGHT` from this function only.

## Boundaries

- Do NOT change any menu's contents, width, alignment, gap, close behaviour or frame.
- Do NOT touch `palette.rs` or the toasts (plan 003).
- Do NOT change dialog sizes or contents.
- No code comments, no dependencies. If a site differs from the excerpts, STOP and report it rather than guessing.

## Verification

- **Mechanical**: `cargo build -q --features app`. Then run the full suite (`PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast`) and confirm there are no failures beyond those already failing at the stamped commit. `tests/settings_ui.rs` and `tests/agent_sessions_ui.rs` click inside dialogs and menus right after opening, so they must still pass (the transform also maps input).
- **Feel check** (run `acp-app`):
  - Open a markdown attachment, or Settings › Members › "Invite someone". The dialog rises gently from slightly smaller, the dim backdrop fades in behind it, and the page edges never flash.
  - Open the Status picker in Properties. The menu grows down from the picker, not from its own centre. Right-click an Inbox row: the context menu grows from the pointer corner. The "Filter" menu near the bottom of a short window opens upward and grows from its bottom edge.
  - Open and close a menu rapidly. Every open starts at 0.97 and nothing gets stuck scaled. After 150 ms, hover targets line up exactly with the items.
  - Fold and unfold a group on My work. The arrow turns rather than swapping.
  - For slow motion, temporarily pass `2.0` as `secs` in both calls (do not commit).
  - With `AIRTRIBE_REDUCE_MOTION=1`, dialogs and menus appear at full size and the backdrop appears at once.
- **Done when**: no overlay appears without an origin, and no transform is left non-identity after its animation ends. Add a temporary `eprintln!` of the transform after 1 s if you need to confirm this, then remove it.
