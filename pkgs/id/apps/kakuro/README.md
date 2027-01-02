# Kakuro (kakuro)

Kakuro cross-sum puzzles declaring all eight platforms in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`. Black clue cells give the sum of the white run to their right and the white run below them. Fill every white cell with a digit from 1 to 9 so that each run adds up to its clue and no digit appears twice in one run.

The app is pure: it reads no clock and no random source. Each puzzle's grid and digits come from the match seed and the puzzle number, so the same commands give the same puzzles on every platform. The seed is the world seed, or the number given to `new <seed>`.

## How a puzzle goes

1. A puzzle is a 6 by 6 or 7 by 7 grid. Every white cell sits in one across run and one down run of two cells or more.
2. Rows and columns count from 0 at the top-left clue corner, so white cells start at row 1 and column 1. A clue cell shows its down sum, a backslash, then its across sum.
3. `set <row> <col> <digit>` fills a cell and `clear <row> <col>` empties it. `mark <row> <col> <digits>` toggles pencil marks on an empty cell; filling the cell clears them.
4. `check` counts the runs that are full and right, and names each run that repeats a digit or is full with the wrong sum.
5. `hint` fills the first empty or wrong cell and is counted in the tally. Hints are limited per puzzle (5 on puzzle 1, fewer as puzzles climb) and neither `undo` nor `reset` refunds one, so hints alone cannot solve a puzzle.
6. The puzzle is solved when every run is full and right. Any filling that meets every clue counts, not only the one the puzzle was dealt from.
7. A `check` that names a broken run is a strike (3 strikes on puzzles 1-2, 2 from puzzle 3); running out of strikes, or `giveup`, fails the puzzle. `reset` empties the grid on the same puzzle but keeps hints and strikes already spent.
8. `next` deals the next, harder puzzle once one is solved or failed. The tally counts puzzles solved, puzzles failed and hints taken.

## Hidden information

A live arcade score (100 a run full and right, 10 a filled cell, 50 off a broken run, 150 off a hint taken on this puzzle, 100 off a strike, and a solve bonus of 500 plus 100 a puzzle past the first), GOAL and DANGER lines, and a button row (`[Hint] [Check] [Undo] [Reset] [Give Up] [Next]`, every label also works typed verbatim) show in the view; solving or failing reports the score and a grade for that puzzle alone (S/A/B/C, F for a failure). The puzzle's own digits are never shown. Views and records carry the shape, the clues, the entries, the pencil marks, the tally and the journal. A snapshot (`KAKURO-2`) is the seed, the rules version and the accepted moves; a restore replays them, so each puzzle is always the one the seed dealt, and a move list that does not replay is refused. Legacy `KAKURO-1` snapshots still restore, replaying under the original rules (unlimited hints, checks that never fail the puzzle). The viewer may be `p1`, who solves, or `spectator`, who only watches.

## Commands

| Command                        | Effect                                                                       |
| ------------------------------ | ---------------------------------------------------------------------------- |
| `as p1\|spectator`             | Choose the viewer                                                            |
| `set <row> <col> <digit>`      | Fill a white cell with 1 to 9                                                |
| `clear <row> <col>`            | Empty a white cell                                                           |
| `mark <row> <col> <digits>`    | Toggle pencil marks, such as `mark 1 2 357`                                  |
| `check`                        | Count right runs and name the broken ones                                    |
| `hint`                         | Fill the first empty or wrong cell                                           |
| `undo`                         | Take back the last set, clear, mark or hint (never refunds a hint or strike) |
| `reset` (`restart`)            | Empty the grid; hints/strikes spent stay spent                               |
| `giveup` (`give up`, `resign`) | Fail this puzzle now                                                         |
| `next`                         | Deal the next puzzle once this one is solved or failed                       |
| `new <seed>`                   | Start a new match                                                            |
| `help`, `quit`                 | Show the commands, or end the session                                        |

Commands are case-insensitive, button labels work typed verbatim (`[Hint]`, `Give Up`, `Next puzzle`, `New match`), and `place`/`put`, `erase` and `pencil` alias `set`, `clear` and `mark`. Extra arguments, redundant fills and duplicate pencil digits are refused rather than silently ignored. Only `p1` solves or starts a new match; `spectator` only watches.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/kakuro/core/main.roc
bash apps/kakuro/program/build.sh
bash apps/kakuro/web/build.sh
bash apps/kakuro/stdio/build.sh
```

The `program/main.roc` and `web/main.roc` adapters expose `App.program`, while `stdio/main.roc` exposes `App.stdio_program` from `core/App.roc`. Build outputs:

- `program/build.sh` builds `program/kakuro.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate`.
- `web/build.sh` builds `web/kakuro-web.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`, and enforces `wasm_size_budget kakuro kakuro-web.wasm` via `../../../examples/wasm-size-budget.sh`.
- `stdio/build.sh` builds `stdio/kakuro-stdio` (`--target=x64musl`).

## Manifest contract (`app.toml`)

- **Identity:** `id = "kakuro"`, `name = "Kakuro"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/kakuro"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/kakuro-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` at `core/App.roc:177`, covered by 27 inline `expect` tests)
- **Adapter build outputs:** `program/kakuro.wasm`, `web/kakuro-web.wasm`, and `stdio/kakuro-stdio`

## Manifest Drift Audit

Audited at base `e6b22780c3ffe178a497f8c2624412f7d1be7dff` (run `20270101-202050z`, model `Gemini`, `2027-01-01T20:20:50Z` / `2027-01-01T14:20:50-06:00`, seed `Gemini|2027-01-01T20:20:50Z|2027-01-01T14:20:50-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "kakuro"`, `name = "Kakuro"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/kakuro"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/kakuro-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 177-177); **27** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
