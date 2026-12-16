# KenKen

A deterministic 6 by 6 KenKen puzzle for Plaza on `roc-world`, `roc-web-wasm`,
and line-oriented `roc-stdio`. Fill every cell with a digit from 1 to 6 so that
no digit repeats in a row or a column, and every cage reaches its target with
its operation.

## Controls

- `b3 5` writes 5 into column B, row 3. `b3 0` or `clear b3` empties the cell.
- `note b3 125` toggles pencil marks 1, 2 and 5 in an empty cell.
- `select b3` picks a cell; a bare digit from 0 to 6 then fills it, and a click
  on the board selects the cell under the pointer.
- `undo` takes back the last change to a value or its pencil marks.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

Once the grid is solved, further moves, notes and undos are refused until a
new puzzle is dealt.

## Generation

Each puzzle number seeds a xorshift generator. The solution is a Latin square
built from a cyclic pattern with shuffled rows, columns and symbols. Cages grow
from the first free cell in reading order to one, two, three or four cells by
picking among free neighbours. A single cell shows its value; a pair takes
division when it divides evenly, else subtraction, addition or multiplication;
larger cages take addition or multiplication. Every host computes the same
cages from the same number.

## State and records

`records()` reports the puzzle number, the cages with their targets, the
current values and pencil marks, the selected cell, filled and conflict counts,
the move count, whether it is won, the board and a hash. The solution never
appears in the records or the view.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/kenken/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/program/build.sh
node pkgs/id/apps/kenken/test-web.mjs
```

`test-web.mjs` plays random sessions on five seeds, solves puzzles, deals new
ones and tries illegal input, comparing the browser build with an independent
JavaScript port after every command.
