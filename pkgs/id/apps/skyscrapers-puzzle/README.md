# Skyscrapers

A deterministic 5 by 5 Skyscrapers puzzle for Plaza across `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`. Place a tower of height 1 to 5 in
every cell so that no height repeats in a row or a column. Each clue around the
edge counts the towers seen from that side, where a tower hides every shorter
tower behind it.

```
       1  2  3  4  5
       1  2  5  4  3
     +---------------+
A  1 | .  .  .  .  . | 3
B  2 | . [.] .  .  . | 2
```

## Controls

Every command below is typed exactly as shown, in the text box or the
terminal, and the view's `Buttons:` row offers the live ones verbatim for
the default-controls deck: heights for the selected cell, `select …` for
the next cell to work on, `hint` while hints remain, `undo` with something
to undo, `reset` once something is spent, and `next` / `retry` once the
puzzle is over. A whole game can be played from the Buttons row alone.

- `b3 5` writes height 5 into row B, column 3. `b3 0` or `clear b3` empties the
  cell. Given cells, shown in parentheses, cannot change.
- `note b3 125` toggles pencil marks 1, 2 and 5 in an empty cell, which then
  shows `*`; the records list every cell's marks.
- `select b3` picks a cell; a bare height from 0 to 5 then fills it, and a click
  on the board selects the cell under the pointer.
- `undo` takes back the last change to a value or its pencil marks. It refunds
  neither the move nor a hint, so undo/redo cycles burn the move budget.
- `hint` fills the first empty or wrong non-given cell with its correct
  height, for 150 score and one of the level's limited hints; undoing or
  resetting does not refund it, and the cap means hints alone can never
  solve a puzzle.
- `next` after solving deals the next puzzle one level up: fewer moves and
  hints, a bigger win bonus. `retry` after losing replays the same puzzle
  one level down; `reset` restarts the same puzzle at the same level with
  hints already spent still spent (replaying a won puzzle earns nothing
  twice). `new` deals a fresh puzzle: free after a win, eased after a loss,
  and a forfeit while playing (-100, a loss, the streak gone). `help`
  reprints the command list.

Unknown commands answer `ERROR: …` and understood-but-refused commands
(given cell, same height, `next` before solving, no hints left, moves after
the puzzle is over, …) answer `NOTICE: …`; either way nothing but the
message changes — grid, score, history, and the replay body (`snapshot_body`) are unchanged, while `snapshot` persists the updated `"message"` field.
Non-click pointer traffic is ignored silently.

## Campaign, score and grade

Level 1 allows 60 moves and 10 hints; each level up allows 5 fewer moves
(floor 30 at level 7) and one fewer hint (floor 3 at level 8), and pays 100
more win bonus over the base 500. Spending the last move without solving
loses the puzzle at grade F. The view shows `GOAL:` and `DANGER:` lines
(moves and hints left, conflicts, clues off) above a score line with the
puzzle score, campaign total, grade, filled count, moves, hints, streak and
wins/losses. The puzzle score is 25 per filled non-given cell, minus 50 per
conflict cell, 25 per full clue line that counts wrong and 150 per hint,
plus the win bonus; it can go negative. The total only moves once per
attempt — the puzzle score on a win, a flat -200 on a loss, -100 on a
forfeit — so filling cells and then losing cannot farm it. Solving earns a
grade by hints spent: S for none, A for 1-2, B for 3-5, C beyond that; a
loss is F. The score line shows the projected grade while playing. Once the
grid is solved or lost, moves, notes, hints, selection and undo are refused
until `next`, `retry`, `reset` or `new` deals again. Neither the seed nor
the puzzle number is shown in the view or records, so the deal cannot be
regenerated from them.

## Generation

Each puzzle number seeds a xorshift generator. The solution is a Latin square
built from a cyclic pattern with shuffled rows, columns and heights, and the 20
clues are counted from it. A solver then counts the answers the clues allow,
filling cells in reading order and pruning heights that a clue rules out. While
it finds a second answer, the first cell where that answer differs from the
solution becomes a given, so every deal has exactly one answer. Most deals need
no givens at all. Every host computes the same clues and givens from the same
number.

## State and records

`records : Model -> Str` ([`game/Game.roc`](game/Game.roc) `L822-866`) emits 31 top-level JSON keys (the solution, seed, and puzzle number never appear in records or the view; the score is derived from the public grid, clues, and hint count):

| Group               | Exact JSON Keys & Types (`game/Game.roc:822-866`)                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Campaign & clues    | `app_id` (`"skyscrapers-puzzle"`), `level` (number), `total` (number), `streak` (number), `wins` (number), `losses` (number), `top` (string), `bottom` (string), `left` (string), `right` (string), `givens` (string[])                                                                                                                                                                                              |
| Grid & counters     | `values` (string), `notes` (string[]), `selected` (string or `null`), `filled` (number), `conflicts` (number), `clues_off` (number), `moves` (number), `moves_left` (number), `score` (number), `hints` (number), `hints_left` (number), `grade` (string or `null`), `projected_grade` (string), `won` (boolean), `lost` (boolean), `message` (string), `board` (string), `hash` (string), `history_length` (number) |
| `app_result` object | `app_id` (`"skyscrapers-puzzle"`), `result_kind` (`"puzzle"`), `players` (`["player"]`), `outcome` (`"won"                                                                                                                                                                                                                                                                                                           | "lost" | "in_progress"`), `summary` (`"level <level>: <filled> of 25 cells, <moves> moves, grade <grade>"`) |

`snapshot` (`game/Game.roc:890-891`) wraps `snapshot_body(model)` (seed, every accepted command, and hash) with `HistorySave.with_note(..., "message", model.message)` so the current message is persisted, and `restore` (`L893-894`) preserves it via `HistorySave.keep_note(...)`. Restoring replays the commands (rebuilding the campaign additively) and refuses the snapshot when the replay hash does not match. The hash covers hints, moves, level, streak, wins, losses, and total as well as the grid, so editing the history to refund a hint or a loss is refused; legacy snapshots taken before the campaign fields existed still restore through the old grid-only digest.

## Host ABI & Platform Contracts

Declared in `app.toml` and `game/Game.roc`:

- **App metadata:** `id = "skyscrapers-puzzle"`, `name = "Skyscrapers"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/skyscrapers-puzzle"`)
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/skyscrapers-puzzle-web.wasm"`
- **Source & WANTS contract:** `purity = "pure"`, `permissions = []`; `game/Game.roc` (33 inline `expect` checks) defines `wants = |_model| "{}"` at `game/Game.roc:789-790`, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `Game.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/skyscrapers-puzzle-web.wasm`): binds `Game.program`
  - `stdio/main.roc` (`roc-stdio`): binds `Game.stdio_program`

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/skyscrapers-puzzle/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/skyscrapers-puzzle/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/skyscrapers-puzzle/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/skyscrapers-puzzle/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/skyscrapers-puzzle/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/skyscrapers-puzzle/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/skyscrapers-puzzle/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/skyscrapers-puzzle/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/skyscrapers-puzzle/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/skyscrapers-puzzle/test-web.mjs
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app skyscrapers-puzzle
```

Build outputs, verification, and adapter entrypoints:

- `program/build.sh` builds `program/skyscrapers-puzzle.wasm` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `web/build.sh` builds `web/skyscrapers-puzzle-web.wasm` with the same WASM pipeline and checks `wasm_size_budget skyscrapers-puzzle skyscrapers-puzzle-web.wasm`.
- `stdio/build.sh` builds `stdio/skyscrapers-puzzle-stdio` (`--target=x64musl`).
- `test-web.mjs` instantiates `web/skyscrapers-puzzle-web.wasm` via `../../examples/roc-web-wasm/web/runtime.mjs` and checks clues, givens, campaign rules, button-only play, hidden-state secrecy, and snapshot restore against an independent JavaScript oracle.
- All three build scripts reject extra arguments (`exit 2`), and `test-web.mjs` throws on unexpected CLI arguments.
- `program/main.roc` and `web/main.roc` export `Game.program`; `stdio/main.roc` exports `Game.stdio_program`.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "skyscrapers-puzzle"`, `name = "Skyscrapers"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/skyscrapers-puzzle"`.
- **Platforms & purity:** `supported` lists all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/skyscrapers-puzzle-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source anchors:** `Game.program` (`game/Game.roc:68-78`), `Game.stdio_program` (`79-84`), `layout` (`786-787`), `wants = |_model| "{}"` (`789-790`), `records` (`822-866`), `snapshot` (`890-891`), `restore` (`893-894`), and `33` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app skyscrapers-puzzle` alongside the `roc check` and `roc test` commands above.
- **Audit Anchor:** `80265d82966c` (`origin/main`) — re-verified `tomllib.load`, `game/Game.roc` (1157 lines, 33 inline `expect` assertions at `L960-1152`), and entrypoints `program/main.roc:L8` (`Game.program`), `web/main.roc:L8` (`Game.program`), and `stdio/main.roc:L8` (`Game.stdio_program`); zero code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
