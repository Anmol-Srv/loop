# Motion plans

Written 2026-12-10 against commit `8255085`, plus the uncommitted working-tree fixes present at the time. Each plan is self-contained, so an executor needs nothing beyond the plan file.

The rules every plan follows:
- Strong ease-out `cubic-bezier(0.23, 1, 0.32, 1)` for things entering and responding.
- Ease-in-out `cubic-bezier(0.77, 0, 0.175, 1)` for things moving across the screen.
- UI motion stays under 300 ms.
- Keyboard-initiated actions never animate.
- Delight is spent only on rare moments that happen while the page is on screen, never on page open.
- Reduced motion (`AIRTRIBE_REDUCE_MOTION=1` or the macOS setting) shows end states.
- No code comments.

| # | Plan | Severity | Status | Depends on |
|---|---|---|---|---|
| 001 | [Ease-out everywhere, instant ⌘K](001-ease-out-and-instant-palette.md) | HIGH | DONE | none |
| 002 | [Buttons answer a press](002-button-press-feedback.md) | MEDIUM | DONE | 001 |
| 003 | [Toasts glide, leave the way they came, swipe away](003-toasts-that-move-as-one.md) | MEDIUM | DONE | 001 |
| 004 | [Dialogs rise, menus grow from their trigger, carets turn](004-overlays-grow-from-where-they-start.md) | MEDIUM | DONE | 001 |
| 005 | [The Done moment](005-done-moment.md) | LOW (delight) | DONE | 001 |
| 006 | [Inbox zero and "All clear" moments](006-clear-out-moments.md) | LOW (delight) | DONE | 001 |
| 007 | [Sliding sidebar highlight, badge pop](007-living-sidebar.md) | LOW (delight) | DONE | 001 |
| 008 | [Rows leave gracefully](008-rows-leave-gracefully.md) | LOW (delight) | DONE | 001 |

## Order

1. **001 first.** It adds the shared helpers (`ease_out`, `ease_in_out`, `toward`, `snap`, `still`) that every other plan calls. On its own it also improves every hover, caret and toggle in the app.
2. **002, 003, 004** in any order. They touch different code (the button painter, `toasts()`, and dialogs, menus and group carets). Plan 004 also adds `motion::grow`.
3. **005 → 006.** Both add `glyph::tick_partial`, and whichever lands second skips that step. 006 also adds `motion::cleared`.
4. **007 and 008** are independent of each other. Running 008 after 006 lets the last-row settle flow into the Inbox-zero moment.

Overlapping files:
- `motion.rs`: 001, 004, 005 and 006.
- `glyph.rs`: 005 and 006.
- `inbox.rs`: 006 and 008.

Run plans that share a file one after another, not in parallel worktrees.

## How to run the app for feel checks

```
PGHOST=/tmp DATABASE_URL=postgres://localhost:5433/acp_test cargo test -q --features app --no-fail-fast
cargo build -q --release --features app --bin acp-app
```

Run the test command once on a clean checkout first and save the names of the tests that already fail. A plan passes when it adds no failure beyond that set. Launch the demo app against the local server as described in the repo's dev docs, with `ACP_URL` and `ACP_TOKEN` from the environment; never paste a token into a plan or commit. Add `AIRTRIBE_REDUCE_MOTION=1` to check the reduced-motion path.
