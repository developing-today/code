# Cryptogram

A deterministic single-player cryptogram for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Each deal enciphers a short
public-domain quote with a seeded monoalphabetic substitution in which no
letter stands for itself. Spaces and punctuation stay in place. You decode the
quote by reading each cipher letter as a plain letter; the puzzle is solved
when every cipher letter in the quote is read correctly, and the author is
shown then.

## Rules and controls

The same text commands work on every surface, in either case:

- `X=Y` or `map X Y`: read cipher letter X as plain letter Y.
- `X=.` or `clear X`: forget the reading of X.
- `hint`: fix the first cipher letter, in reading order, that is not yet read
  correctly. Any other cipher letter read as that plain letter is cleared.
- `reset`: start the same puzzle again.

The key line lists each cipher letter with its reading (`?` when unread) and
how often it appears, most frequent first, as a frequency hint. A `!` marks a
conflict, where one plain letter is used for two cipher letters. Illegal moves
(a letter that is not in the quote, reading a letter as itself, repeating the
current reading, clearing an unread letter, any move after the solve) are
ignored without changing state.

## Deal seed

`init(seed)` picks quote `seed % 12` from the table in `game/Game.roc` and
builds the key with a xorshift Fisher-Yates shuffle seeded by
`seed XOR 6364136223846793005`; each fixed point is then swapped with its
successor, which always leaves a derangement. The same seed always deals the
same puzzle.

## State and records

The canonical snapshot holds the seed and every accepted move, plus the
guesses, hint count and result, which must agree with a replay of the moves.
Invalid snapshots restore a fresh seed-zero deal. The public records hold the
cipher text, the player's own readings, letter counts, conflicts and progress;
the key, the quote and the author stay out of them until the puzzle is solved.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cryptogram/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/stdio/build.sh
node pkgs/id/apps/cryptogram/test-web.mjs
```

All game rules and transitions live in `game/Game.roc`; the three platform
entrypoints only expose that shared implementation.
