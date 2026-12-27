# Nonogram Picross

A deterministic single-player picture-logic puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26126).

Each row and column has a clue: the lengths of its runs of filled cells, in
order. Fill the grid so every line matches its clue; the filled cells draw
a hidden picture. The game is won when the filled cells equal the picture.
Marking a cell empty is optional and only helps you keep track.

## Deals

The seed picks a picture from the bank (5×5, 10×10 and 15×15) and one of
its eight rotations and reflections. At deal time a line solver must settle
every cell from the clues alone, which proves the clues have exactly one
solution; a picture that fails the check is skipped. The same seed and size
always give the same deal. `init(seed)` deals from every size.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                                           |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `fill <row> <col>`, `mark <row> <col>`, `clear <row> <col>`                                                                      |
| stdio, text | `row <row> <pattern>`: set a whole row, `#` filled, `x` marked, `.` unknown                                                      |
| stdio, text | `reset` repeats the deal; `new <seed> [5\|10\|15]` deals again                                                                   |
| web, world  | Tap a cell (primary) to fill or clear it; secondary click marks or clears it. Pointer `x` is the column and `y` the row, from 0. |

The view prints the column clues above the grid and the row clues to its
left, with `ok` beside every line whose filled cells already match its clue.
Illegal moves (out of range, malformed, a cell already in that state, or
any move after the win) leave the state unchanged.

## State

`snapshot` holds the seed, the size choice, the move history and the cells;
`restore` re-deals and replays the history, and restores a fresh seed-zero
game if any move does not apply or the cells disagree. `records` shows the
clues and your marks; the picture and its name appear only once you win.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/nonogram-picross/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/stdio/build.sh
node pkgs/id/apps/nonogram-picross/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.
