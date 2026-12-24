# Cage Sudoku

A pure-Roc logic puzzle suite wrapping [`id-cage-sudoku`](../../packages/id-cage-sudoku/) (`Grid.check` and `Grid.candidates`), featuring KenKen / Calcudoku, Killer Sudoku, classic 9x9 Sudoku, and 9x9 Cage Sudoku.

## Multi-Host BBS Fit

Zero-I/O, escape-free (`0x1B`-free), line-mode ASCII (`<= 78` columns) supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` native line-mode entrypoint (`Game.stdio_program`, `"records"` toggles JSON export).

## Manifest & Capabilities

`app.toml` declares app ID `cage-sudoku` (`name = "Cage Sudoku"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/cage-sudoku` (`mode = "adapter"`, `wasm_bundle = "web/cage-sudoku-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`game/Game.roc` emits the empty `wants` envelope `{"v":1,"subscribe":[],"requests":[]}` and carries 35 inline `expect` checks.

## Puzzles (All Verified Uniquely Solvable)

| #   | Slug      | Grid | Description                                                       |
| --- | --------- | ---- | ----------------------------------------------------------------- |
| 1   | `kenken`  | 4x4  | KenKen / Calcudoku using `+`, `-`, `*`, `/`, and `=` cages        |
| 2   | `killer`  | 4x4  | Killer Sudoku with sum-only cages and zero givens                 |
| 3   | `classic` | 9x9  | Classic Sudoku with 30 locked clues (9 row-sum-45 `Grid.Cage`s)   |
| 4   | `cage`    | 9x9  | Full Cage (Killer) Sudoku with 47 sum cages covering all 81 cells |

`init(seed)` normalizes `seed % 1000000` and deterministically selects puzzle `(seed % 4) + 1`.

## Controls

| Command                               | Effect                                                                |
| ------------------------------------- | --------------------------------------------------------------------- |
| `set <r> <c> <v>` (`put`, `s`)        | Place digit `v` at 1-based row `r`, col `c`                           |
| `clear <r> <c>` (`erase`, `del`)      | Clear cell `(r, c)` back to empty                                     |
| `note <r> <c> <v>` (`mark`, `pencil`) | Toggle pencil mark `v` on a blank cell                                |
| `notes`                               | Toggle detailed pencil notes overlay                                  |
| `cages`                               | Toggle full cage target/operator legend                               |
| `check`                               | Validate rows, cols, boxes, and cages via `id-cage-sudoku` + cage ops |
| `hint`                                | Fix a wrong cell or fill a blank cell with `Grid.candidates`          |
| `undo`                                | Revert the previous board/note edit                                   |
| `puzzle <1..4>` / `mode <name>`       | Switch puzzle (`1=kenken`, `2=killer`, `3=classic`, `4=cage`)         |
| `reset`                               | Reset the current seed                                                |
| `seed <n>`                            | Load deterministic seed `n`                                           |
| `records`                             | Toggle raw JSON export (`app_result` completion schema)               |
| `help` / `?`                          | Toggle command help overlay                                           |

## Export & Save Schemas

### `records` JSON

Single JSON object containing `app_id` (`"cage-sudoku"`), `seed`, `puzzle`, `puzzle_name`, `side`, `phase`, `puzzles_solved`, `hints_used`, `moves`, `conflicts`, `score`, and `app_result` (`"result_kind":"completion"`).

### Canonical Snapshot / Restore

`snapshot` emits `CS1:<seed>:<count>:<semicolon_separated_commands>`.
`restore` strictly validates the `CS1` prefix, canonical decimal `seed` (`< 1000000`) and `count`, replays from `init(seed)`, and verifies `snapshot(replayed) == raw`. Any malformed input falls back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/cage-sudoku/game/main.roc
roc check pkgs/id/apps/cage-sudoku/program/main.roc
roc check pkgs/id/apps/cage-sudoku/web/main.roc
roc check pkgs/id/apps/cage-sudoku/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app cage-sudoku
```
