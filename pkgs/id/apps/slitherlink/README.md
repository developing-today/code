# Slitherlink

A deterministic single-player loop-drawing puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26150).

Draw one closed loop along the edges of the grid. A numbered cell must have
exactly that many of its four sides on the loop; cells without a number may
have any. The loop never branches or crosses itself. A puzzle is won when
every clue is met and the loop edges form one closed cycle, and lost when
its move budget runs out first. Solving banks the score and `next` climbs
a level: the grid grows 5×5 → 7×7 → 10×10, the move budget tightens, and
the hint allowance shrinks (3, then 2, then 1).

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
| stdio, text | `undo` takes back a move (never refunds a hint); `hint` fixes one wrong edge (−75 points, limited per puzzle); `check` reports contradictions |
| stdio, text | `next` after a win banks the score and deals seed+1 one size larger; after a loss it skips the puzzle. Before either it explains why not |
| stdio, text | `reset` repeats the deal, keeping level and banked score; `new <seed> [0\|5\|7\|10]` starts a fresh campaign (`0` selects any size)       |
| web, world  | Primary click cycles an edge unknown, loop, crossed; secondary click crosses or clears it. Pointer `x` and `y` count lattice positions |

Pointer coordinates run from 0 to 2n each way: points sit at even `x` and
even `y`, a horizontal edge at odd `x` and even `y`, and a vertical edge at
even `x` and odd `y`. The view draws `+` for points, `---` and `|` for loop
edges and `x` for crossed edges, and declares the button row
`[Undo] [Hint] [Check] [Next] [Reset]`; the same words typed in the text
box or Quake terminal run the same commands, so keyboard play is identical.
Illegal moves (out of range, malformed, an edge already in that state, or
any move after the win or loss) leave the board and history unchanged and
say why in the view's notice line instead of failing silently. Crossing
edges is optional and only helps you keep track.

## Scoring, Danger, and Losing

The live score is the banked campaign total plus 50 per satisfied
non-zero clue and, once solved, a bonus of `500 + 10×size + 100×(level−1)`,
minus 75 per hint used and 25 per live contradiction. Contradictions —
an over-full or unreachable clue, a branching point, a dead-end point, or
a premature closed loop — raise a `DANGER:` line in the view (derived
from the clues alone, never the solution) until fixed; `check` asks for
that verdict on demand. The move budget is every edge once plus
corrections (`2n(n+1) + 4n`, tightening by 5 per level), shown as moves
left in the view; spending it unsolved loses the puzzle, after which
moves, hints and undo are refused and `next` (skip) or `reset` (retry)
are the way out, both keeping the level and banked score.

## State, Wants, Records, and Snapshots

- **`wants`**: Returns `"{}"` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"slitherlink"`), `seed`, `size`,
  `clues` (`n` rows of digits or `.`), `h_edges` (`n+1` rows of `n` characters:
  `#` loop, `x` crossed, `.` unknown), `v_edges` (`n` rows of `n+1`
  characters), `moves`, `moves_left`, `level`, `banked`, `hints_used`,
  `hints_left`, `danger`, `score`, `clues_met`, `won`, `lost`, and
  `app_result` (`app_id: "slitherlink"`, `result_kind: "completion"`,
  `players: ["player"]`, `outcome` in `"won" | "lost" | "in_progress"`,
  `summary`). The solution never appears.
- **`snapshot` / `restore`**: Encodes version-2 JSON
  `{"version": 2, "seed": <u64>, "size_pref": 0|5|7|10, "history": [<canonical moves>], "h_edges": [<rows>], "v_edges": [<rows>], "won": <bool>, "lost": <bool>, "level": <u64>, "banked": <u64>, "hints": <u64>, "notice": <u64>}`.
  `restore` also accepts legacy version-1 snapshots (the same shape minus
  the campaign fields, restored at level 1 with nothing banked; a legacy
  history longer than today's move budget still replays, with the loss
  derived afterwards). It validates the version, numeric `seed` and
  `size_pref` (`0`, `5`, `7`, or `10`) and the campaign ranges, re-deals
  and replays every move (requiring history length to increment on each
  move), verifies `h_edges`, `v_edges`, `won` (and `lost` for version 2)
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

- `roc test pkgs/id/apps/slitherlink/game/main.roc` runs the 53 inline `expect`
  tests in `game/Game.roc`.
- `program/build.sh` outputs `program/slitherlink.wasm` and `web/build.sh`
  outputs `web/slitherlink-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/slitherlink-stdio` (`--target=x64musl`).

All game rules live in `game/Game.roc`; the three entrypoints (`program/main.roc`,
`web/main.roc`, and `stdio/main.roc` exposing `Game.stdio_program`) only expose it.

Arcade flow (lanes RR + VH): a campaign of escalating puzzles — solving banks the score and `next` deals seed+1 one size larger at the next level with a tighter move budget and fewer hints; spending the budget loses, and `next`/`reset` skip or retry without dropping level or banked score. Live score (50 per satisfied non-zero clue + solved bonus, −75 per hint, −25 per contradiction) with clues/moves/hints progress in the view and `records`, the declared `[Undo] [Hint] [Check] [Next] [Reset]` button row (same typed commands), `undo` (replays history one move shorter, even after the win, never refunding a hint), limited `hint` (fixes the first edge disagreeing with the unique solution, recorded as the canonical move), `check`/`DANGER:` contradiction feedback from the clues alone, and a notice line explaining every invalid or refused command.
