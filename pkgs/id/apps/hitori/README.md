# Hitori

A deterministic 7 by 7 Hitori puzzle for Plaza on `roc-world`, `roc-web-wasm`,
and line-oriented `roc-stdio`. Shade cells so that no digit repeats among the
white cells of any row or column, no two shaded cells touch side by side, and
all the white cells form one orthogonally connected piece.

## Controls

- `shade b3` shades row B, column 3, `keep b3` marks it as white and
  `clear b3` takes the mark off.
- `b3` alone, or a click on the cell in the text view, cycles it from unknown
  to shaded to kept and back.
- `undo` takes back the last mark change.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

In the text view each digit has a marker in front of it: `#` for shaded, `!`
for a white cell whose digit another white cell in its row or column repeats,
`o` for a kept cell and a space otherwise. Unknown and kept cells both count
as white for the win, so keep marks are only notes. The status line counts
shaded cells, repeated white cells, touching pairs of shaded cells and white
pieces. Once the puzzle is solved, further marks and undos are refused until a
new puzzle is dealt.

## Generation

Each puzzle number seeds a xorshift generator. It shuffles rows, columns and
symbols to build a Latin square of the digits 1 to 7, then picks up to 80
cells at random and shades each one that touches no shaded cell and leaves the
white cells in one piece, stopping at a target of 11 to 15 shaded cells.
Each shaded cell's digit is then replaced by a digit of a white cell in its
row or column, so it has to be shaded. The win check follows the rules rather
than the hidden shading, so any valid shading wins.

## State and records

`records()` reports the puzzle number, the 49 digits, every cell as `#` for
shaded, `o` for kept or `.` for unknown, the shaded, repeat, touching and
white-piece counts, the move count, whether it is won, the board and a hash.
The hidden shading never appears in the records or the view.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hitori/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/program/build.sh
node pkgs/id/apps/hitori/test-web.mjs
```

`test-web.mjs` plays random marking sessions on five seeds, shades the hidden
cells to win, checks that 60 more seeded puzzles solve, deals new puzzles and
tries illegal input, comparing the browser build with an independent
JavaScript port after every command.
