# Anagram Arena

A deterministic single-player anagram round for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Each deal shows a seeded,
shuffled rack of seven letters. Build words of three or more letters from the
rack, using each letter no more often than the rack holds it. The word list for
each rack is bundled in `game/Game.roc`, so play is offline and deterministic.

## Rules and controls

- Type a word, or `guess WORD`, in either case. Each submission uses one of
  20 turns. A word on the list scores 1, 2, 3, 5 or 8 points for 3, 4, 5, 6 or
  7 letters; any other buildable word is a miss.
- `shuffle` reorders the rack without using a turn.
- `giveup` ends the round early, and `reset` deals the same rack again.

The round ends when the turns run out, every word on the list is found, or you
give up. It is won with at least 24 points. The best word, which uses all seven
letters, and the words you missed are shown then. Letters not on the rack,
words shorter than three letters, repeated submissions and any move after the
round ends are ignored without changing state.

## Deal seed

`init(seed)` picks rack `seed % 8` and shuffles its letters with a xorshift
Fisher-Yates shuffle seeded by `seed XOR 6364136223846793005`; a shuffle that
leaves the best word in order is rotated by one letter. Each `shuffle` command
reshuffles with the seed and the number of earlier shuffles. The same seed and
moves always give the same state.

## State and records

The canonical snapshot holds the seed and every accepted move, plus the found
words, misses, score, turns and result, which must agree with a replay of the
moves. Invalid snapshots restore a fresh seed-zero deal. The public records
hold the rack, the player's own submissions, the score and the turns; the word
list, the best word and the missed words stay out of them until the round is
over.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/anagram-arena/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/anagram-arena/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/anagram-arena/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/anagram-arena/stdio/build.sh
node pkgs/id/apps/anagram-arena/test-web.mjs
```

All game rules and transitions live in `game/Game.roc`; the three platform
entrypoints only expose that shared implementation.

## Manifest metadata (`app.toml`)

- **App:** `id = "anagram-arena"`, `name = "Anagram Arena"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`
- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/anagram-arena"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/anagram-arena-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_model| "{}"`; 24 `expect` tests in `game/Game.roc`, plus `test-web.mjs`)
