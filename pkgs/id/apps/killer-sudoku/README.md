# Killer Sudoku

A deterministic single-player number-placement puzzle targeting all eight
platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`,
`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, #26165).

Fill the 9×9 grid so every row, column and 3×3 box holds the digits 1 to 9
once each, and the digits in each dashed cage add up to the cage's total
without repeating. The game is won when every cell is filled, nothing
repeats and every cage adds up, and lost when the mistake limit is reached
(5 mistakes on easy, 4 on medium, 3 on hard). A win grades S (no mistakes
or hints) through C; a loss grades F. The view always shows `GOAL:` and
`DANGER:` lines with the limits for the current level.

## Deals

The seed builds a full solution from a base pattern by relabelling the
digits and shuffling bands, stacks, rows within bands and columns within
stacks, with an optional transpose. The grid is then cut into cages: cells
are visited in a seeded order, and each unassigned cell starts a cage of a
seeded size from 2 to 4 that grows one seeded neighbour at a time, never
taking a digit it already holds (a cage boxed in by other cages stays
smaller, down to a single cell). Given digits are then removed in a seeded
order, and a digit stays removed only while a solver that knows the cages
still finds exactly one solution. Easy keeps 24 given digits, medium 12 and
hard as few as 6 (more when no further digit can go without a second
solution). The same seed
and level always give the same deal; `init(seed)` picks the level from the
seed so every level is reachable.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                                                                                                                                                                                                                                                                                     |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `place <row> <col> <1-9>`, `note <row> <col> <1-9>` toggles a candidate, `clear <row> <col>`                                                                                                                                                                                                                                                                               |
| stdio, text | `select <row> <col>`, then `1`-`9` places, `0` or `.` clears and `n<1-9>` toggles a candidate                                                                                                                                                                                                                                                                              |
| stdio, text | `reset` redeals the same seed and level; `new <seed> [easy\|medium\|hard]` deals again (keeps the current level unless one is named)                                                                                                                                                                                                                                       |
| stdio, text | `hint` fills the selected (or first unfinished) cell, capped at 5/3/2 by level and costing 30 score, then 15 more each time; `undo` takes back the last move; `next` after a win or loss deals the next seed at the same level                                                                                                                                             |
| web, world  | The view declares a state-aware `Buttons: [cmd] [cmd] ...` row; every bracket label is exactly a command the parser accepts in that state (digit/note/clear labels for a selected playable cell, `hint` only while the cap allows, `undo`/`reset` only when there is something to take back, `next` only after a win or loss), so a button deck can send a label verbatim. |
| web, world  | Tap a cell (primary) to select it, secondary click clears it; type digits as above.                                                                                                                                                                                                                                                                                        |

The text view draws the digits beside a cage map, where each cage has a
letter, and lists each cage's total. Selecting a cell shows its cage's total,
the digits placed in it so far and what is still to go.

`clear` removes a digit, or the candidates when the cell has no digit. A
placement that repeats a digit in the same row, column, box or cage, or
takes its cage past its total (or fills the cage to a different total),
counts as a mistake and is marked `!` until changed, with a conflict line
naming the clashing cells and a notice counting the mistakes left before
the loss. Illegal moves (a given cell, out of range, malformed, no change,
an addressed `hint <row> <col> <digit>` — rejected so hints cannot be
probed as an oracle — or any board move after the win or loss) change
nothing on the board, in the history or in the score; they only set the
notice line to a loud `REJECTED:` reason. Mistakes and hint debt survive
`undo`, so a loss stands until `reset` or `next`.

Score is live in the view and records: 10 per placed digit that clashes
with nothing, 25 per completed cage the player touched, and a win bonus of
200 per level, less 15 per mistake and the escalating hint debt (30 for
the first hint, 45 for the second, and so on), never below zero. It is
worked out from the board, so it never reveals whether a quiet digit is
right. Undoing a hint or a mistake does not refund either.

## Platform contract, state, and records

[`app.toml`](app.toml) registers `id = "killer-sudoku"` (`name = "Killer Sudoku"`,
`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`,
`[program]` `kind = "roc-world"`, `source = "program/"`) on `/killer-sudoku`
(`mode = "adapter"`) for `roc-world`, `roc-web-wasm`
(`wasm_bundle = "web/killer-sudoku-web.wasm"`), `roc-stdio`, `roc-html`,
`roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with
`default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and
`permissions = []` (`app.toml:22-23`). [`game/Game.roc`](game/Game.roc) `game/Game.roc:914-915` returns `wants = |_model| "{}"` under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

`snapshot` (`game/Game.roc:1029-1030`) wraps `snapshot_body` (`L965-976`, JSON `{"version":1,"seed":...,"level":...,"givens":[...],"history":[...],"cells":[...],"mistakes":...,"hints":...,"won":...}`) with `HistorySave.with_note(..., "notice", model.notice)` so the current notice line is persisted alongside the body, and `restore` (`L1032-1033`) preserves it via `HistorySave.keep_note(...)` (hint moves replay from `history` as `hint <row> <col> <digit>`; `hints` is optional on restore, so snapshots written before hints existed still restore)
(with `givens` and `cells` as 9-row strings of digits and `.`). `restore`
rebuilds the seed's solution and cages, checks that the saved givens are digits
of it and number between the level's clue target and twelve more (so a
snapshot cannot smuggle in the full solution as givens), bounds the history
to 4096 moves and the saved hint/mistake counts to 81, and replays the
history; saved hints and mistakes may exceed the replayed counts because
undo does not refund them. It restores a fresh seed-zero game (`init(0)`) if
any of that fails or a check field disagrees. The snapshot format is
unchanged, so legacy snapshots restore byte-identically — including
legacy histories over the new hint cap or mistake limit, which replay and
land hint-exhausted or lost rather than being destroyed.

`records : Model -> Str` ([`game/Game.roc`](game/Game.roc) `L922-957`) emits 21 top-level JSON keys (the solution is never included):

| Group               | Exact JSON Keys & Types (`game/Game.roc:922-957`)                                                                                                                                                                                                    |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Deal & board state  | `app_id` (`"killer-sudoku"`), `seed` (number), `level` (string), `givens` (string[9]), `cage_of` (number[]), `cage_sums` (number[]), `cells` (string[9]), `notes` (string[]), `selected` (number), `conflicts` (number[])                            |
| Progress & scoring  | `mistakes` (number), `mistake_limit` (number), `hints` (number), `hints_left` (number), `score` (number), `moves` (number), `won` (boolean), `lost` (boolean), `grade` (string), `notice` (string)                                                   |
| `app_result` object | `app_id` (`"killer-sudoku"`), `result_kind` (`"completion"`), `players` (`["player"]`), `outcome` (`"won"`, `"lost"`, or `"in_progress"`), `summary` (`"<level> grade <grade> in <moves> moves, <mistakes> mistakes, <hints> hints, score <score>"`) |

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/killer-sudoku/game/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app killer-sudoku
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/stdio/build.sh
node pkgs/id/apps/killer-sudoku/test-web.mjs
```

All game rules live in `game/Game.roc` (which includes 37 inline `expect`
tests); the three entrypoints (`program/main.roc`, `web/main.roc`, and
`stdio/main.roc`) only expose it. The build scripts emit
`program/killer-sudoku.wasm`, `web/killer-sudoku-web.wasm`, and
`stdio/killer-sudoku-stdio`.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program` at `game/Game.roc:77-87`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, bundle `web/killer-sudoku-web.wasm`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`, `web_abi_version() -> 1`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`Game.stdio_program` at `game/Game.roc:88-93`) targeting the native `x64musl`/`arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: [`app.toml`](app.toml) (`app.toml:22-23`) declares `purity = "pure"` and `permissions = []`, matching `game/Game.roc:914-915` (`wants = |_model| "{}"`).

## Scheduled CI coverage

- [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T13:15:26Z` / `2027-01-01T07:15:26-06:00` (base `3f95dfa787f61912937943e3be3254c0829a618b`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T13:15:26Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                               | Verified source alignment                                                                                                                                                                           |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "killer-sudoku"`, `name = "Killer Sudoku"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`                         | Matches `records` `"app_id": "killer-sudoku"` (`game/Game.roc:922-925`) and directory `pkgs/id/apps/killer-sudoku/`.                                                                                |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                               | `program/main.roc:8` binds `Game.program` (`game/Game.roc:77-87`); `program/build.sh` builds `killer-sudoku.wasm`.                                                                                  |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/killer-sudoku"`                                                                                                            | `web/main.roc:8` binds `Game.program` with `wasm_bundle = "web/killer-sudoku-web.wasm"`; `web/build.sh` checks `wasm_size_budget`.                                                                  |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "text"`; `line_mode = true` | `stdio/main.roc:16` binds `Game.stdio_program` (`game/Game.roc:88-93`); `stdio/build.sh` builds `killer-sudoku-stdio`. `game/Game.roc` has 1,557 lines and 37 inline `expect` checks (`L224-1538`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                     | `wants =                                                                                                                                                                                            | _model | "{}"` (`game/Game.roc:914-915`) matches zero runtime capability requests; `snapshot` (`L1029-1030`) and `restore` (`L1032-1033`) wrap `HistorySave`. |
