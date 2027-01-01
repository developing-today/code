# Shikaku

Split the grid into rectangles so that every rectangle holds exactly one number, and that number is how many squares the rectangle covers.

A good rectangle is drawn with its own letter; one with no number, two numbers, or the wrong size is drawn with `#`. The puzzle is solved when the rectangles cover the grid and none shows `#`.

Each level has a bank of twelve puzzles with exactly one solution; `seed % 90` (`seed_count = 90`) picks a puzzle and one of eight symmetries (transpose, flip rows, flip columns), which keep the rules and the single solution. New runs start on difficulty `2` (Normal, 7 by 7).

Score is live during play, not only on a solve: **10 points per cell in a good rectangle, −5 per cell in a bad (`#`) rectangle, and −25 per hint**, with that live part clamped at 0. Solving adds the old bonus on top of the live part: 500, plus 10 for every `x` or `f` press under three times the count of numbers. So a clean Normal solve scores `49 × 10 + 500 + 10 × (par − presses)`, less any hint costs that the clamp did not already absorb. The live score and the good/bad/hint counts are shown in the view (with a `!! DANGER` warning while any bad rectangle exists) and the score is what `records` reports at any point in the run.

## Controls and Input Caps

Inputs are matched as exact lowercase strings; unrecognized keys are ignored. Word aliases are normalized to the canonical path keys (`w`/`a`/`s`/`d`/`x`/`f`/`v`/`h`) before anything is recorded, so an aliased input produces exactly the model, path, and snapshot of its canonical key. The view shows a button row — `[^][<][v][>] [Mark x] [Drop f] [Hint h] [Next] [Reset]` — over a help line naming the same inputs:

- `w`, `a`, `s`, `d`, or `up`, `left`, `down`, `right` — move the cursor (`[ ]`).
- `x`, or `mark` / `corner` — mark one corner (`+`), or mark the opposite corner to draw the rectangle between them and clear any rectangle it overlaps.
- `f`, or `drop` / `remove` — drop a marked corner, or remove the rectangle under the cursor.
- `h`, or `hint` — jump the cursor to the problem: the first cell of the first bad (`#`) rectangle if one exists, else the first uncovered square. The message line names the problem (the bad rectangle's size and how many numbers it holds, or that the square is uncovered) until the next recorded key. A marked corner is left standing. Each hint is recorded as canonical `h` in the path — so it counts toward `max_path` and can cap the run as `"lost"` like any other recorded key — and costs 25 points, counted from the `h` keys in the path so the cost replays from a snapshot with no extra state.
- `v`, or `difficulty` — before play (`path == ""`), cycle difficulty (`1` Easy 5 by 5, `2` Normal 7 by 7, `3` Hard 9 by 9, with numbers from 2 to 9).
- `next` — after a win or a loss, start seed + 1 (wrapping past 89 back to 0) at the same difficulty. Refused (a no-op) while the game is in progress. Like `reset`, it is not recorded in the path; it starts a fresh model.
- `reset` — restart the current seed via `init(m.seed)` (accepted even after the game ends; note this returns to Normal difficulty, unlike `next`, which keeps the current difficulty).
- `records` (`roc-stdio` wrapper only, `stdio/main.roc`) — print `Game.program.records` JSON instead of the board view; any other line forwards to `Game.program.update` and exits inspection mode.

Reaching `max_path = 900` recorded UTF-8 bytes while `phase` is `"in_progress"` ends the run as `"lost"`.

## Records, Wants, and Snapshots

- **`wants`**: `game/Game.roc:334-335` returns `"{}"` (pure; no host clock or capability requests; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **`records`**: Emits JSON with `seat` (`1`), `humans` (`1`), `difficulty` (`1..3`), `cpu` (`false`), `score` (the live score above, during play as well as at the end), `p1`, `presses`, `clues`, `hints` (the count of `h` keys in the path), and `app_result` (`app_id: "shikaku"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`).
- **`snapshot` / `restore`**: Encodes `SK1<seed+10:2><difficulty:1><path>` (`6..=906` bytes: 6-byte header `"SK1"` + 2-digit `seed + 10` in `10..=99` + 1-digit `difficulty` in `1..=3`, followed by up to `900` path bytes). The path only ever holds canonical keys (`w`/`a`/`s`/`d`/`x`/`f`/`h`; aliases are folded in `update`, and `reset`/`next` start fresh models and are never recorded). `restore` replays the recorded keys through `update` — `h` included, so hint cursor jumps and hint costs reproduce exactly — and falls back to `init(0)` on any invalid prefix, length, bounds, or replay mismatch.

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `shikaku` (`name = "Shikaku"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/shikaku`, `wasm_bundle = "web/shikaku-web.wasm"`).
- **Platforms (8)**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

Build and verification commands (from `pkgs/id/`):

- `roc test apps/shikaku/game/main.roc` — runs the 24 inline `expect` tests in `game/Game.roc`.
- `apps/shikaku/program/build.sh` — builds the `roc-world` target (delegates to `scripts/build-midway.sh`; rejects arguments with exit 2).
- `apps/shikaku/web/build.sh` — builds `web/shikaku-web.wasm` (delegates to `scripts/build-midway.sh`; rejects arguments with exit 2).
- `node apps/shikaku/test-web.mjs` — verifies `web/shikaku-web.wasm` (winning route, replay, checkpoint resume, tampered-snapshot rejection, and completion records).
- `apps/shikaku/stdio/build.sh` — builds the `roc-stdio` binary (delegates to `scripts/build-midway.sh`; rejects arguments with exit 2).

## Host ABI & Platform Contracts

- **Canonical specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings:**
  - `program/main.roc` binds `Game.program` (`game/Game.roc:55`) to `../../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `Game.program` (`game/Game.roc:55`) to `../../../examples/roc-web-wasm/platform.roc` (`wasm_bundle = "web/shikaku-web.wasm"`).
  - `stdio/main.roc` binds `Inspect.stdio(Game.program)` via `id-midway-kit` to `../../../examples/roc-stdio/platform.roc`, driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`):**
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"` and `permissions = []` match `wants` (`game/Game.roc:334-335`, `wants = |_m| "{}"`), with zero runtime capability requests and 24 inline `expect` checks in `game/Game.roc`.

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T14:17:23Z` / `2027-01-01T08:17:23-06:00` (base `a094ea15eedd40f6669c9945cfba9c6856a0fde7`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T14:17:23Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                               | Verified source alignment                                                                                                                                                                         |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "shikaku"`, `name = "Shikaku"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`                                     | Matches `records` `"app_id": "shikaku"` (`game/Game.roc:419-420+`) and directory `pkgs/id/apps/shikaku/`.                                                                                         |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                               | `program/main.roc:10` binds `Game.program` (`game/Game.roc:45-55`); `program/build.sh` delegates to `../../scripts/build-midway.sh`.                                                              |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/shikaku"`                                                                                                                  | `web/main.roc:10` binds `Game.program` with `wasm_bundle = "web/shikaku-web.wasm"`; `web/build.sh` delegates to `../../scripts/build-midway.sh`.                                                  |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "text"`; `line_mode = true` | `stdio/main.roc:12` binds `Inspect.stdio(Game.program)`; `stdio/build.sh` delegates to `../../scripts/build-midway.sh`. `game/Game.roc` has 522 lines and 24 inline `expect` checks (`L452-511`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                     | `wants =                                                                                                                                                                                          | _m  | "{}"` (`game/Game.roc:334-335`) matches zero runtime capability requests. |
