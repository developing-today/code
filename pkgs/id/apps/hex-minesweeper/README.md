# Hex Minesweeper

A deterministic single-player Minesweeper on a hexagonal board for
`roc-world`, `roc-web-wasm` and line-oriented `roc-stdio` (#26135).

Every cell has up to six neighbours. A revealed cell shows how many of
them hold mines; a cell with none opens all its neighbours too. Reveal
every safe cell to win. Revealing a mine loses.

## Boards

The board is a hexagon with 4, 5 or 6 cells on a side (radius 3, 4 or 5):
37 cells with 6 mines, 61 with 10, or 91 with 16. `init(seed)` picks the
size from the seed. Mines are placed at the first reveal, from the seed
and that cell, and never on the first cell or its neighbours, so the first
reveal always opens an area. The same seed and first reveal always give
the same mines.

## Controls

Rows are numbered from 1 at the top, and cells from 1 at the left of each
row.

| Surface     | Action                                                                                                                                    |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `reveal <row> <place>`, `flag <row> <place>` (toggles), `chord <row> <place>`                                                             |
| stdio, text | `reset` repeats the board; `new <seed> [3\|4\|5]` starts again                                                                            |
| web, world  | Primary click reveals a hidden cell or chords a number; secondary click toggles a flag. Pointer `y` is the row and `x` the place, from 0. |

Chording a revealed number whose adjacent flags equal it reveals its other
hidden neighbours. The view shows `#` for hidden cells, `F` for flags, a
digit or `.` for revealed cells, and after the end `*` for mines and `X`
for the one that went off. Illegal moves (out of range, malformed, no
change, or any move after the end) leave the state unchanged.

## State

`snapshot` holds the seed, the radius and the move history, with the board
and status as checks; `restore` rebuilds the board and replays the
history, and restores a fresh seed-zero game if any move does not apply or
the checks disagree. `records` shows the board as the player sees it; the
mines appear only once the game has ended.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hex-minesweeper/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/stdio/build.sh
node pkgs/id/apps/hex-minesweeper/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.
