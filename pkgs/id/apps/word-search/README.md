# Word Search

A deterministic single-player word-search game for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. The seeded deal places each
validated target forwards, backwards, vertically, or diagonally in a 10×10
letter grid. Remaining cells use seeded samples from the target-word letter
distribution (A–Z is the fallback for an empty word list). Words are
listed below the board; a target is marked found when its exact straight path
is selected, and the game ends when all displayed words are found.

Coordinates are row-major cell indices from 0 through 99. Use
`select <start-index> <end-index>` in text/stdio, or tap the start and end cells
in the web/world board; endpoints may be given in either order. Invalid,
non-straight, non-target, and out-of-range paths are
ignored without changing state. The `reset` command repeats the same deal.

`Game.deal(seed, words)` normalizes ASCII letters to uppercase, ignores empty,
malformed, duplicate, or overlong words, and deterministically omits any word
that cannot be placed. The public `init(seed)` deal uses ROCKET, PLANET, ORBIT,
COMET, and STAR. The full seed, board inputs, found words, current highlight,
and command history are covered by a canonical JSON snapshot. Invalid snapshots
restore a fresh seed-zero deal.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/word-search/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/word-search/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/word-search/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/word-search/stdio/build.sh
node pkgs/id/apps/word-search/test-web.mjs
```

All game rules and transitions live in `game/Game.roc`; the three platform
entrypoints only expose that shared implementation.

## Manifest & Platforms (`app.toml`)

- **App:** `id = "word-search"`, `name = "Word Search"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/word-search"`
- **Supported platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/word-search-web.wasm"`
- **Capabilities & tests:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` and 23 inline `expect` checks in `game/Game.roc`)

Score: 100 + 10/letter per word, +250 for the clear, −15 per miss, −50 per `hint` (marks an unfound word's first letter). Word sets rotate by seed (5/6/7 words); `next` after a win deals a new board. Buttons: `[Hint] [Next] [Reset]`; text `select` still works.
