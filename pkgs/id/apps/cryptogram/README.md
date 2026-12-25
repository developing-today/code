# Cryptogram

A deterministic single-player cryptogram for Plaza targeting `roc-world`,
`roc-web-wasm`, line-oriented `roc-stdio`, and the text-protocol adapters
(`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). Each deal enciphers a short
public-domain quote with a seeded monoalphabetic substitution in which no
letter stands for itself. Spaces and punctuation stay in place. You decode the
quote by reading each cipher letter as a plain letter; the puzzle is solved
when every cipher letter in the quote is read correctly, and the author is
shown then.

## Manifest and capabilities

`app.toml` declares `primary_genre = "indie"`, `genres = ["indie", "strategy"]`,
`route = "/cryptogram"` (`mode = "adapter"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`, `line_mode = true`,
`wasm_bundle = "web/cryptogram-web.wasm"`, `purity = "pure"`, and
`permissions = []`. `game/Game.roc` implements `wants` as `"{}"` (no host
subscriptions or capability requests).

## Rules and controls

The same text commands work on every surface, in either case (inputs longer
than `64` UTF-8 bytes are ignored):

- `X=Y` or `map X Y`: read cipher letter X as plain letter Y.
- `X=.` or `clear X`: forget the reading of X.
- `hint`: fix the first cipher letter, in reading order, that is not yet read
  correctly. Any other cipher letter read as that plain letter is cleared.
- `reset`: start the same puzzle again.
- `new`: deal the next puzzle.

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

`snapshot` emits JSON `{ version: 1, seed, history, guesses, hints, won }`,
where `history` holds canonical `"map X Y"`, `"clear X"`, or `"hint"` strings
and `guesses` is a 26-character string (`.` for unread, uppercase `A`–`Z` for
mapped). `restore` verifies all six fields, `version == 1`, a clean replay of
every `history` entry from `deal(seed)` where each step changes state and
reproduces `history`, and exact equality with `guesses`, `hints`, and `won`;
any invalid or inconsistent snapshot falls back to `init(0)`.

`records` emits JSON with `app_id` (`"cryptogram"`), `seed`, `ciphertext`,
`decoded`, `mapping` (frequency-ordered array of `{ cipher, plain, count, conflict }`,
with `plain` set to `""` when unread), `conflicts`, `mapped_letters`,
`total_letters`, `hints`, `moves`, `author` (`""` until `won` is `true`),
`won`, and `app_result` (`{ app_id: "cryptogram", result_kind: "completion", players: ["player"], outcome: "won" | "in_progress", summary }`).
The key, the quote and the author stay out of public records until the puzzle
is solved.

## Build and test

From the repository root (remote CI is the supported verification path;
`game/Game.roc` contains 22 `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cryptogram/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cryptogram/stdio/build.sh
node pkgs/id/apps/cryptogram/test-web.mjs
```

Build outputs (`program/cryptogram.wasm`, `web/cryptogram-web.wasm`, and
`stdio/cryptogram-stdio`) are gitignored. All game rules and transitions live
in `game/Game.roc`; the three platform entrypoints only expose that shared
implementation.
