# 003 — Toasts glide into place, leave the way they came, and swipe away

- **Status**: TODO
- **Commit**: 8255085 (the working tree also has uncommitted fixes; line numbers match that tree)
- **Severity**: MEDIUM
- **Category**: Interruptibility, Performance
- **Depends on**: 001 (`motion::toward`, `motion::ease_out`, `motion::still`)
- **Estimated scope**: 1 file (`src/desktop/design/widgets.rs`), ~60 lines changed

## Problem

The toast stack is drawn once a frame by `toasts(ctx)` at `src/desktop/design/widgets.rs:1017`.

1. **The stack teleports.** Each toast's slot is a running sum, and the area is anchored straight to it. When a toast is added at the bottom or one expires, every other toast jumps:

```rust
// widgets.rs:1033 — current
let mut y = space::LG;
for (p, at, id, held) in &list {
    ...
    let area = egui::Area::new(egui::Id::new(("popup", *id)))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-space::LG + (1.0 - t_in) * 28.0, -y))
    ...
    y += area.response.rect.height() + space::SM;
}
```

2. **Exits break spatial consistency.** Toasts enter from the right (`(1.0 - t_in) * 28.0`) but expire by fading in place (`alpha = t_in * (left / 0.3)`). Closing one with its X, or through its action or Undo, removes it from the list at once, so it simply vanishes:

```rust
if let Some(c) = close {
    list.retain(|x| x.2 != c);
}
```

3. **Constant 60 fps.** While any toast is visible (3 to 7 seconds), the last line asks for a frame every 16 ms even when nothing moves:

```rust
ctx.request_repaint_after(std::time::Duration::from_millis(if calm { 250 } else { 16 }));
```

## Target

- **Stack**: each toast's vertical offset retargets with `motion::toward(ctx, Id::new(("popup-y", id)), y, 0.20, motion::ease_out)`, so the stack moves smoothly into its new positions. Because `toward` starts on the target the first time, a new toast takes its slot directly and keeps its existing slide-in.
- **Exit**: over `EXIT = 0.22` s the toast moves **28 px to the right** (the direction it came from) while fading out, with `ease_out`. This applies to natural expiry and to every close (X, action, Undo, swipe). Clicking an action or Undo still fires on that same click; only the visuals leave.
- **Swipe to dismiss**: dragging a toast right moves it with the pointer. Dragging left gives way at 20% of the pointer's movement (rising friction, never a hard stop). On release it dismisses if the drag distance is over **80 px** or the drag speed is over **0.11 px/ms** (`distance / elapsed_ms`); otherwise it springs back to 0 over 0.20 s with `ease_out`. A dismissed toast continues its exit from its dragged offset.
- **Repaint**: ask for continuous frames only while something moves (entering, exiting, dragging, restacking). Otherwise sleep until the next exit starts. While a toast is hovered, check every 100 ms so the hover hold still counts.
- **Reduced motion** (`motion::still(ctx)`): no slide in, no slide out and no swipe travel; toasts appear and disappear with the current cut behaviour, and expiry and hover-hold still work.

## Repo conventions to follow

- The toast list lives in egui temp data under `egui::Id::new(POPUPS)` as `type Shown = Vec<(Popup, f64, u64, f64)>` (`widgets.rs:944`): popup, shown at, id, seconds held.
- Animation values come from `motion::toward` (plan 001), and reduced motion comes from `motion::still(ctx)`.
- No code comments.

## Steps

1. Change the stored tuple to carry a close time and a drag:

```rust
type Shown = Vec<(Popup, f64, u64, f64, Option<f64>, Option<(f32, f64)>)>;
```

   The fifth element is the time the exit started. The sixth is the current drag offset in points and the time the drag began. Update `popup()` to push `(p, at, id, 0.0, None, None)` and keep its `retain` and `truncate` logic.

2. Add `const EXIT: f64 = 0.22;` next to `POPUP_W`.

3. In `toasts`:
   - **Retain**: `list.retain(|(p, at, _, held, closing, _)| match closing { Some(c) => now - c < EXIT, None => now - at - held < lasts(p) })`.
   - **Exit progress**: `t_out` is `((now - c) / EXIT)` clamped to 0..1 when `closing` is `Some(c)`. Otherwise it is `1.0 - (left / EXIT as f32).clamp(0.0, 1.0)`, where `left` is the time remaining. Pass it through `motion::ease_out`.
   - **Opacity**: `alpha = t_in * (1.0 - t_out)`.
   - **Horizontal offset**: `dx = (1.0 - t_in) * 28.0 + drag_dx + t_out * 28.0`, where `drag_dx` is the stored drag offset, or 0.0. Anchor with `Vec2::new(-space::LG + dx, -y_now)`, where `y_now` is the value from `motion::toward` above.
   - Make the area draggable but not movable: `.movable(false).sense(egui::Sense::drag())`.
   - **While dragging** (`area.response.dragged()`):
     - Add `area.response.drag_delta().x` to the raw offset.
     - Store `raw.max(0.0) + raw.min(0.0) * 0.2` as the shown offset.
     - Record the start time on the first drag frame.
   - **When the drag stops** (`area.response.drag_stopped()`):
     - `elapsed_ms = (now - started) * 1000.0`, and `speed = offset / elapsed_ms`.
     - If `offset > 80.0 || speed > 0.11`, set `closing = Some(now)` and keep the offset so the exit continues from it.
     - Otherwise clear the drag and let the offset return to 0 with `motion::toward(ctx, Id::new(("popup-x", id)), 0.0, 0.20, motion::ease_out)`. Use `motion::snap(ctx, Id::new(("popup-x", id)), offset)` at release, so the return starts from where the toast was let go.
   - **Closing through X, action or Undo**: replace `list.retain(|x| x.2 != c)` with setting that entry's `closing = Some(now)` if it is `None`.
   - **Hover hold**: only add `dt` to `held` when `closing.is_none()`.
   - **Repaint**:
     - `moving` is true if any toast has `age < 0.2`, a `closing`, `left < EXIT`, or an active drag.
     - If `motion::still(ctx)`, keep `request_repaint_after(250 ms)`.
     - Else if `moving`, `request_repaint()`.
     - Else if a toast is hovered, `request_repaint_after(100 ms)`.
     - Otherwise `request_repaint_after` the smallest `lasts(p) - EXIT - (now - at - held)` across toasts, clamped to at least 0.
4. Under reduced motion, force `t_in = 1.0`, `t_out` to `0.0` until removal, and `dx = 0.0`.

## Boundaries

- Do NOT change `lasts`, the toast copy, the colours, the frame, or the bottom-right placement.
- Do NOT change `toast()`, `popup()` semantics, `open_later` or `take_popup_undo`, beyond the tuple change.
- Undo and action must still fire on the same click as today.
- No code comments, no dependencies. If the code differs from the excerpts, STOP and report.

## Verification

- **Mechanical**: `cargo build -q --features app`. Then run the full suite (`PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast`) and confirm there are no failures beyond those already failing at the stamped commit. `tests/intake_ui.rs` and `tests/inbox*.rs` exercise Undo toasts.
- **Feel check** (run `acp-app`; settle three Inbox rows with E quickly to stack three toasts):
  - The older toasts glide up as each new one lands. Nothing jumps.
  - Click X on the middle toast. It slides right and fades while the one above glides down into the gap.
  - Flick a toast to the right fast and short (under 80 px). It still dismisses. Drag it slowly 40 px and let go: it eases back.
  - Drag left. It barely moves.
  - Hover a toast for 10 s. It stays, then expires normally after you leave.
  - Watch Activity Monitor with one toast resting. CPU drops back to idle levels between its entry and exit.
  - With `AIRTRIBE_REDUCE_MOTION=1`, toasts appear and disappear without travel.
- **Done when**: no toast ever teleports or vanishes, the swipe works, and idle CPU is flat while a toast rests.
