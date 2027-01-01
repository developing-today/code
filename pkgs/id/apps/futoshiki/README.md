# Futoshiki (futoshiki)

Futoshiki, the inequality number puzzle, for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26182).

The app is pure: it reads no clock and no random source. A seed from 1 to 1000000 picks one of the ten puzzles in the bank and one of sixteen ways to show it: the eight rotations and reflections of the grid, each with the digits as they are or turned around (1 for 5, 2 for 4), which turns every sign around too. Every view of every puzzle has exactly one solution. The bank was checked with an exhaustive search when it was built, and the tests check it again.

## Rules

1. Fill the 5×5 grid with the digits 1 to 5 so that each row and each column holds each digit once.
2. A sign between two cells says which one holds the larger digit. Across a row, `>` means the left cell is larger and `<` means the right one is. Between rows, `v` means the upper cell is larger and `^` means the lower one is.
3. Given digits stay fixed.
4. A placement that breaks a rule is allowed and shown as a conflict. The puzzle is solved when every cell is filled and nothing conflicts.
5. Arcade run: solve inside the move budget (45 moves at level 1, 3 fewer per level, floor 28) or the game is over. At most 3 hints, and undo/restart do not refund them. Solving and saying `next` banks the score, levels up to the tighter budget and resets hints/restarts. Losing eases the level by 1 on retry (never below 1). `restart` keeps the seed, banked score and hints already taken and costs 200 points; `new` abandons the puzzle — banked total kept, level eased by 1, a restart penalty carried — and asking for the seed already in play is a restart, so neither replays a seed for a clean grade. A solved puzzle can be neither restarted nor abandoned; it must be banked with `next`.

A refused command changes nothing at all — not even the step counter — and says why, for example `ERROR: given_cell r1c1`, `ERROR: invalid_digit 1 to 5` or `ERROR: solved`; an empty command gets `NOTICE: empty_command type help`. Number arguments are digits only (`4x` is refused, not read as 4), and a trailing argument is never ignored, including after `set r2c3 4`.

## Commands

| Command                      | Effect                                                                                                                                                                         |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `set <row> <col> <digit>`    | Put a digit in a cell; `s`/`place`/`put` also work, as does `set r<row>c<col> <digit>`                                                                                         |
| `clear <row> <col>`          | Empty a cell (`erase`/`remove` also work)                                                                                                                                      |
| `pencil <row> <col> <digit>` | Turn a pencil mark on or off; `p`/`mark`/`note` also work                                                                                                                      |
| `hint`                       | Fill the first cell, row by row, that is empty or wrong; max 3, 150 points each, undo does not refund                                                                          |
| `undo`                       | Take back the last set, clear or hint (counts as a move)                                                                                                                       |
| `next`                       | Only once solved: bank the score, level up, deal the next puzzle with a tighter move budget, hints/restarts reset                                                              |
| `check`                      | List the cells in conflict, or count the empty ones                                                                                                                            |
| `new [seed]`                 | Abandon this puzzle for seed 1 to 1000000 (or the next seed): banked total kept, level eases by 1, restart penalty carried; the current seed is a restart; refused once solved |
| `restart`                    | Same seed/banked score again; hints kept, -200; after a loss the level eases by 1; refused once solved                                                                         |
| `giveup`                     | Lose the puzzle now (grade F)                                                                                                                                                  |
| `help`, `quit`               | Show the commands, or end the session                                                                                                                                          |

Commands are case-insensitive, and extra arguments are refused with a usage error instead of being ignored. The view carries GOAL, DANGER (moves/hints left) and SCORE (score/total/grade/level) lines, plus a state-aware `Buttons:` row listing exactly the live no-argument commands, spelled as typed — e.g. `Buttons: [hint] [check] [giveup] [restart] [help] [quit]` while playing, `[check] [next] [help] [quit]` once solved, `[check] [restart] [new] [help] [quit]` once lost; `hint` drops off when spent and `undo` appears only with history. The same list drives the default-controls deck, and labels work typed verbatim (e.g. `[hint]`); parameterised commands (`set`/`clear`/`pencil`, `new <seed>`) stay typed.
Rows and columns are numbered 1 to 5 from the top left.

## Records and saves

A live arcade score (100 a filled cell, 50 off a conflict cell, 150 off a hint, 200 off a restart, and for the solve 500 plus 50 a level plus 10 a move left, so easing down after a loss pays less), the banked total, level, moves left, grade and the Buttons row show in the view. The grade is by hints plus restarts — S (0), A (1–2), B (3–5), C (6–8), D (9–11), F (12+, and always for a loss); solving reports score/total/grade and running out of moves or giving up reports GAME OVER with grade F. Records carry the puzzle and view numbers, the grid in the notation above, the cells, the givens, the pencil marks, the conflicts, the move and hint counts, level/total/restarts/moves-left, grade, the live buttons, the journal and an `app_result` whose outcome is `solved`, `lost` or `in_progress`. Records never carry the solution.

A snapshot holds the seed, the puzzle and view, the cells, the pencil marks, the counts, the journal and (additively) level/total/restarts; legacy snapshots without those fields restore at level 1 with total 0, and no new snapshot fields were added. Level/total/restarts/steps are capped in play (999 / 10000000 / 10000 / 1000000) so every reachable state round-trips. A restore rebuilds the puzzle from the bank and refuses anything no real game could reach, starting seed 1 instead: puzzle/view not matching the seed, a cell or history entry that is not a digit or `.`, a change to a given, a pencil mark outside 1 to 5 or on a given, more than 3 hints, more moves than the level budget, fewer moves than the cells filled by hand (a pre-filled solved grid), a history longer than the moves spent, over-cap counts, or oversized journal/message text.

## Build and test

From the repository root via `nix develop ./pkgs/id --command`:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/futoshiki/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/futoshiki/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/futoshiki/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/futoshiki/stdio/build.sh
```

- `program/build.sh` outputs `program/futoshiki.wasm` and `web/build.sh` outputs `web/futoshiki-web.wasm` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`); `web/build.sh` also checks `wasm_size_budget futoshiki futoshiki-web.wasm`.
- `stdio/build.sh` outputs `stdio/futoshiki-stdio` (`--target=x64musl`).

The layout follows the other games here: the game lives in `core/App.roc`; `program/main.roc` and `web/main.roc` expose `App.program`, while `stdio/main.roc` exposes `App.stdio_program`.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/futoshiki/app.toml` (`id = "futoshiki"`, `name = "Futoshiki"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/futoshiki"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/futoshiki-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `core/App.roc:289-290` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))
- **Entrypoints & tests:** `program/main.roc`, `web/main.roc` (`App.program`), `stdio/main.roc` (`App.stdio_program`), and `core/App.roc` (22 `expect` checks via `roc test pkgs/id/apps/futoshiki/core/main.roc`)

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` apps are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`60` min).

## Host ABI & Platform Contract

`futoshiki` targets all 8 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `[interfaces.web]` `mode = "adapter"` on route `/futoshiki` (`wasm_bundle = "web/futoshiki-web.wasm"`).

- **`roc-world` host (`program/main.roc` -> `App.program` at `core/App.roc:61-71`):** binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host (`web/main.roc` -> `App.program` at `core/App.roc:61-71`):** binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) exporting the WASM32 linear-memory ABI specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host (`stdio/main.roc` -> `App.stdio_program` at `core/App.roc:73-78`):** binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) to the newline-delimited stdin/stdout host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **`wants` capability contract (`core/App.roc:289-290`):** returns `"{}"` (no host subscriptions or capability requests per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching `purity = "pure"` and `permissions = []` in `app.toml:22-23` (22 inline `expect` checks in `core/App.roc`).

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T16:21:59Z` (`2027-01-01T10:21:59-06:00`)
- **Base commit:** `ff902bcb0a818d2a952c8e611d06f28dddc0c4eb`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T16:21:59Z|2027-01-01T10:21:59-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `core/App.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "futoshiki"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/futoshiki"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/futoshiki-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Static source verification:** 22 inline `expect` declarations in `core/App.roc`; `wants` at lines `290` matches `wants = |_model| "{}"`. Not compiled by producer (`compiled_by_producer: false`).
