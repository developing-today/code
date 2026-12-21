# Killer Sudoku

A deterministic single-player number-placement puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26165).

Fill the 9×9 grid so every row, column and 3×3 box holds the digits 1 to 9
once each, and the digits in each dashed cage add up to the cage's total
without repeating. The game is won when every cell is filled, nothing
repeats and every cage adds up.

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

| Surface     | Action                                                                                        |
| ----------- | --------------------------------------------------------------------------------------------- |
| stdio, text | `place <row> <col> <1-9>`, `note <row> <col> <1-9>` toggles a candidate, `clear <row> <col>`  |
| stdio, text | `select <row> <col>`, then `1`-`9` places, `0` or `.` clears and `n<1-9>` toggles a candidate |
| stdio, text | `reset` repeats the deal; `new <seed> [easy\|medium\|hard]` deals again                       |
| web, world  | Tap a cell (primary) to select it, secondary click clears it; type digits as above.           |

The text view draws the digits beside a cage map, where each cage has a
letter, and lists each cage's total. Selecting a cell shows its cage's total,
the digits placed in it so far and what is still to go.

`clear` removes a digit, or the candidates when the cell has no digit. A
placement that repeats a digit in the same row, column, box or cage, or
takes its cage past its total (or fills the cage to a different total),
counts as a mistake and is marked `!` until changed. Illegal moves (a given cell, out of
range, malformed, no change, or any move after the win) leave the state
unchanged.

## State

`snapshot` holds the seed, the level, the given digits, the move history, the
cells, the mistake count and the win flag. `restore` rebuilds the seed's
solution and cages, checks that the saved givens are digits of it and at least the
level's count, and replays the history; it restores a fresh seed-zero game
if any of that fails or a check field disagrees. `records` shows the givens,
the cage of every cell and each cage's total, your digits and candidates, the conflicting cells and the mistake count. The
solution is never included.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/killer-sudoku/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/stdio/build.sh
node pkgs/id/apps/killer-sudoku/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.
