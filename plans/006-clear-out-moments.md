# 006 — Inbox zero and "All clear" get their moment

- **Status**: TODO
- **Commit**: 8255085 (the working tree also has uncommitted fixes; line numbers match that tree)
- **Severity**: LOW (additive delight)
- **Category**: Missed opportunities
- **Depends on**: 001 (`motion::ease_out`, `motion::still`)
- **Estimated scope**: 3 files (`views/inbox.rs`, `views/todo.rs`, `design/glyph.rs`), ~90 lines

## Problem

Two of the best moments in the app are plain text.

The Inbox empty state (`src/desktop/views/inbox.rs:901`) is the same whether you have just triaged twenty items to zero or have simply opened an empty Inbox:

```rust
fn empty(ui: &mut egui::Ui, view: View) {
    ui.add_space(space::XXL * 2.0);
    let (title, detail) = match view {
        View::Inbox => (
            "Nothing waits on you.",
            "Filings, agent questions, plans, reviews and changes to your tasks land here. Settle one with E and it stays away until something new happens on it.",
        ),
        ...
    };
    ui.vertical_centered(|ui| {
        ui.set_max_width(420.0);
        ui.label(egui::RichText::new(title).size(text::HEADING).family(egui::FontFamily::Name(theme::SEMIBOLD.into())).color(colour::TEXT()));
        ui.add_space(space::XS);
        ui.label(egui::RichText::new(detail).size(text::SMALL).color(colour::TEXT_MUTED()));
    });
}
```

The To-do "All clear" line (`src/desktop/views/todo.rs:261`) shows a static check glyph:

```rust
fn all_clear(ui: &mut egui::Ui, done_n: usize) {
    ui.add_space(space::MD);
    ui.horizontal(|ui| {
        ui.add_space(space::MD);
        ui.spacing_mut().item_spacing.x = space::SM;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(CHECK), Sense::hover());
        ui.painter().circle_filled(r.center(), CHECK / 2.0, colour::OK().gamma_multiply(0.18));
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, icon::CHECK, egui::FontId::proportional(text::CAPTION), colour::OK());
        let what = if done_n == 1 { "1 thing" } else { "everything" };
        ui.label(RichText::new(format!("All clear. You ticked off {what}.")).size(text::SMALL).color(colour::TEXT_2()));
    });
    ui.add_space(space::MD);
}
```

## Target

A **clear-out moment** plays only when the list goes from at least one item to zero **while the page is on screen**, meaning the same page was drawn on the previous frame with items. It never plays when a page opens already empty. That case gets the static mark and no motion.

**Inbox zero** (View::Inbox only). Times are seconds from the moment (`age`):
- A new mark above the title: a disc of radius 22 filled with `colour::OK().gamma_multiply(0.16)`, holding a tick (`glyph::tick_partial`) of size 22 in `colour::OK()`.
- The disc scales from 0.85 to 1.0 over 0.00–0.36 s with `emath::easing::back_out`.
- The tick draws itself over 0.12–0.40 s with `motion::ease_out` (`cubic-bezier(0.23, 1, 0.32, 1)`).
- Ten particles burst from the disc edge over 0.10–0.70 s:
  - Angle `k * 36° + 18°`.
  - Distance from 22 to 54 with `ease_out`.
  - Radius from 2.2 to 0.
  - Colours cycle `colour::OK()`, `colour::ACCENT()`, `colour::INFO()`, `colour::WARN()` (or the closest existing warm token in `tokens.rs`; vibrant, never purple).
- The title rises 8 px to 0 while fading in over 0.16–0.40 s with `ease_out`. The detail does the same over 0.22–0.46 s (a 60 ms stagger).
- Ask for repaints only while `age < 0.8`.

**To-do "All clear"**: the same idea, in miniature:
- The `CHECK`-sized disc scales from 0.85 to 1.0 with `back_out` over 0.00–0.32 s.
- The tick draws over 0.10–0.34 s at size `CHECK * 0.55`.
- Six particles over 0.08–0.60 s, distance from `CHECK / 2` to `CHECK * 1.3`, radius from 1.6 to 0.
- The line of text fades in over 0.14–0.38 s.

**Reduced motion** (`motion::still(ctx)`): the static final state, every time.

## Repo conventions to follow

- Per-view animation state lives in egui temp data keyed by `Id`. `settings.rs:294` (`pane_fade`) is the exemplar for "time since something changed".
- Use `ctx.cumulative_pass_nr()` to know whether the page was drawn on the previous frame.
- Glyph painters live in `src/desktop/design/glyph.rs`.
- No code comments.

## Steps

1. In `src/desktop/design/glyph.rs`, add `tick_partial` next to `tick`. If plan 005 already added it, skip this step.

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

2. Add one small private helper in each view file (or once in `motion.rs` as `pub fn cleared(ctx: &egui::Context, key: &str, count: usize) -> Option<f32>`; prefer `motion.rs` so both views share it):

```rust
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
```

3. **Inbox**: in `list_pane` (inbox.rs:443), call `motion::cleared(ui.ctx(), "inbox", rows.len())` every frame the Inbox list is drawn with `view == View::Inbox`, including when it is empty. Pass the resulting `Option<f32>` into `empty(ui, view, age)`. In `empty`, for `View::Inbox` only:
   - After the top spacing, allocate a `(44, 44)` rect centred in the column with `ui.vertical_centered`.
   - Paint the particles first, then the disc, then the tick, using the timings above. With `age == None`, draw the disc at full size and the full tick (`progress = 1.0`) and no particles.
   - Draw the title and detail with an upward offset and opacity, using `ui.scope` plus `ui.set_opacity(alpha)`, with offset via `ui.add_space(8.0 * (1.0 - rise))` before the label so it settles upward.
   - Snoozed and Settled keep today's look exactly.
4. **To-do**: the decision is at `todo.rs:126-129`:

```rust
if s.items.is_empty() {
    empty(ui);
} else if open.is_empty() {
    all_clear(ui, done_n);
} else {
```

   - Just before this `if`, add `let clear_age = crate::desktop::design::motion::cleared(ui.ctx(), "todo", open.len());`, so it runs on every frame the page draws.
   - Change the call to `all_clear(ui, done_n, clear_age)`.
   - In `all_clear`, replace the `icon::CHECK` text with the animated disc, tick and particles described in Target, plus the text fade.
5. If `open` is not the list of unticked items at that call site, STOP and report rather than inventing a new count.

## Boundaries

- Do NOT change the copy, the Snoozed or Settled empty states, or list behaviour.
- Never animate on page open. Only a same-session drop to zero counts.
- No layout shift: the Inbox mark is new, static space (44 px plus `space::MD` below), present on every visit, so the empty state looks the same with or without the moment.
- No code comments, no dependencies.

## Verification

- **Mechanical**: `cargo build -q --features app`. Then run the full suite (`PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast`) and confirm there are no failures beyond those already failing at the stamped commit. `tests/intake_ui.rs` checks empty-state copy.
- **Feel check** (run `acp-app` against the seeded demo):
  - Settle every Inbox row with E. On the last one the check pops in, writes itself, sparks out, and the words rise into place. It takes under a second and you can act immediately.
  - Switch to My work and back to Inbox. The static mark shows and nothing plays.
  - In To-do, tick the last open item. The small check pops and sparkles and the line fades in. Reload the page: static.
  - To watch it slowly, temporarily multiply the time constants by 5 (do not commit).
  - With `AIRTRIBE_REDUCE_MOTION=1`, both show the static final state.
- **Done when**: the moments fire only on in-session clear-outs and the page stops repainting 0.8 s later.
