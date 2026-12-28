# Masyu (masyu)

Masyu targets all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `id = "masyu"`, `name = "Masyu"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"` / `source = "program/"`, `[interfaces.web] mode = "adapter"` / `route = "/masyu"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/masyu-web.wasm"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` (`core/App.roc:185`), 23 inline `expect` tests in `core/App.roc`, and checked-in build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`). Draw one closed loop through the centres of the cells so that it passes through every pearl.

- The loop runs between the centres of side-by-side cells. It never crosses itself and never branches.
- At a white pearl (`o`) the loop goes straight through, and it turns in the cell before the pearl, the cell after it, or both.
- At a black pearl (`*`) the loop turns, and it goes straight through the cell before the pearl and the cell after it.

The app is pure: it reads no clock and no random source. Each puzzle, and how it is flipped, comes from the match seed and the puzzle number, so the same commands give the same puzzles on every platform. The seed is the world seed, or the number given to `new <seed>`.

## How a puzzle goes

1. A puzzle is a 6 by 6, 7 by 7 or 8 by 8 board of pearls.
2. `link <row> <col> <up|down|left|right>` draws a line from a cell to its neighbour, or erases it if it is already there. Rows and columns count from 0, and `u`, `d`, `l`, `r`, compass words (`north`/`east`/…) work too. Commands are case-insensitive, button labels (`[Hint]`, `Next puzzle`, `New match`) work verbatim, and aliases (`h`, `c`, `u`, `n`, `r`, `q`, `draw`, `restart`) drive the same commands; extra arguments are refused. `reset` erases every line while preserving the seed, puzzle, pearls, tally, hints and strikes.
3. `check` counts the pearls whose rule holds, the dead ends, the branches, strikes and hints used.
4. `hint` follows one loop that solves the puzzle. It erases the first line that loop does not use, or else draws the first line it does. Hints are counted, cost score, and are limited per puzzle (5, then 4 from puzzle 3, 3 from puzzle 5); undo and reset never refund them.
5. GOAL: one loop through every pearl. DANGER: drawing a branch or closing a loop that does not solve the puzzle is a strike (3 lose, 2 from puzzle 4); strikes are never refunded by undo or reset. The puzzle is solved as soon as the lines form one loop with no dead end or branch and every pearl's rule holds — any such loop counts. On a solve or a loss, `next` deals the next (harder) puzzle and `reset` retries the same one without double-counting a solve. The tally counts puzzles solved and lost and hints taken.

## What is shown

GOAL and DANGER lines, a live arcade score (100 a pearl met, 25 off a dead end, 50 off a branch, 150 off a hint this puzzle, 100 off a strike, a solve bonus of 500 plus 100 per puzzle past the first) and a `[Hint] [Check] [Undo] [Reset] [Next]` button row show in the view; solving reports the score and a grade by hints plus strikes this puzzle (S/A/B/C), and losing reports the score and the reset/next exits. Views and records carry the pearls, the lines drawn, the tally and the journal, never the loop that hints follow. A snapshot is the seed and the accepted (canonicalised) moves plus an additive `rules:2` field; a restore replays them, and a move list that does not replay is refused. Legacy snapshots without `rules` replay under the old unlimited-hint/no-strike rules and re-snapshot without the field. The viewer may be `p1`, who draws, or `spectator`, who only watches.

## Commands

| Command                                    | Effect                                                |
| ------------------------------------------ | ----------------------------------------------------- |
| `as p1\|spectator`                         | Choose the viewer                                     |
| `link <row> <col> <up\|down\|left\|right>` | Draw or erase the line to a neighbour                 |
| `reset`                                    | Erase lines, keep setup; retry after solve/loss       |
| `check`                                    | Count pearls met, dead ends and branches              |
| `hint`                                     | Erase one wrong line or draw one right line (limited) |
| `undo`                                     | Take back the last link, reset or hint                |
| `next`                                     | Deal the next puzzle once solved or lost              |
| `new <seed>`                               | Start a new match                                     |
| `help`, `quit`                             | Show the commands, or end the session                 |

## Manifest, Platforms & Build

- **Manifest:** `pkgs/id/apps/masyu/app.toml` (`id = "masyu"`, `name = "Masyu"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/masyu"`).
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/masyu-web.wasm"`).
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:185` declares `wants = |_model| "{}"`; see [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (23 inline `expect` checks).

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/masyu/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/masyu/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/masyu/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/masyu/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:185`)**: `wants = |_model| "{}"` declares
  zero subscriptions or host capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  matching `purity = "pure"` and `permissions = []` in `app.toml`.
