# 002 — Buttons answer a press

- **Status**: TODO
- **Commit**: 8255085 (the working tree also has uncommitted fixes; line numbers match that tree)
- **Severity**: MEDIUM
- **Category**: Physicality & origin
- **Depends on**: 001 (`motion::toward`, `motion::ease_out`)
- **Estimated scope**: 1 file, ~15 lines

## Problem

`button_with` in `src/desktop/design/widgets.rs:422` paints every app button. A pressed primary button shows exactly the colour it has at rest, so a click gives no feedback while the pointer is down:

```rust
// src/desktop/design/widgets.rs:460 — current
let pressed = enabled && response.is_pointer_button_down_on();
...
(Emphasis::Primary, _) => {
    let f = if pressed {
        colour::ACCENT()
    } else if hovered {
        colour::ACCENT_HOVER()
    } else {
        colour::ACCENT()
    };
    (f, Color32::TRANSPARENT, colour::ON_ACCENT())
}
```

The fill and stroke are painted on the full allocated `rect` (`widgets.rs:505-515`):

```rust
let p = ui.painter();
if fill != Color32::TRANSPARENT {
    p.rect_filled(rect, radius::SM as f32, fill);
}
if stroke != Color32::TRANSPARENT {
    p.rect_stroke(
        rect,
        radius::SM as f32,
        egui::Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
}
```

## Target

- While pressed, the button's face scales to **0.97** about its centre. Press-in takes **100 ms** and release takes **160 ms**, both with `motion::ease_out` (`cubic-bezier(0.23, 1, 0.32, 1)`). The press is the deliberate phase; the release settles a little slower.
- A pressed primary button's fill darkens: `colour::ACCENT().lerp_to_gamma(Color32::BLACK, 0.14)`.
- The label and icon stay where they are. The face is only 1.5% smaller on each side, so its shrinking box reads as the press.
- A keyboard activation (Space or Enter through `motion::operable`) shows no press. The pointer is not down, so `pressed` is false, which is the desired behaviour: keyboard actions do not animate.
- Reduced motion: `motion::toward` returns the end state at once, so the face snaps between 1.0 and 0.97. That is acceptable feedback with no travel.

## Repo conventions to follow

- Colour decisions happen in the `match` before any draw call (the comment in the file reads "Every colour decided here, before a single draw call.").
- Animation values come from `motion::toward(ctx, id, target, secs, curve)`, added in plan 001, keyed off the widget's `response.id`.
- No code comments.

## Steps

1. In `button_with`, directly after `let pressed = enabled && response.is_pointer_button_down_on();`, add:

```rust
let press = super::motion::toward(
    ui.ctx(),
    response.id.with("press"),
    if pressed { 1.0 } else { 0.0 },
    if pressed { 0.10 } else { 0.16 },
    super::motion::ease_out,
);
let face = rect.shrink2(rect.size() * 0.015 * press);
```

2. In the `(Emphasis::Primary, _)` arm, change the pressed colour from `colour::ACCENT()` to `colour::ACCENT().lerp_to_gamma(Color32::BLACK, 0.14)`.

3. In the paint block, replace `rect` with `face` in the `rect_filled` and `rect_stroke` calls only. Leave every other use of `rect` (label x, icon, key chip) alone.

## Boundaries

- Do NOT touch `icon_button`, `cta` or `keyed` beyond what flows through `button_with`.
- Do NOT scale text or change label positions.
- Do NOT change the Secondary, Danger, Ghost or Link colours.
- No code comments, no dependencies.
- If `button_with` does not match the excerpts, STOP and report.

## Verification

- **Mechanical**: `cargo build -q --features app`. Then run the full suite (`PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast`) and confirm there are no failures beyond those already failing at the stamped commit.
- **Feel check** (run `acp-app` against a server):
  - Press and hold "New task" or "Send answer". The box tucks in and darkens within a tenth of a second, and the text does not move.
  - Release. It eases back a touch slower than it went in.
  - Click rapidly 5 times. The animation never restarts from an end; it retargets from wherever it is.
  - Tab to a button and press Space. It acts with no press animation.
  - Temporarily use `1.0`/`1.6` as the durations (do not commit) to watch the motion slowly.
- **Done when**: every primary and secondary button visibly answers a pointer press, and keyboard activation is unchanged.
