# Killer Sudoku

A deterministic 9 by 9 Killer Sudoku puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Fill every cell with a digit from
1 to 9 so that no digit repeats in a row, a column or a 3 by 3 box, and every
cage adds up to the total in its corner without repeating a digit.

## Controls

- `b3 5` writes 5 into row B, column 3. `b3 0` or `clear b3` empties the cell.
  Given cells, shown in parentheses, cannot change.
- `note b3 125` toggles pencil marks 1, 2 and 5 in an empty cell.
- `select b3` picks a cell; a bare digit from 0 to 9 then fills it, and a click
  on the board selects the cell under the pointer. The line under the grid shows
  the selected cell's cage total, its running sum and its pencil marks.
- `undo` takes back the last change to a value or its pencil marks.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

Once the grid is solved, further moves, notes and undos are refused until a
new puzzle is dealt.

## Board

Cage edges are drawn with `|` and `---`; where a cage edge is also a box edge
they become `#` and `===`. Box edges inside a cage show as `:` and `.`. Each
cage's total sits above its first cell in reading order.

## Generation

Each puzzle number seeds a xorshift generator. The solution is a sudoku pattern
with shuffled bands, rows within bands, stacks, columns within stacks and
digits. Cages grow from the first free cell in reading order to two, three,
four or five cells by picking free neighbours whose digit the cage does not
already hold. Twelve random cells are given; then a solver, which tracks each
cage's running sum and the smallest and largest totals its empty cells can
still reach, looks for a second answer and gives the first cell where it
differs, until only one answer is left. Every host computes the same puzzle
from the same number.

## State and records

`records()` reports the puzzle number, the cages with their running sums and
totals, the givens, the current values and pencil marks, the selected cell,
filled and conflict counts, the move count, whether it is won, the board and a
hash. The solution never appears in the records or the view.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/killer-sudoku/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/program/build.sh
node pkgs/id/apps/killer-sudoku/test-web.mjs
```

`test-web.mjs` plays random sessions on five seeds, solves puzzles, deals new
ones and tries illegal input, comparing the browser build with an independent
JavaScript port after every command.
