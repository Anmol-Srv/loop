# 008 — Settled and snoozed Inbox rows slide out and the gap closes

- **Status**: TODO
- **Commit**: 8255085 (the working tree also has uncommitted fixes; line numbers match that tree)
- **Severity**: LOW (additive; prevents a jarring change)
- **Category**: Missed opportunities
- **Depends on**: 001 (`motion::ease_out`, `motion::ease_in_out`, `motion::still`)
- **Estimated scope**: 1 file (`src/desktop/views/inbox.rs`), ~70 lines

## Problem

Settling or snoozing an Inbox row removes it from the cached list optimistically, and the row vanishes on the next frame. Every row below jumps up 54 px at once, which makes it hard to see what happened and where your place in the list went.

```rust
// src/desktop/views/inbox.rs:180 — current (shift, called by settle/snooze)
fn shift(net: &mut Net, to: View, ids: &[String]) {
    ...
    for from in VIEWS.into_iter().filter(|v| *v != to) {
        ...
        net.edit(from.key(), |d| {
            if let Some(items) = d.get_mut("items").and_then(Value::as_array_mut) {
                items.retain(|i| { ... !hit });
            }
        });
```

The actions are handled with a context in hand (`inbox.rs:411-421`):

```rust
Some(Act::Settle(id)) => {
    let n = next(&id);
    w::popup(&ctx, w::Popup::new(w::PopTone::Ok, "Settled.").undo(id.clone()));
    settle(net, vec![id]);
    n
}
Some(Act::Snooze(id, until)) => {
    let n = next(&id);
    w::popup(&ctx, w::Popup::new(w::PopTone::Ok, format!("Snoozed until {}.", when(until))).undo(id.clone()));
    snooze(net, vec![id], until);
    n
}
```

Rows are drawn in `list_pane` (`inbox.rs:443`) by the loop at `inbox.rs:530-541`. Each row is `row(ui, r, view, selected, going)` (`inbox.rs:594`), with height `ROW_H = 54.0`. The view state is `struct State` at `inbox.rs:65`, a thread-local.

## Target

- **Mouse-initiated settle or snooze** (the Settle and Snooze buttons above the open item, or the row's right-click menu): the row stays in the list as a non-interactive ghost for **0.28 s**:
  - 0.00–0.14 s: its content slides **16 px left** and fades to 0 with `motion::ease_out` (`cubic-bezier(0.23, 1, 0.32, 1)`).
  - 0.10–0.28 s: its height collapses from 54 to 0 with `motion::ease_in_out` (`cubic-bezier(0.77, 0, 0.175, 1)`), so the rows below glide up.
- **Keyboard-initiated** (E, S and other shortcuts): **no animation**. The row disappears at once, as today. Triage by keyboard happens many times a session and must never wait on motion.
- The selection moves to the next row immediately, as today. The ghost never takes clicks or keyboard focus, and never delays the action, toast or Undo.
- Undo during the ghost removes the ghost at once and the row returns where it was.
- **Reduced motion** (`motion::still(ctx)`): no ghost.

## Repo conventions to follow

- View-local state lives in the `STATE` thread-local (`inbox.rs:72`).
- Animation values come from `motion::ease_out` and `motion::ease_in_out` (plan 001).
- No code comments.

## Steps

1. Add to `struct State`: `leaving: Vec<(usize, Value, f64)>`, holding the index in the **new** list, the row, and the start time. `State` derives `Default`, so the `Vec` defaults to empty.
2. Add a helper:

```rust
fn leave(ctx: &egui::Context, net: &Net, id: &str) {
    let keyed = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })));
    if keyed || crate::desktop::design::motion::still(ctx) {
        return;
    }
    let Some((at, row)) = net
        .data(View::Inbox.key())
        .and_then(|d| d.get("items"))
        .and_then(Value::as_array)
        .and_then(|a| a.iter().position(|i| str_at(i, "taskId") == id).map(|at| (at, a[at].clone())))
    else {
        return;
    };
    let now = ctx.input(|i| i.time);
    STATE.with(|s| s.borrow_mut().leaving.push((at, row, now)));
}
```

   Call `leave(&ctx, net, &id);` as the first line of both the `Act::Settle(id)` and `Act::Snooze(id, until)` arms, before `settle` or `snooze` mutate the list. If `net.data` has a different name or signature, mirror how `counts()` reads `net.data(LIST)` at `inbox.rs:100`.
3. In `list_pane`, before the row loop:
   - Prune finished ghosts: `STATE.with(|s| s.borrow_mut().leaving.retain(|(_, _, t)| now - t < 0.28))`.
   - Clone the ghosts for this frame.
   - If any remain, `ui.ctx().request_repaint()`.
   - Only do this when `view == View::Inbox`.
4. In the row loop, track the row index `i`. Before drawing row `i`, draw every ghost whose index equals `i`. After the loop, draw ghosts whose index is at least `rows.len()` (a ghost leaving from the end). To draw a ghost with `age = now - t`:

```rust
let slide = crate::desktop::design::motion::ease_out((age / 0.14).clamp(0.0, 1.0));
let fold = crate::desktop::design::motion::ease_in_out(((age - 0.10) / 0.18).clamp(0.0, 1.0));
let h = ROW_H * (1.0 - fold);
let (slot, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
let face = egui::Rect::from_min_size(slot.min + egui::vec2(-16.0 * slide, 0.0), egui::vec2(slot.width(), ROW_H));
let mut ghost = ui.new_child(egui::UiBuilder::new().id_salt(("leaving", str_at(&r, "taskId"))).max_rect(face));
ghost.set_clip_rect(slot.intersect(ui.clip_rect()));
ghost.set_opacity(1.0 - slide);
ghost.disable();
let _ = row(&mut ghost, &r, view, false, false);
```

   The ghost is drawn with the same `row` painter, so it looks identical, and it is clipped to the shrinking slot.
5. In `pub fn undo(net, id)` (`inbox.rs:139`), remove any ghost with that `taskId` first: `STATE.with(|s| s.borrow_mut().leaving.retain(|(_, r, _)| str_at(r, "taskId") != id));`.
6. Day group headers ("Today" / "Earlier") are drawn from the live rows only. A ghost never adds or keeps a header.

## Boundaries

- Do NOT change `settle`, `snooze`, `shift`, `restore`, the Undo toast, the selection logic (`next`), or `row`'s look.
- Do NOT animate keyboard-initiated actions, Snoozed or Settled views, or bulk actions (out of scope).
- No code comments, no dependencies. If the action arms or the row loop differ from the excerpts, STOP and report.

## Verification

- **Mechanical**: `cargo build -q --features app`. Then run the full suite (`PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast`) and confirm there are no failures beyond those already failing at the stamped commit. The Inbox UI tests in `tests/intake_ui.rs` settle by key and button and query rows by label. A disabled ghost exposes the same label for 0.28 s, so if a test fails on "two rows with this label", step the harness 20 frames after the action before asserting.
- **Feel check** (run `acp-app` with several Inbox rows):
  - Select a row and click Settle above it (or right-click the row and pick Settle). It slips left and fades while the rows below glide up into its place, and the next row is already selected.
  - Press E on a row. It disappears instantly; no slide.
  - Settle with the mouse, then press Undo in the toast within a quarter second. The row is back where it was with no double.
  - Settle the last row. The empty state appears after the ghost folds (and plan 006's moment plays, if it has landed).
  - For slow motion, temporarily multiply 0.28, 0.14, 0.10 and 0.18 by 5 (do not commit).
  - With `AIRTRIBE_REDUCE_MOTION=1`, rows vanish instantly.
- **Done when**: mouse-initiated settles never make the list jump, and keyboard triage stays instant.
