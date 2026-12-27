# Fifteen Puzzle (fifteen-puzzle)

The fifteen puzzle, for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26154).

The app is pure: it reads no clock and no random source. A seed from 1 to 1000000 sets the deal: the gap takes a random walk of 120 steps from the solved frame, never stepping straight back, so every deal can be solved. The same seed and moves give the same game on every platform.

## Rules

1. Fifteen tiles numbered 1 to 15 and one gap sit in a 4×4 frame.
2. A tile next to the gap, above, below or to either side, slides into it.
3. The puzzle is solved when the tiles read 1 to 15 in rows with the gap in the bottom right corner.

A refused command changes nothing and says why, for example `ERROR: not_next_to_gap 14`, `ERROR: no_tile to move down` or `ERROR: solved`.

## Commands

| Command                       | Effect                                                      |
| ----------------------------- | ----------------------------------------------------------- |
| `move <tile>`                 | Slide a tile next to the gap into it; `m` is short for it   |
| `up`, `down`, `left`, `right` | Slide the tile next to the gap that way; `u d l r` work too |
| `new [seed]`                  | Start deal 1 to 1000000, or the next deal                   |
| `restart`                     | Start the same deal again                                   |
| `help`, `quit`                | Show the commands, or end the session                       |

A direction names the way the tile moves: `up` slides the tile below the gap up into it.

## Records and saves

The puzzle has no hidden information. Records carry the deal number, the tiles, the rows as text, the move count, how many tiles sit in place, the journal and an `app_result` whose outcome is `solved` or `in_progress`.

A snapshot holds the seed, the tiles, the move count and the journal. A restore refuses a frame that does not hold each tile and the gap exactly once, or that cannot be solved, and starts deal 1 instead.

## Manifest (`app.toml`)

- **App**: `id = "fifteen-puzzle"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/fifteen-puzzle"`, `wasm_bundle = "web/fifteen-puzzle-web.wasm"`
- **Platforms & Capabilities**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` and 12 inline `expect` tests in `core/App.roc`)

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/fifteen-puzzle/core/main.roc
bash apps/fifteen-puzzle/program/build.sh
bash apps/fifteen-puzzle/web/build.sh
bash apps/fifteen-puzzle/stdio/build.sh
```

The layout follows the other games here: the game lives in `core/App.roc` (`purity = "pure"`, `permissions = []`), the `program/`, `web/` (`web/fifteen-puzzle-web.wasm`) and `stdio/` adapters each wrap it, and `line_mode = true` (`default_surface = "semantic"`) exposes it across `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.
