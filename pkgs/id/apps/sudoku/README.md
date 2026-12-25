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

| Surface     | Action                                                                                        |
| ----------- | --------------------------------------------------------------------------------------------- |
| stdio, text | `place <row> <col> <1-9>`, `note <row> <col> <1-9>` toggles a candidate, `clear <row> <col>`  |
| stdio, text | `select <row> <col>`, then `1`-`9` places, `0` or `.` clears and `n<1-9>` toggles a candidate |
| stdio, text | `reset` repeats the deal; `new <seed> [easy\|medium\|hard]` deals again                       |
| web, world  | Tap a cell (primary) to select it, secondary click clears it; type digits as above.           |

`clear` removes a digit, or the candidates when the cell has no digit. A
placement that repeats a digit in the same row, column or box counts as a
mistake and is marked `!` until changed. Illegal moves (a given cell, out of
range, malformed, no change, or any move after the win) leave the state
unchanged.

## State

`snapshot` holds the seed, the level, the clues, the move history, the
cells, the mistake count and the win flag. `restore` rebuilds the seed's
solution, checks that the saved clues are digits of it and at least the
level's count, and replays the history; it restores a fresh seed-zero game
if any of that fails or a check field disagrees. `records` shows the givens,
your digits and candidates, the conflicting cells and the mistake count. The
solution is never included.

## Manifest contract (`app.toml`)

- **App:** `id = "sudoku"`, `name = "Sudoku"`, `version = "0.1.0"`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/sudoku"`
- **Platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sudoku-web.wasm"`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`game/Game.roc` `wants` returns `"{}"`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/sudoku/game/main.roc  # 21 inline expects in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/sudoku/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sudoku/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sudoku/stdio/build.sh
node pkgs/id/apps/sudoku/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.

Arcade pass: live score in the status line and records (filled cells pay,
conflicts and hints cost, solving pays a bonus, grade S/A/B/C by hints),
`hint` fills the first not-yet-correct cell for -150 pts (undoable),
`next` deals a fresh puzzle after a win, and a `[Hint] [Undo] [Next]
[Reset]` button row is declared for the default-controls deck / text box /
Quake terminal.
