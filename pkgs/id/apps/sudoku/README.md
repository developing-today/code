# Sudoku

A deterministic single-player number-placement puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26159).

Fill the 9×9 grid so every row, column and 3×3 box holds the digits 1 to 9
once each. The game is won when every cell is filled and nothing repeats.

## Deals

The seed builds a full solution from a base pattern by relabelling the
digits and shuffling bands, stacks, rows within bands and columns within
stacks, with an optional transpose. Clues are then removed in a seeded
order, and a clue stays removed only while a solution counter still finds
exactly one solution. Easy keeps 40 clues, medium 32 and hard as few as 26
(more when no further clue can go without a second solution). The same seed
and level always give the same deal; `init(seed)` picks the level from the
seed so every level is reachable.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                             |
| ----------- | ------------------------------------------------------------------------------------------------------------------ |
| stdio, text | `place <row> <col> <1-9>`, `note <row> <col> <1-9>` toggles a candidate, `clear <row> <col>`                       |
| stdio, text | `select <row> <col>`, then `1`-`9` places, `0` or `.` clears and `n<1-9>` toggles a candidate                      |
| stdio, text | `hint` (-150, max 5), `undo` (-25, max 3), `quit`, `help`; aliases put/pencil/erase/pick/q                         |
| stdio, text | `reset` repeats the deal; `next` after a win/loss/quit (a win raises the level); `new <seed> [easy\|medium\|hard]` |
| web, world  | Tap a cell (primary) to select it, secondary click clears it; type digits as above.                                |

`clear` removes a digit, or the candidates when the cell has no digit. A
placement that repeats a digit in the same row, column or box counts as a
mistake and is marked `!` until changed; the third mistake loses the puzzle
(`quit` abandons it). Commands are case- and bracket-insensitive, extra
arguments are refused rather than swallowed, and every rejected input
explains itself on the `NOTICE:` line while leaving the board unchanged.
The view always shows `GOAL:`/`DANGER:` lines, the live score and grade,
and state-aware verbatim `Buttons: [...]` rows (select-first-empty, digit
and note buttons for the selected cell, hint/undo/reset only while valid)
whose labels are exactly the commands the text box / terminal accepts.
Hints fill the first not-yet-correct cell for -150 pts (max 5, charged
even from a zero score); undo costs -25 (max 3) and never refunds hints
or mistakes, and cannot undo a win, loss or quit. Filled own cells pay
+10, conflicts -50 each, mistakes -25 each, solving +500; grade S/A/B/C
by hints and mistakes.

## State

`snapshot` holds the seed, the level, the clues, the move history, the
cells, the mistake count and the win flag, plus additive lost/abandoned,
hint/undo totals and the notice (legacy snapshots without them still
restore). `restore` re-deals the seed, requires the saved clues to be
exactly that deal's, and replays the history; forged counters are clamped
to reachable values and win/loss are re-derived, while a history or cell
grid that does not replay restores a fresh seed-zero game. `records` shows
the givens, your digits and candidates, the conflicting cells, mistakes,
score, grade and outcome (won/lost/abandoned/in_progress). The solution is
never included.

## Manifest contract (`app.toml`)

- **App:** `id = "sudoku"`, `name = "Sudoku"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/sudoku"`
- **Platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sudoku-web.wasm"`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`game/Game.roc` `wants` returns `"{}"`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/sudoku/game/main.roc  # 34 inline expects in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/sudoku/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sudoku/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sudoku/stdio/build.sh
node pkgs/id/apps/sudoku/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.

Arcade pass 2: three-mistake loss and recorded quit, capped/paid hints
and undo with no refunds, GOAL/DANGER/grade and NOTICE lines, verbatim
state-aware button rows, case/bracket-insensitive aliases with
extra-argument refusals, `next` escalating the level after a win, and
legacy/forged snapshot handling. Inline expects play a button-only win
and a three-mistake loss to completion.

## Host ABI & Platform Contracts

`sudoku` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in [`app.toml`](app.toml) (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/sudoku"`, `wasm_bundle = "web/sudoku-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program` at `game/Game.roc:48-58`): Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) targeting the Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md), built via `program/build.sh` (`--target=wasm32 --wasm-memory=8454144`) to `program/sudoku.wasm` for Plaza host execution and text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program` at `game/Game.roc:48-58`): Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) targeting the 8-callback Web Wasm ABI v1 (`web_*`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), built via `web/build.sh` (`--target=wasm32 --wasm-memory=8454144`) to `web/sudoku-web.wasm` for browser WASM adapter delivery at `/sudoku`.
- **`roc-stdio`** (`stdio/main.roc` -> `Game.stdio_program` at `game/Game.roc:59-64`): Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) targeting the native `x64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`), built via `stdio/build.sh` (`--target=x64musl`) to `stdio/sudoku-stdio` and driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml:22-23`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`game/Game.roc:822-823`)**: `wants = |_model| "{}"` emits an empty capability request object on every state under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

## Manifest Drift & Census Verification

- **Manifest & source alignment**: Audited line-by-line against [`app.toml`](app.toml) (`id = "sudoku"`, `version = "0.1.0"`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sudoku-web.wasm"`, `purity = "pure"`, `permissions = []`), `game/Game.roc` (`program` at `game/Game.roc:48-58`, `stdio_program` at `game/Game.roc:59-64`, `wants = |_model| "{}"` at `game/Game.roc:822-823`, and 34 inline `expect` checks), `test-web.mjs`, and `program/` / `web/` / `stdio/` build scripts.
- **Census & scheduled CI**: Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; scheduled CI coverage runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
