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

`game/Game.roc` emits the empty `wants` document `{}` (`wants = |_m| "{}"`) and carries 46 inline `expect` checks.

## Puzzles (All Verified Uniquely Solvable)

| #   | Slug      | Grid | Description                                                       |
| --- | --------- | ---- | ----------------------------------------------------------------- |
| 1   | `kenken`  | 4x4  | KenKen / Calcudoku using `+`, `-`, `*`, `/`, and `=` cages        |
| 2   | `killer`  | 4x4  | Killer Sudoku with sum-only cages and zero givens                 |
| 3   | `classic` | 9x9  | Classic Sudoku with 30 locked clues (9 row-sum-45 `Grid.Cage`s)   |
| 4   | `cage`    | 9x9  | Full Cage (Killer) Sudoku with 47 sum cages covering all 81 cells |

`init(seed)` normalizes `seed % 1000000` and deterministically selects puzzle `(seed % 4) + 1`.

## Campaign, Lives, Hints, Score, Grade

Goal: solve all 4 puzzles in one campaign (`next` advances to the next
unsolved puzzle, wrapping; after all four it cycles for a replay lap, and
solving the last one announces campaign completion). A wrong digit is a
strike: 5 lives on the 4x4 puzzles, 8 on the 9x9 puzzles. At 0 lives the
puzzle is **lost** and the board locks — `set`/`clear`/`note`/`hint`/`undo`/
`check` cannot resurrect it; `reset` retries the same puzzle or `next`
moves on. Hints are budgeted per puzzle per campaign (4 on 4x4, 10 on
9x9): `reset` and puzzle-switching restore lives/board but never refund
hints or grade spend, so hint-then-reset farming cannot learn a board
for free or launder a grade back to S. Undo never refunds a strike or
a hint either. At 1 life the header shows `DANGER: last life!`.
Re-setting a cell to the digit it already holds spends no move or strike,
and extra arguments (`hint now`, `set 1 1 1 junk`) are rejected, not
silently ignored.

Score is live in the header: +1000 per solved puzzle, +10 per correct
non-given cell currently on the board (derived from the board, so
clear/re-set cannot farm it), -15 per strike, -25 per hint (floored at 0).
Winning grades S/A/B/C from cumulative strikes+hints spent on that
puzzle across all attempts in the campaign
(0 = S, 1-2 = A, 3-5 = B, 6+ = C), shown in the notice, header, and
`records` JSON (`strikes_by`/`hints_by` per puzzle).

The declared state-aware row `Buttons: [Hint] [Undo] [Check] [Next]
[Reset] [Help]` works verbatim (won/lost boards drop the dead
`[Hint]`/`[Undo]`; a spent hint budget drops `[Hint]`); the text box
and Quake-style terminal accept the same commands, including `/hint`
and `[hint]` forms. Case, brackets, aliases (`place`, `clue`, `mode
killer`, ...) and leading zeros all canonicalise to one verb and one
snapshot tape entry before recording.

## Controls

| Command                                              | Effect                                                                    |
| ---------------------------------------------------- | ------------------------------------------------------------------------- |
| `set <r> <c> <v>` (`put`, `s`, `place`, `fill`)      | Place digit `v` at 1-based row `r`, col `c`                               |
| `clear <r> <c>` (`erase`, `del`, `remove`, `delete`) | Clear cell `(r, c)` back to empty                                         |
| `note <r> <c> <v>` (`mark`, `pencil`)                | Toggle pencil mark `v` on a blank cell                                    |
| `notes`                                              | Toggle detailed pencil notes overlay                                      |
| `cages`                                              | Toggle full cage target/operator legend                                   |
| `check` (`validate`, `verify`)                       | Validate rows/cols/boxes/cages; report wrong cells, lives, hints left     |
| `hint` (`clue`)                                      | Fix a wrong cell or fill a blank cell (campaign budget 4/10, reset-proof) |
| `undo` (`back`)                                      | Revert the previous edit (strikes/hints not refunded)                     |
| `next` (`go`, `continue`)                            | Next unsolved puzzle, keeping campaign progress and score                 |
| `puzzle <1..4>` / `mode <name>`                      | Switch puzzle (`1=kenken`, `2=killer`, `3=classic`, `4=cage`)             |
| `reset` (`restart`, `retry`)                         | Retry the current puzzle; campaign, hints and grade spend are kept        |
| `seed <n>`                                           | Start a fresh campaign at deterministic seed `n`                          |
| `records` (`export`, `json`)                         | Toggle raw JSON export (`app_result` completion schema)                   |
| `help` / `?` / `rules`                               | Toggle command help overlay                                               |

## Export & Save Schemas

### `records` JSON

Single JSON object containing `app_id` (`"cage-sudoku"`), `seed`, `puzzle`, `puzzle_name`, `side`, `phase` (`in_progress`/`won`/`lost`), `puzzles_solved`, `hints_used`, `mistakes`, `puzzle_mistakes`, `strikes_by`, `hints_by`, `lives_left`, `hints_left`, `grade`, `moves`, `conflicts`, `cells`, `notes`, `clashes`, `cages`, `score`, and `app_result` (`"result_kind":"completion"`).

### Canonical Snapshot / Restore

`snapshot` emits `CS1:<seed>:<count>:<semicolon_separated_commands>`.
`restore` strictly validates the `CS1` prefix, canonical decimal `seed` (`< 1000000`) and `count`, replays from `init(seed)`, and verifies `snapshot(replayed)` against the canonicalised tape. Any malformed input falls back cleanly to `init(0)`. Legacy `CS1` tapes still restore: commands recorded as typed aliases (`place 1 1 1;clue`) are canonicalised before replay (seed/count stay verbatim-strict), and pre-existing tapes without a recorded `reset` replay unchanged. The tape holds 960 commands; at the cap further moves are refused with a notice (instead of silently diverging from the snapshot) and `seed <n>` starts a fresh campaign.

## Verification

```bash
nix develop ./pkgs/id --command bash -c '
  roc test pkgs/id/apps/cage-sudoku/game/main.roc &&
  roc check pkgs/id/apps/cage-sudoku/program/main.roc &&
  roc check pkgs/id/apps/cage-sudoku/web/main.roc &&
  roc check pkgs/id/apps/cage-sudoku/stdio/main.roc &&
  bash pkgs/id/apps/cage-sudoku/program/build.sh &&
  bash pkgs/id/apps/cage-sudoku/web/build.sh &&
  bash pkgs/id/apps/cage-sudoku/stdio/build.sh
'
python3 -I pkgs/id/scripts/roc_app_census.py --check --app cage-sudoku
```

- `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.
- `roc test pkgs/id/apps/cage-sudoku/game/main.roc` runs the 46 inline `expect` checks in `game/Game.roc`.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
