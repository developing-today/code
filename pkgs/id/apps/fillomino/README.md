# Fillomino

A deterministic single-player region-growing puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26234).

Write a number from 1 to 9 in every empty cell. Orthogonally connected cells
with the same number form a region, and every region must have exactly as
many cells as its number. Two regions of the same size may not touch, since
they would merge into one larger region. The given clues stay fixed. The
game is won when every cell holds a number and every region has its size.

## Deals

The seed picks a puzzle from the row-major clue bank (5×5, 6×6 and 7×7) and one of its
eight rotations and reflections. Every bank puzzle has exactly one solution
with numbers 1 to 9: an exhaustive search checked this when the bank was
built. The solutions are test fixtures only, and the browser test checks it again for every deal it plays. The
same seed and size always give the same deal. `init(seed)` deals from every
size (`size_pref = 0`).

## Controls

Rows and columns are numbered from 1 in text commands. Commands are ASCII
case-insensitive.

| Surface     | Action                                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------------------------ |
| stdio, text | `set <row> <col> <1-9>`, `clear <row> <col>`                                                                             |
| stdio, text | `row <row> <pattern>`: set a whole row with digits and `.` for empty; clue cells must show their clue or `.`             |
| stdio, text | `hint`: a board-derived hint for 25 points (see below); `undo` takes back the last entry, including a hint (refunded)    |
| stdio, text | `give up` (or `giveup`) ends the game; `next` then — or after a win — deals the following seed one size larger (5→6→7→7) |
| stdio, text | `reset`/`restart` repeats the deal (no-op when history is empty); `new <seed> [0\|5\|6\|7]` deals again (`0` = any size) |
| web, world  | Primary click counts a cell up (empty, 1 to 9, empty); secondary counts down. Pointer `x` is the column and `y` the row. |

The view opens with the goal and the score — 500 to start, +10 per settled
cell, +250 for solving, −1 per move, −25 per hint — and ends with a
declared button row (`[Hint] [Undo] [Reset] [Give Up]` while playing,
`[Next] [Undo] [Reset]` once the game ends), so the host's default-controls
deck, the text box and the terminal all send the same commands. A hint is
derived from the board alone, never from the stored solution: it names a
doomed region if one exists, else a forced cell (a region that must grow
but has exactly one empty neighbour, so that neighbour must take its
number), else the growing region with the fewest ways to grow. A hint
already on screen is not charged again, and the next real move clears it.

The view shows clues in parentheses and draws borders between cells whose
numbers differ, so finished regions appear as outlined shapes. Cells in a
region that can never be completed by filling empties alone — already larger
than its number, or smaller and sealed in by filled cells — are marked
`!n!`, counted as `conflicts` in the status line, and called out on a
`DANGER:` line, so a doomed region is visible at a glance instead of only
at a full, wrong grid. `undo` takes back the last move (including after a
win or giving up). Illegal moves (out of range, malformed, a clue cell, a
cell already holding that value, `next` before the game ends, or any move
after the win or giving up) leave the state unchanged.

## State, Wants, Records, and Snapshots

- **`wants`**: Returns `"{}"` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"fillomino"`), `seed`, `size`,
  `clues`, `cells`, `settled` (cells in finished regions), `conflicts` (cells in regions that
  can no longer be completed), `moves` (board moves only), `hints`, `score`,
  `gave_up`, `won`,
  and `app_result` (`app_id: "fillomino"`, `result_kind: "completion"`,
  `players: ["player"]`, `outcome` in `"won" | "in_progress"`, `summary`).
  The solution never appears.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "size_pref": 0|5|6|7, "history": [<canonical moves>], "cells": [<row strings>], "won": <bool>}`.
  The format is unchanged by hints and giving up: those are recorded as
  `hint` / `giveup` history entries and re-derived on replay, so snapshots
  written before they existed restore exactly as before. `restore`
  validates `version == 1`, numeric `seed` and `size_pref`
  (`0`, `5`, `6`, or `7`), re-deals and replays every move (requiring history
  length to increment on each move), verifies `cells` and `won` match the
  replay, and falls back to `init(0)` on any failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `fillomino` (`name = "Fillomino"`, `version = "0.1.0"`,
  `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`,
  `[program] kind = "roc-world"`, `source = "program/"`, web adapter route
  `/fillomino` (`mode = "adapter"`), `wasm_bundle = "web/fillomino-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `game/Game.roc`).

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/fillomino/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/fillomino/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/fillomino/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/fillomino/stdio/build.sh
node pkgs/id/apps/fillomino/test-web.mjs
```

- `roc test pkgs/id/apps/fillomino/game/main.roc` runs the inline `expect`
  tests in `game/Game.roc`.
- `program/build.sh` outputs `program/fillomino.wasm` and `web/build.sh`
  outputs `web/fillomino-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-tools strip`, `wasm-tools validate`). The web build uses Roc
  `--opt=size` and `wasm-opt -Os -Oz` with the metered player feature set;
  `web/build.sh` also checks `wasm_size_budget fillomino fillomino-web.wasm`.
- `stdio/build.sh` outputs `stdio/fillomino-stdio` (`--target=x64musl`).
- All three `build.sh` scripts reject any CLI arguments (`exit 2`), and
  `test-web.mjs` throws on unexpected arguments (`process.argv.length !== 2`).
- `test-web.mjs` loads `web/fillomino-web.wasm` via
  `../../examples/roc-web-wasm/web/runtime.mjs` (`WebWasmApp`), verifies seeds
  `0n` through `8n` with an independent exhaustive unique-solution search
  (digits `1`–`9`), plays each solution with pointer clicks, verifies snapshot
  round-trips, rejects illegal and post-win moves, and confirms `solution`
  never appears in `records`.

All game rules live in `game/Game.roc`; `program/main.roc` and `web/main.roc`
expose `Game.program`, while `stdio/main.roc` exposes `Game.stdio_program`.

## Host ABI & Platform Contracts

Follows the [`roc-world` Host ABI](../../examples/roc-world/ABI.md):

- **`program/main.roc` (`roc-world`):** Binds `../../../examples/roc-world/platform.roc` with `program = Game.program` (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`; `game/Game.roc`).
- **`web/main.roc` (`roc-web-wasm`):** Binds `../../../examples/roc-web-wasm/platform.roc` with `program = Game.program`; built by `web/build.sh` to `web/fillomino-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`):** Binds `../../../examples/roc-stdio/platform.roc` with `program = Game.stdio_program` (`game/Game.roc`), wrapping `update(m, 0, line)`.
- **ABI Callbacks & Purity:** `layout` (`game/Game.roc`) delegates to `view(model)`; `wants = |_model| "{}"` (`game/Game.roc`) matches `app.toml` `purity = "pure"` and `permissions = []`; `records` (`game/Game.roc`), `snapshot` (`game/Game.roc`), and `restore` (`game/Game.roc`) implement the canonical JSON state and snapshot hooks.
- **Text-Surface Adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through `program/main.roc` with `default_surface = "text"` and `line_mode = true`.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T03:07:33Z` (`origin/main` `64db582ebc91`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                       | Verified source / contract alignment                                                                                                                                                                                                 |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[app]`                      | `id = "fillomino"`, `name = "Fillomino"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`                                                                                         | Matches `records` `"app_id":"fillomino"` (`game/Game.roc:560,566`) and directory `pkgs/id/apps/fillomino/`.                                                                                                                          |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                       | [`program/main.roc`](program/main.roc) (`L8`) binds `Game.program` (`game/Game.roc:59`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/fillomino.wasm`.  |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/fillomino"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L8`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/fillomino-web.wasm`.                                 |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/fillomino-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L8`) binds `Game.stdio_program` (`game/Game.roc:65`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/fillomino-stdio`. `game/Game.roc` has 46 inline `expect` checks (`L652-854`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                             | `wants = \|_model\| "{}"` (`game/Game.roc:536-537`) declares no host subscriptions or capability requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                              |
