# Shikaku

Split the grid into rectangles so that every rectangle holds exactly one number, and that number is how many squares the rectangle covers.

A good rectangle is drawn with its own letter; one with no number, two numbers, or the wrong size is drawn with `#`. The puzzle is solved when the rectangles cover the grid and none shows `#`.

Each level has a bank of twelve puzzles with exactly one solution; `seed % 90` (`seed_count = 90`) picks a puzzle and one of eight symmetries (transpose, flip rows, flip columns), which keep the rules and the single solution. New runs start on difficulty `2` (Normal, 7 by 7).

Solving scores 500, plus 10 for every `x` or `f` press under three times the count of numbers.

## Controls and Input Caps

Inputs are matched as exact lowercase strings; unrecognized keys are ignored:

- `w`, `a`, `s`, `d` — move the cursor (`[ ]`).
- `x` — mark one corner (`+`), or mark the opposite corner to draw the rectangle between them and clear any rectangle it overlaps.
- `f` — drop a marked corner, or remove the rectangle under the cursor.
- `v` — before play (`path == ""`), cycle difficulty (`1` Easy 5 by 5, `2` Normal 7 by 7, `3` Hard 9 by 9, with numbers from 2 to 9).
- `reset` — restart the current seed via `init(m.seed)` (accepted even after the game ends).
- `records` (`roc-stdio` wrapper only, `stdio/main.roc`) — print `Game.program.records` JSON instead of the board view; any other line forwards to `Game.program.update` and exits inspection mode.

Reaching `max_path = 900` recorded UTF-8 bytes while `phase` is `"in_progress"` ends the run as `"lost"`.

## Records, Wants, and Snapshots

- **`wants`**: Returns `{"v":1,"subscribe":[],"requests":[]}` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `seat` (`1`), `humans` (`1`), `difficulty` (`1..3`), `cpu` (`false`), `score`, `p1`, `presses`, `clues`, and `app_result` (`app_id: "shikaku"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`).
- **`snapshot` / `restore`**: Encodes `SK1<seed+10:2><difficulty:1><path>` (`6..=906` bytes: 6-byte header `"SK1"` + 2-digit `seed + 10` in `10..=99` + 1-digit `difficulty` in `1..=3`, followed by up to `900` path bytes). `restore` replays the recorded keys and falls back to `init(0)` on any invalid prefix, length, bounds, or replay mismatch.

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `shikaku` (`version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/shikaku`, `wasm_bundle = "web/shikaku-web.wasm"`).
- **Platforms (8)**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

Build and verification commands (from `pkgs/id/`):

- `roc test apps/shikaku/game/main.roc` — runs the 16 inline `expect` tests in `game/Game.roc`.
- `apps/shikaku/program/build.sh` — builds the `roc-world` target (delegates to `scripts/build-midway.sh`; rejects arguments with exit 2).
- `apps/shikaku/web/build.sh` — builds `web/shikaku-web.wasm` (delegates to `scripts/build-midway.sh`; rejects arguments with exit 2).
- `apps/shikaku/stdio/build.sh` — builds the `roc-stdio` binary (delegates to `scripts/build-midway.sh`; rejects arguments with exit 2).
