# Akari Light Up

A deterministic 7 by 7 Akari (Light Up) puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Place bulbs on white cells so
that every white cell is lit, no bulb shines on another bulb, and every
numbered wall touches exactly that many bulbs. A bulb lights its own cell and
every cell along its row and column until a wall.

## Controls

- `bulb b3` puts a bulb in row B, column 3, `mark b3` marks it as no bulb and
  `clear b3` empties it.
- `b3` alone, or a click on the cell in the text view, toggles a bulb.
- `undo` takes back the last change.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

The board shows walls as their numbers, bulbs as `@` (or `!` when a bulb
shines on another), lit cells as `+`, no-bulb marks as `x` and dark cells as
`.`. Walls cannot be marked. Once the puzzle is solved, further changes and
undos are refused until a new puzzle is dealt.

## Generation

Each puzzle number seeds a xorshift generator. Every cell in the top half is a
wall with a one in four chance, mirrored through the centre. The white cells
are then visited in a shuffled order and each one that is still dark gets a
bulb, and every wall is numbered with its count of neighbouring bulbs. A small
solver counts the answers to that puzzle; when there is more than one, the
next number in the seed's chain is tried, so every dealt puzzle has exactly
one answer (after forty tries the last puzzle is kept). The puzzle number shown
is the one that was kept.

## State and records

`records()` reports the puzzle number, the walls with their numbers, every cell
as shown on the board, the lit and white cell counts, the bulbs that shine on
another bulb, the walls with the right number of bulbs, the move count,
whether it is won, the board and a hash. The answer never appears in the
records or the view.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/akari-lightup/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/program/build.sh
node pkgs/id/apps/akari-lightup/test-web.mjs
```

`test-web.mjs` plays random sessions on five seeds, places the hidden bulbs to
win, deals new puzzles and tries illegal input, comparing the browser build
with an independent JavaScript port, solver included, after every command.
