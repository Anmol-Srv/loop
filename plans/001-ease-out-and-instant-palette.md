# 001 — Give every app animation a strong ease-out, and open ⌘K instantly

- **Status**: TODO
- **Commit**: 8255085 (the working tree also has uncommitted fixes in `viz.rs`, `mytasks.rs`, `task.rs`, `board.rs`, `cards.rs`, `login.rs`, `mod.rs`; line numbers below match that tree)
- **Severity**: HIGH
- **Category**: Easing & duration, Purpose & frequency
- **Estimated scope**: 2 files, ~70 lines

## Problem

The whole app animates through one helper, and it runs **linearly**. Its doc comment says the opposite.

```rust
// src/desktop/design/motion.rs:25 — current
/// 0→1 eased toward `on`, or an instant flip when the user asked for less
/// motion. egui's `animate_bool_with_time` already eases out; the value is
/// meant to drive a colour lerp or an offset, never a layout property.
pub fn to(ui: &Ui, id: Id, on: bool, secs: f32) -> f32 {
    if ui.style().animation_time <= f32::EPSILON {
        return if on { 1.0 } else { 0.0 };
    }
    ui.ctx().animate_bool_with_time(id, on, secs)
}
```

egui 0.36.2 defines `animate_bool_with_time` as `animate_bool_with_time_and_easing(id, target_value, animation_time, emath::easing::linear)`. Every hover tint (`hover_fill`), the sidebar's selected pill (`shell.rs:337`), the breadcrumb title (`shell.rs:695`), the Properties caret (`shell.rs:980`), the agent caret (`agent.rs:466`) and the toggle knob (`widgets.rs:610`) therefore move linearly, which reads as mechanical.

egui's eased variant cannot simply be dropped in either. On reversal it returns `1.0 - easing(1.0 - value)`, so a hover that leaves mid-animation jumps: at linear progress 0.2 a strong ease-out shows 0.78, and reversing shows 0.002 on the next frame. Hover in and out quickly happens all day, so this helper needs its own retargeting tween that starts from the value currently on screen, the way a CSS transition does.

The ⌘K palette is opened from the keyboard many times a day, yet it fades in. `egui::Modal::default_area` keeps egui's `Area` default `fade_in: true`, which ramps opacity over `Style::animation_time` (0.2 s by default):

```rust
// src/desktop/views/palette.rs:98 — current
let modal = egui::Modal::new(egui::Id::new("palette"))
    .area(
        egui::Modal::default_area(egui::Id::new("palette"))
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top)),
    )
```

A keyboard-opened, high-frequency surface must appear instantly.

## Target

- Strong ease-out for UI: `cubic-bezier(0.23, 1, 0.32, 1)`.
- Strong ease-in-out for things moving on screen: `cubic-bezier(0.77, 0, 0.175, 1)`.
- A retargeting tween. When the target changes mid-flight, the new tween starts from the value currently on screen and keeps its own duration.
- `motion::to` keeps its signature and its callers are untouched. Only its curve and its retargeting change.
- New public helpers that plans 002–008 rely on: `ease_out`, `ease_in_out`, `toward`, `snap`, `still`.
- The palette has no fade (`fade_in(false)`).

## Repo conventions to follow

- Motion constants and helpers live in `src/desktop/design/motion.rs` (`FAST = 0.12`, `BASE = 0.18`). Add the new items there, next to them.
- Reduced motion is `animation_time == 0` (set in `theme.rs:171`). Every helper returns the end state immediately when it is zero; `widgets.rs:1028` shows the check (`ctx.global_style().animation_time <= f32::EPSILON`).
- Per-widget animation state lives in egui temp data keyed by an `Id` (see `settings.rs:294`, `pane_fade`).
- The repo owner's rule: **no code comments**. Do not add any. You may delete stale ones.

## Steps

1. In `src/desktop/design/motion.rs`, delete this sentence from the doc comment on `to`: "egui's `animate_bool_with_time` already eases out;" (keep the rest of that comment).

2. In the same file, replace the body of `to` and add the helpers below it. The final code:

```rust
pub fn to(ui: &Ui, id: Id, on: bool, secs: f32) -> f32 {
    toward(ui.ctx(), id, if on { 1.0 } else { 0.0 }, secs, ease_out)
}

#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    at: f64,
    secs: f32,
    curve: fn(f32) -> f32,
}

impl Tween {
    fn value(&self, now: f64) -> f32 {
        let p = if self.secs <= f32::EPSILON { 1.0 } else { (((now - self.at) as f32) / self.secs).clamp(0.0, 1.0) };
        self.from + (self.to - self.from) * (self.curve)(p)
    }
}

pub fn toward(ctx: &egui::Context, id: Id, target: f32, secs: f32, curve: fn(f32) -> f32) -> f32 {
    let key = id.with("motion:tween");
    if still(ctx) {
        snap(ctx, id, target);
        return target;
    }
    let now = ctx.input(|i| i.time);
    let tween = ctx.data_mut(|d| {
        let next = match d.get_temp::<Tween>(key) {
            Some(t) if t.to == target => t,
            Some(t) => Tween { from: t.value(now), to: target, at: now, secs, curve },
            None => Tween { from: target, to: target, at: now, secs, curve },
        };
        d.insert_temp(key, next);
        next
    });
    let v = tween.value(now);
    if v != tween.to {
        ctx.request_repaint();
    }
    v
}

pub fn snap(ctx: &egui::Context, id: Id, value: f32) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(id.with("motion:tween"), Tween { from: value, to: value, at: now, secs: 0.0, curve: ease_out }));
}

pub fn still(ctx: &egui::Context) -> bool {
    ctx.global_style().animation_time <= f32::EPSILON
}

pub fn ease_out(t: f32) -> f32 {
    bezier(0.23, 1.0, 0.32, 1.0, t)
}

pub fn ease_in_out(t: f32) -> f32 {
    bezier(0.77, 0.0, 0.175, 1.0, t)
}

fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t;
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(y1, y2, (lo + hi) / 2.0)
}
```

   The first call for an id returns the target with no animation. That matches egui's own `animate_bool` and keeps pages from animating on first draw.

3. At the end of `motion.rs`, add a test module:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_at_zero_end_at_one_and_never_go_back() {
        for curve in [ease_out as fn(f32) -> f32, ease_in_out] {
            assert!(curve(0.0).abs() < 1e-3);
            assert!((curve(1.0) - 1.0).abs() < 1e-3);
            let mut last = 0.0;
            for i in 0..=100 {
                let v = curve(i as f32 / 100.0);
                assert!(v + 1e-4 >= last);
                last = v;
            }
        }
        assert!(ease_out(0.25) > 0.7);
        assert!((0.55..0.65).contains(&ease_in_out(0.5)));
    }
}
```

4. In `src/desktop/views/palette.rs:99-102`, add `.fade_in(false)` to the area chain:

```rust
.area(
    egui::Modal::default_area(egui::Id::new("palette"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top))
        .fade_in(false),
)
```

## Boundaries

- Do NOT change any caller of `motion::to` or `motion::hover_fill`.
- Do NOT change `FAST` or `BASE`.
- Do NOT touch other modals or dialogs (plan 004 owns them).
- Do NOT add dependencies or code comments.
- If `to` or the palette code does not match the excerpts above, STOP and report.

## Verification

- **Mechanical**:
  - `cargo build -q --features app` builds with no warnings.
  - `cargo test -q --features app --lib motion` passes the new test.
  - Run the full suite with `PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast`. It must show no failures beyond the ones already failing at the stamped commit. Run it once on a clean checkout first and compare the names of the failing tests.
- **Feel check** (run the app: `cargo run --release --features app --bin acp-app` with `ACP_URL` and `ACP_TOKEN` set):
  - Sweep the pointer quickly up and down the sidebar. Each hover tint starts brightening at once and settles softly, and a row you leave mid-fade fades back from where it was, never blinking to zero.
  - Flip a Settings toggle on and off rapidly. The knob never restarts from an end and always decelerates into place.
  - Press ⌘K. The palette is fully opaque on the first frame.
  - To see the curve in slow motion, temporarily change `FAST` to `1.2` locally (do not commit), hover a sidebar row, and check that most of the change happens in the first third.
  - Launch with `AIRTRIBE_REDUCE_MOTION=1`. Hover and toggles switch instantly.
- **Done when**: the test passes, there are no new failures, and no tint visibly jumps when the pointer leaves mid-fade.
