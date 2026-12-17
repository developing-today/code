# Letter Lattice

A deterministic 4 by 4 word hunt on letter dice for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Find words of three or more
letters by chaining dice that touch, sideways or diagonally, using each die at
most once per word.

## Controls

- Type a word such as `hop` to guess it.
- Or trace it: `c2`, `d3`, `d2` add dice to the path (row letter, then column),
  each touching the last; `enter` or naming the last die again submits the
  path. A click on a die in the board does the same as naming it.
- `back` drops the last die from the path; `clear` empties it.
- `tick` advances the round clock by one second; `end` finishes the round early.
- `new` deals the next board; `reset` returns to the seed's first board.

Words in the bundled list that the board holds score 1 point for three or four
letters, 2 for five, 3 for six, 5 for seven and 11 for eight or more. A word
that is in the list but not on the board, or not in the list at all, counts as
a miss. The round lasts 180 seconds of ticks; when it ends, the board's words
that nobody found are shown, and only `new` or `reset` continue.

## Generation

Each board number seeds a xorshift generator that rolls sixteen dice from a
64-letter bag weighted toward vowels and common consonants. The board's words
are every word of the bundled list (about 3,150 common English words of three
to seven letters, kept in `game/Game.roc`) that traces on it. A board with
fewer than fifteen words is rerolled from the next number in the chain, so
every deal has something to find. Every host computes the same board from the
same number.

## State and records

`records()` reports the board number and grid, the current path, the found
words, score, seconds left, misses, whether the round is over, the number of
words on the board, the board text and a hash. The board's word list appears
only as `missed_words` once the round is over.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/letter-lattice/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/program/build.sh
node pkgs/id/apps/letter-lattice/test-web.mjs
```

`test-web.mjs` plays random sessions on five seeds, finds every word on each
board, runs the clock out, deals new boards and tries illegal input, comparing
the browser build with an independent JavaScript port after every command.
