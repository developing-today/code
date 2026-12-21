# Fillomino

A deterministic single-player region-growing puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26234).

Write a number from 1 to 9 in every empty cell. Orthogonally connected cells
with the same number form a region, and every region must have exactly as
many cells as its number. Two regions of the same size may not touch, since
they would merge into one larger region. The given clues stay fixed. The
game is won when every cell holds a number and every region has its size.

## Deals

The seed picks a puzzle from the bank (5×5, 6×6 and 7×7) and one of its
eight rotations and reflections. Every bank puzzle has exactly one solution
with numbers 1 to 9: an exhaustive search checked this when the bank was
built, and the browser test checks it again for every deal it plays. The
same seed and size always give the same deal. `init(seed)` deals from every
size.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------------------------ |
| stdio, text | `set <row> <col> <1-9>`, `clear <row> <col>`                                                                             |
| stdio, text | `row <row> <pattern>`: set a whole row with digits and `.` for empty; clue cells must show their clue or `.`             |
| stdio, text | `reset` repeats the deal; `new <seed> [5\|6\|7]` deals again                                                             |
| web, world  | Primary click counts a cell up (empty, 1 to 9, empty); secondary counts down. Pointer `x` is the column and `y` the row. |

The view shows clues in parentheses and draws borders between cells whose
numbers differ, so finished regions appear as outlined shapes. Illegal moves
(out of range, malformed, a clue cell, a cell already holding that value,
or any move after the win) leave the state unchanged.

## State

`snapshot` holds the seed, the size choice, the move history and the
cells; `restore` re-deals and replays the history, and restores a fresh
seed-zero game if any move does not apply or the cells disagree. `records`
shows the clues, your numbers and how many cells sit in finished regions,
never the solution.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/fillomino/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/fillomino/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/fillomino/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/fillomino/stdio/build.sh
node pkgs/id/apps/fillomino/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.
