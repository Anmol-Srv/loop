# 005 — The Done moment: the tracker fills, the tick draws itself, a small burst

- **Status**: TODO
- **Commit**: 8255085 (the working tree also has uncommitted fixes; line numbers match that tree)
- **Severity**: LOW (additive delight)
- **Category**: Missed opportunities
- **Depends on**: 001 (`motion::ease_out`, `motion::ease_in_out`, `motion::still`)
- **Estimated scope**: 4 files (`design/agent.rs`, `design/glyph.rs`, `views/agent_session.rs`, `views/agents.rs`, plus one sentence in `design/motion.rs`), ~110 lines

## Problem

A task reaching Done is the happiest moment in the product. So is an agent making first contact in the connect flow. Both are drawn by `stepper` in `src/desktop/design/agent.rs:326`, and when that happens the step simply flips: a filled node and a static tick, with nothing to mark it.

```rust
// src/desktop/design/agent.rs:349 — current
if done {
    let (fill, mark) = if complete && i == current {
        (colour::OK_BG(), colour::OK())
    } else {
        (colour::SURFACE_ACTIVE(), colour::TEXT_2())
    };
    p.circle_filled(c, NODE / 2.0, fill);
    glyph::tick(p, c, NODE * 0.62, mark);
} else if now {
    ...
}
...
if i + 1 < steps.len() {
    let (link, _) = ui.allocate_exact_size(vec2(LINK_W, NODE), Sense::hover());
    let ink = if i < current { colour::LINE_STRONG() } else { colour::LINE() };
    ui.painter().hline(link.x_range(), link.center().y, Stroke::new(1.0, ink));
}
```

Callers:
- `src/desktop/views/agent_session.rs:147`: `face::stepper(ui, &steps, current, complete, tone);` (the task's Handed off → Working → In review → Done).
- `src/desktop/views/agents.rs:1229`: `face::stepper(ui, &steps, at, done, colour::INFO());` (the connect dialog's Name it → Paste the prompt → First contact).

The header of `src/desktop/design/motion.rs` says "Nothing in this app animates for decoration — the audit's product register is explicit that users are in a task and will not wait for choreography." The owner has now asked for delight in rare moments, so that sentence goes. The page-load sentence stays.

## Target

The moment plays **only when the step changes while the page is on screen**. It never plays when a page opens on a task that is already done, and it never blocks interaction. Times are seconds from the change (`age`):

- **Advance (any step, including Done)**:
  - The link leading into the newly reached node draws from left to right over 0.00–0.30 s with `motion::ease_in_out` (`cubic-bezier(0.77, 0, 0.175, 1)`). The strong ink grows across the faint line.
  - The node's filled disc grows from 0.6 to 1.0 of its radius over 0.20–0.52 s with `emath::easing::back_out` (a small overshoot, around 10%).
- **Complete (`complete` just became true)**:
  - The tick draws itself over 0.30–0.54 s with `motion::ease_out`. The short stroke covers the first 35% of progress and the long stroke the rest.
  - A ring expands from radius `NODE / 2` to `NODE * 1.6` over 0.30–0.75 s with `ease_out`. Its stroke is 1.5 px `colour::OK()`, with alpha falling from 0.6 to 0.
  - Eight particles at angles `k * 45° + 22.5°` move from `NODE * 0.6` to `NODE * 1.5` from the centre over 0.30–0.75 s with `ease_out`. Their radius shrinks from 1.6 to 0, and they alternate `colour::OK()` and `colour::ACCENT()`.
- Ask for repaints only while `age < 0.8`.
- **Reduced motion** (`motion::still(ctx)`): no moment. Draw the final state directly.

## Repo conventions to follow

- Animation state lives in egui temp data keyed by `Id` (see `settings.rs:294`, `pane_fade`).
- Painting uses the `glyph` helpers in `src/desktop/design/glyph.rs`. `glyph::tick` (line 15) is the exemplar for stroke weight: `Stroke::new((size / 8.0).clamp(1.2, 2.0), ink)` through `fn stroke`.
- No code comments.

## Steps

1. In `src/desktop/design/glyph.rs`, next to `tick`, add a partial tick that draws the same two segments up to `progress`:

```rust
pub fn tick_partial(p: &Painter, c: Pos2, size: f32, ink: Color32, progress: f32) {
    let s = size / 2.0;
    let a = pos2(c.x - s * 0.75, c.y + s * 0.02);
    let elbow = pos2(c.x - s * 0.18, c.y + s * 0.5);
    let b = pos2(c.x + s * 0.8, c.y - s * 0.62);
    let t = progress.clamp(0.0, 1.0);
    let first = (t / 0.35).min(1.0);
    p.line_segment([a, a + (elbow - a) * first], stroke(size, ink));
    if t > 0.35 {
        let second = (t - 0.35) / 0.65;
        p.line_segment([elbow, elbow + (b - elbow) * second], stroke(size, ink));
    }
}
```

   If plan 006 already added `tick_partial`, reuse it and skip this step.

2. Change `stepper`'s signature to `pub fn stepper(ui: &mut Ui, key: &str, steps: &[Step], current: usize, complete: bool, tone: Color32)`. Update both callers:
   - `agent_session.rs:147`: pass `str_of(s.task, "id").unwrap_or_default()`. `str_of` is already used in that file.
   - `agents.rs:1229`: pass `"agents:connect"`.

3. At the top of `stepper`, before `ui.horizontal`, work out the moment:

```rust
let ctx = ui.ctx().clone();
let id = egui::Id::new(("stepper", key));
let now = ctx.input(|i| i.time);
let seen = ctx.data(|d| d.get_temp::<(usize, bool, u64)>(id));
let pass = ctx.cumulative_pass_nr();
let mut moment = ctx.data(|d| d.get_temp::<(usize, bool, f64)>(id.with("moment")));
if let Some((was_at, was_done, last_pass)) = seen {
    let advanced = current > was_at || (complete && !was_done);
    if advanced && last_pass + 1 >= pass && !motion::still(&ctx) {
        moment = Some((current, complete && !was_done, now));
        ctx.data_mut(|d| d.insert_temp(id.with("moment"), moment.unwrap()));
    }
}
ctx.data_mut(|d| d.insert_temp(id, (current, complete, pass)));
let age = moment.map(|(_, _, at)| (now - at) as f32).filter(|a| *a < 0.8);
if age.is_some() {
    ctx.request_repaint();
}
let finishing = moment.is_some_and(|(_, done, _)| done) && age.is_some();
```

   `last_pass + 1 >= pass` makes the moment play only when the stepper was also drawn on the previous frame, so the page was on screen. Opening a page fresh never celebrates.

4. Inside the loop, let `fresh = age.is_some() && moment.is_some_and(|(at, _, _)| at == i)`. That is the node just reached; when `complete`, it is the current node.
   - **Link into node `i`**: links are drawn after node `i - 1`, so while drawing the link after node `i`, check `i + 1 == moment_at`. This applies only in the advance case, where the moment's second field is `false`. When that link is fresh, draw `colour::LINE()` across the full link, then `colour::LINE_STRONG()` from `link.left()` to `link.left() + link.width() * motion::ease_in_out((age / 0.30).clamp(0.0, 1.0))`.
   - **Fresh node** (`fresh`):
     - Let `pop = 0.6 + 0.4 * emath::easing::back_out(((age - 0.20) / 0.32).clamp(0.0, 1.0))`.
     - If the node is done (the `complete` case), draw its disc at radius `NODE / 2.0 * pop`.
     - If the node is the new current one (the advance case), draw its ring at radius `(NODE / 2.0 - 0.75) * pop` and its centre dot at `NODE * 0.2 * pop`.
     - When `finishing`, use `glyph::tick_partial(p, c, NODE * 0.62, mark, motion::ease_out(((age - 0.30) / 0.24).clamp(0.0, 1.0)))` in place of `glyph::tick`. Otherwise draw the full tick.
   - **When `finishing` on the completed node**, with `b = motion::ease_out(((age - 0.30) / 0.45).clamp(0.0, 1.0))` and nothing drawn while `age < 0.30`:
     - Ring: `p.circle_stroke(c, NODE / 2.0 + (NODE * 1.6 - NODE / 2.0) * b, Stroke::new(1.5, colour::OK().gamma_multiply(0.6 * (1.0 - b))))`.
     - Particles: for `k in 0..8`, angle `(k as f32) * std::f32::consts::FRAC_PI_4 + std::f32::consts::FRAC_PI_8`, distance `NODE * (0.6 + 0.9 * b)`, radius `1.6 * (1.0 - b)`, colour `if k % 2 == 0 { colour::OK() } else { colour::ACCENT() }`.
   - Paint the ring and particles before the node disc so the node sits on top.

5. In `src/desktop/design/motion.rs`, delete this sentence from the module doc comment: "Nothing in this app animates for decoration — the audit's product register is explicit that users are in a task and will not wait for choreography." Keep "There is no page-load sequence and there will not be one."

## Boundaries

- Do NOT change the stepper's static look, labels, spacing or accessibility labels.
- Do NOT animate anything when a page first opens.
- Particles must stay inside the stepper's row. `NODE * 1.6` is 22 px from the centre, so painting outside the allocated rect is fine; no layout change.
- No code comments, no dependencies. If `stepper` differs from the excerpt, STOP and report.

## Verification

- **Mechanical**: `cargo build -q --features app`. Then run the full suite (`PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast`) and confirm there are no failures beyond those already failing at the stamped commit (stepper labels such as "Done: done" are asserted in UI tests).
- **Feel check** (run `acp-app`):
  - Open a task with an agent and leave it on screen. From another client, or with `acp` against the server, move it through In review to Done. The line fills toward the node, the node pops, the tick writes itself, and a small green and teal burst fades. All of it is over in under a second.
  - Navigate away and back. Nothing plays.
  - Open a task that is already done. Nothing plays.
  - In the connect dialog, the "First contact" step celebrates the same way when the agent says hello.
  - To watch it slowly, temporarily multiply every time constant by 5 (do not commit).
  - With `AIRTRIBE_REDUCE_MOTION=1`, the final state appears directly.
- **Done when**: the moment plays exactly once per on-screen transition, never on page open, and the page idles afterwards (no continuous repaint).
