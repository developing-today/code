# Kuromasu

A deterministic 7 by 7 Kuromasu puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Shade cells so that every
number sees exactly that many white cells along its row and column, counting
itself, no two shaded cells touch side by side, and all the white cells form
one orthogonally connected piece. A shaded cell blocks the view.

## Controls

- `shade b3` shades row B, column 3, `keep b3` marks it as white and
  `clear b3` takes the mark off.
- `b3` alone, or a click on the cell in the text view, cycles it from unknown
  to shaded to kept and back.
- `undo` takes back the last mark change.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

Numbered cells are always white, so marks on them are refused. In the text
view each cell takes three characters: a number, with `!` in front when it
already sees fewer cells than its count; `##` for a shaded cell, with `!` in
front when it touches another shaded cell; `o` for a kept cell; and `.` for an
unknown one. Unknown and kept cells both count as white for the win, so keep
marks are only notes. The status line counts shaded cells, numbers that do not
yet see their count, touching pairs of shaded cells and white pieces. Once the
puzzle is solved, further marks and undos are refused until a new puzzle is
dealt.

## Generation

Each puzzle number seeds a xorshift generator. It picks up to 80 cells at
random and shades each one that touches no shaded cell and leaves the white
cells in one piece, stopping at a target of 9 to 13 shaded cells. Six white
cells, in a shuffled order, then show how many cells they see.

A search fills the grid in reading order, trying white before shaded, and
prunes any shaded cell beside another, any shading that cuts the open cells
apart and any number that can no longer reach its count. While it finds a
second answer, the generator numbers one cell that rules that answer out: the
first white cell the other answer shades, or else the first white cell that
sees a different count there. When the search passes its budget of 1000
visited cells, the next unnumbered white cell in the shuffled order gets its
number instead. The loop ends once the search proves the hidden shading is the
only answer, so every deal has exactly one. The win check follows the rules
rather than the hidden shading.

## State and records

`records()` reports the puzzle number, the 49 numbers (0 for a blank cell),
every cell as `#` for shaded, `o` for kept or `.` for unknown, the shaded,
off-count, touching and white-piece counts, the move count, whether it is won,
the board and a hash. The hidden shading never appears in the records or the
view.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/kuromasu/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/program/build.sh
node pkgs/id/apps/kuromasu/test-web.mjs
```

`test-web.mjs` plays random marking sessions on five seeds, shades the hidden
cells to win, checks that 40 more seeded puzzles each have exactly one answer
and solve, deals new puzzles and tries illegal input, comparing the browser
build with an independent JavaScript port after every command.
