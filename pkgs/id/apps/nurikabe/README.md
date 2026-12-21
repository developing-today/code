# Nurikabe

A deterministic 7 by 7 Nurikabe puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Paint the sea so that every
island holds exactly one number and that many cells, all the sea is one
orthogonally connected piece, and no 2 by 2 block is all sea.

## Controls

- `sea b3` paints row B, column 3 as sea, `dot b3` marks it as island and
  `clear b3` takes the mark off.
- `b3` alone, or a click on the cell in the text view, cycles it from unknown
  to sea to island and back.
- `undo` takes back the last mark change.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

Numbered cells cannot be marked. Unknown and island cells both count as land
for the win, so island marks are only notes. The `Islands` line counts, for
each number, the cells joined to it through other island marks. Once the
puzzle is solved, further marks and undos are refused until a new puzzle is
dealt.

## Generation

Each puzzle number seeds a xorshift generator that grows a hidden layout on a
grid of sea. It first seeds up to six islands and grows each toward two to five
cells, then turns cells of any remaining 2 by 2 block of sea into land,
preferring cells that extend a small island. A cell only becomes land when it
does not join two islands, keeps every island at eight cells or fewer and
leaves the sea in one piece. A layout that still has a block of sea after 200
picks is dropped and grown again. Each island's size is shown at its
lowest-numbered cell. The win check follows the rules rather than the hidden
layout, so any valid painting wins.

## State and records

`records()` reports the puzzle number, the numbered cells, every cell as a
number, `#` for sea, `*` for an island mark or `.` for unknown, the island
counters, the sea size, the number of sea pieces and 2 by 2 pools, the move
count, whether it is won, the board and a hash. The hidden layout never
appears in the records or the view.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/nurikabe/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/program/build.sh
node pkgs/id/apps/nurikabe/test-web.mjs
```

`test-web.mjs` plays random marking sessions on five seeds, paints the hidden
sea to win, deals new puzzles and tries illegal input, comparing the browser
build with an independent JavaScript port after every command.
