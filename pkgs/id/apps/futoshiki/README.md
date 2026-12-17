# Futoshiki

A deterministic single-player inequality puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26182).

Fill the 5×5 grid so every row and every column holds the digits 1 to 5
once each, and every sign between two neighbouring cells holds. Between
cells in a row, `<` and `>` read left to right. Between a cell and the one
below it, `^` means the upper cell is smaller and `v` means it is larger.

## Deals

The seed makes a full Latin square by relabelling the digits and shuffling
the rows and columns of a cyclic square. The deal starts with every cell
given and every sign shown, then removes givens and signs in a seeded
order; one stays removed only while a solution counter still finds exactly
one solution. Easy keeps 28 givens and signs, medium 22 and hard as few as 16. `init(seed)` picks the level from the seed; `new <seed> <level>` picks
it directly.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                      |
| ----------- | ----------------------------------------------------------------------------------------------------------- |
| stdio, text | `select <row> <col>`, `place <row> <col> <1-5>`, `note <row> <col> <1-5>`, `clear <row> <col>`              |
| stdio, text | On the selected cell: `1` to `5` places, `0` or `.` clears, `n<digit>` toggles a pencil candidate           |
| stdio, text | `reset` repeats the deal; `new <seed> [easy\|medium\|hard]` deals again                                     |
| web, world  | Primary click selects a cell, secondary click clears it. Pointer `x` is the column and `y` the row, from 0. |

A placement that repeats a digit in its row or column, or breaks a sign
with a filled neighbour, counts as a mistake and is marked with `!` until
it changes. Illegal moves (a given cell, out of range, malformed, no
change, or any move after the win) leave the state unchanged.

## State

`snapshot` holds the seed, the level, the givens and signs, the move
history and the cells; `restore` rebuilds the solution from the seed,
checks that the saved clues agree with it and still have one solution,
replays the history, and restores a fresh seed-zero game if anything
disagrees. `records` shows the givens, the signs, your digits and notes,
and the clashing cells; the solution is never included.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/futoshiki/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/futoshiki/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/futoshiki/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/futoshiki/stdio/build.sh
node pkgs/id/apps/futoshiki/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.
