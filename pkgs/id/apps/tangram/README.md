# Tangram

The seven-piece dissection puzzle for Plaza on `roc-world`, `roc-web-wasm`, and
line-oriented `roc-stdio`. Each puzzle number gives a silhouette built from the
seven tans; slide, turn and flip the pieces until they fill it.

## Controls

The pieces are `L1` and `L2` (large triangles), `M` (medium triangle), `S1` and
`S2` (small triangles), `Q` (square) and `P` (parallelogram). The view's
`Buttons:` rows list the exact commands valid in the current state, verbatim:
while playing, the first row focuses another piece (a bare piece name) and
lists only the controls that would do something, and the second row is every
one-step move, turn and flip of the focused piece that stays on the board, so
a puzzle is playable button-only. Solved and failed puzzles offer only
`[new]` and `[reset]`.

- `L1 w 3` moves a piece three units west. The directions are `e`, `ne`, `n`,
  `nw`, `w`, `sw`, `s` and `se` (or `right`, `up`, `left`, `down`), and the
  count runs from 1 to 12. A unit is the small triangle's leg, so a diagonal
  step moves the same distance as a straight one.
- `M turn` turns a piece 45 degrees counterclockwise; `M turn cw` turns it
  clockwise.
- `P flip` flips a piece over.
- `hint` puts the first piece that is out of place where the outline has it.
  Hints are capped at three per puzzle and cost escalating debt
  (50/100/200); undoing a hinted piece refunds neither the hint nor the debt.
- `undo` restores the previous placement for debt +15.
- `new` deals the next puzzle: after a solve it raises the level (a more
  scrambled silhouette and a smaller move budget, 36 down to 22), after a
  loss it eases a level, and skipping a live puzzle holds the level and
  charges debt +60. `reset` restarts the same puzzle at the same level for
  debt (cheap after a loss, dear after a solve).

A move that would push any corner off the 20 by 11 board, an unknown command,
and any command that does not apply in the current state are refused with a
loud `ERROR:` notice and zero state change. The puzzle is solved when every
piece lies wholly inside the outline and no two pieces overlap, so any
arrangement that fills the outline counts, not only the one the generator
used. Running out of moves loses the puzzle (grade F); solving grades S-F by
moves, hints and debt. Debt survives undo, reset, skipping and losing, is
subtracted from the score at all times, and is only paid down a little by
solving, so no shortcut can be farmed for score or grade.

The board is drawn with one character per quarter unit across and half a unit
down: each piece has its own letter and the uncovered outline shows as dots.
The view shows level, budget, hints, debt, grade, a `GOAL:` line and a
`DANGER:` line, but never the seed or puzzle number, either of which would
regenerate the silhouette and leak the solution.

## Exact geometry

Turning by 45 degrees brings in the square root of two, so every coordinate is
kept as `a + b√2` with integer `a` and `b`. Comparisons, the clipping that
measures overlaps and the test for whether two pieces share an edge all work on
those pairs with integer arithmetic, so every host agrees exactly.

## Generation

Each puzzle number seeds a xorshift generator. Starting from the classic
square, it moves a random piece 7 + level times (eight at level 1) to a
random spot that keeps the
figure connected along whole edges, free of overlaps and within six units
across, then turns and flips the whole figure and sets it near the board's
corner. The pieces start in a tray to the right of the outline.

## State and records

`records()` reports the level, debt, grade, score, budget, focus, every
piece's own turn, flip and position, how many pieces are inside the outline,
how many pairs overlap, the moves and hints used, whether it is solved or
failed, the board text and a hash. It deliberately carries no seed, puzzle
number or target poses: any of those would leak the solution.

A snapshot holds the seed, every accepted command (including focus, undo and
reset, so level and debt replay exactly) and the hash. Restoring replays the
commands and refuses the snapshot when the replay hash does not match, when
the text is oversized, or when the replayed state is outside the game's
invariants. The hash formula and level-1 silhouettes are the legacy ones, so
a state reached by legacy commands alone still snapshots byte-identically.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tangram/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tangram/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tangram/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tangram/program/build.sh
node pkgs/id/apps/tangram/test-web.mjs
```

`test-web.mjs` plays random sessions on five seeds, solves each puzzle with
hints and again by hand with the matching pieces swapped, round-trips
snapshots, deals new puzzles and tries illegal input, comparing the browser
build with an independent JavaScript port after every command.

## Manifest & Platform Summary (`app.toml`)

- **App ID / Name / Version:** `tangram` / Tangram / `0.1.0` (`primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/tangram"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Web WASM bundle:** `web/tangram-web.wasm`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` `wants` returns `"{}"`)
- **Inline tests:** `game/Game.roc` contains 25 inline `expect` checks executed via `roc test pkgs/id/apps/tangram/game/main.roc`.

## Host ABI & Platform Contracts

This app targets the three canonical Roc platform bindings documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), and [`roc-stdio/README.md`](../../examples/roc-stdio/README.md):

- **World platform (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) exporting `Game.program` (`game/Game.roc:63-73`) for the `roc-world` host contract (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `default_surface = "text"`, `line_mode = true`).
- **Web WASM adapter (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) exporting `Game.program` (`game/Game.roc:63-73`) for `roc-web-wasm` (`route = "/tangram"`, `mode = "adapter"`, `wasm_bundle = "web/tangram-web.wasm"`).
- **Stdio host (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exporting `Game.stdio_program` (`game/Game.roc:74-79`) for `roc-stdio` line-mode terminals driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` share the same text surface).
- **Capabilities & purity**: `app.toml:22-23` declares `purity = "pure"` and `permissions = []`, matching `game/Game.roc:935-936` (`wants = |_model| "{}"`; no host capability requests) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T16:21:59Z` (`2027-01-01T10:21:59-06:00`)
- **Base commit:** `ff902bcb0a818d2a952c8e611d06f28dddc0c4eb`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T16:21:59Z|2027-01-01T10:21:59-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `game/Game.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "tangram"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/tangram"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/tangram-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Static source verification:** 25 inline `expect` declarations in `game/Game.roc`; `wants` at lines `936` matches `wants = |_model| "{}"`. Not compiled by producer (`compiled_by_producer: false`).
