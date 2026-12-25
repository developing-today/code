# Slitherlink

A deterministic single-player loop-drawing puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26150).

Draw one closed loop along the edges of the grid. A numbered cell must have
exactly that many of its four sides on the loop; cells without a number may
have any. The loop never branches or crosses itself. The game is won when
every clue is met and the loop edges form one closed cycle.

## Deals

The seed picks a puzzle from the bank (5×5, 7×7 and 10×10) and one of its
eight rotations and reflections. At deal time a propagation solver must
decide every edge from the clues alone, which proves the puzzle has exactly
one solution; a puzzle that fails the check is skipped. The same seed and
size always give the same deal. `init(seed)` deals from every size
(`size_pref = 0`).

## Controls

An edge is unknown, on the loop, or crossed out. Commands are ASCII
case-insensitive. Horizontal edges are `h <row> <col>`, with row 1 to n+1
(the line of points above cell row `row`) and col 1 to n. Vertical edges are
`v <row> <col>`, with row 1 to n and col 1 to n+1 (the line of points left of
cell column `col`).

| Surface     | Action                                                                                                                                 |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `line h 2 3` draws an edge, `cross v 1 4` crosses one out, `clear h 2 3` makes it unknown again                                        |
| stdio, text | `reset` repeats the deal (no-op when history is empty); `new <seed> [0\|5\|7\|10]` deals again (`0` selects any size)                  |
| web, world  | Primary click cycles an edge unknown, loop, crossed; secondary click crosses or clears it. Pointer `x` and `y` count lattice positions |

Pointer coordinates run from 0 to 2n each way: points sit at even `x` and
even `y`, a horizontal edge at odd `x` and even `y`, and a vertical edge at
even `x` and odd `y`. The view draws `+` for points, `---` and `|` for loop
edges and `x` for crossed edges. Illegal moves (out of range, malformed, an
edge already in that state, or any move after the win) leave the state
unchanged. Crossing edges is optional and only helps you keep track.

## State, Wants, Records, and Snapshots

- **`wants`**: Returns `"{}"` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"slitherlink"`), `seed`, `size`,
  `clues` (`n` rows of digits or `.`), `h_edges` (`n+1` rows of `n` characters:
  `#` loop, `x` crossed, `.` unknown), `v_edges` (`n` rows of `n+1`
  characters), `moves`, `won`, and `app_result` (`app_id: "slitherlink"`,
  `result_kind: "completion"`, `players: ["player"]`,
  `outcome` in `"won" | "in_progress"`, `summary`). The solution never appears.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "size_pref": 0|5|7|10, "history": [<canonical moves>], "h_edges": [<rows>], "v_edges": [<rows>], "won": <bool>}`.
  `restore` validates `version == 1`, numeric `seed` and `size_pref`
  (`0`, `5`, `7`, or `10`), re-deals and replays every move (requiring history
  length to increment on each move), verifies `h_edges`, `v_edges`, and `won`
  match the replay, and falls back to `init(0)` on any failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `slitherlink` (`version = "0.1.0"`,
  `[program] kind = "roc-world"`, `source = "program/"`, web adapter route
  `/slitherlink`, `wasm_bundle = "web/slitherlink-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`).

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/slitherlink/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/slitherlink/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/slitherlink/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/slitherlink/stdio/build.sh
node pkgs/id/apps/slitherlink/test-web.mjs
```

- `roc test pkgs/id/apps/slitherlink/game/main.roc` runs the 50 inline `expect`
  tests in `game/Game.roc`.
- `program/build.sh` outputs `program/slitherlink.wasm` and `web/build.sh`
  outputs `web/slitherlink-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/slitherlink-stdio` (`--target=x64musl`).

All game rules live in `game/Game.roc`; the three entrypoints (`program/main.roc`,
`web/main.roc`, and `stdio/main.roc` exposing `Game.stdio_program`) only expose it.

Arcade flow (lane RR): live score (50 per satisfied clue + 500 solved) with clues-met progress in the view and `records`, `[Undo] [Hint] [Next] [Reset]` buttons, `undo` (replays history one move shorter, even after the win), `hint` (fixes the first edge disagreeing with the unique solution, recorded as the canonical move), and `next` after solving deals seed+1 at the same size.
