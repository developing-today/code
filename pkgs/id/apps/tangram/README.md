# Tangram

The seven-piece dissection puzzle for Plaza on `roc-world`, `roc-web-wasm`, and
line-oriented `roc-stdio`. Each puzzle number gives a silhouette built from the
seven tans; slide, turn and flip the pieces until they fill it.

## Controls

The pieces are `L1` and `L2` (large triangles), `M` (medium triangle), `S1` and
`S2` (small triangles), `Q` (square) and `P` (parallelogram).

- `L1 w 3` moves a piece three units west. The directions are `e`, `ne`, `n`,
  `nw`, `w`, `sw`, `s` and `se` (or `right`, `up`, `left`, `down`), and the
  count runs from 1 to 12. A unit is the small triangle's leg, so a diagonal
  step moves the same distance as a straight one.
- `M turn` turns a piece 45 degrees counterclockwise; `M turn cw` turns it
  clockwise.
- `P flip` flips a piece over.
- `hint` puts the first piece that is out of place where the outline has it.
- `undo` steps back one accepted command (no-op at the initial state).
- `new` / `next` deals the next puzzle; `reset` returns to the seed's first puzzle.

A move that would push any corner off the 20 by 11 board is refused. The puzzle
is solved when every piece lies wholly inside the outline and no two pieces
overlap, so any arrangement that fills the outline counts, not only the one the
generator used. A solved puzzle takes only `new` / `next` and `reset`. The view
displays an arcade score (`100` per piece inside plus a `500` solve bonus, minus
`25` per overlap and `30` per hint, floored at `0`) and the button row
`[Hint] [Undo] [Next] [Reset]`.

The board is drawn with one character per quarter unit across and half a unit
down: each piece has its own letter and the uncovered outline shows as dots.

## Exact geometry

Turning by 45 degrees brings in the square root of two, so every coordinate is
kept as `a + b√2` with integer `a` and `b`. Comparisons, the clipping that
measures overlaps and the test for whether two pieces share an edge all work on
those pairs with integer arithmetic, so every host agrees exactly.

## Generation

Each puzzle number seeds a xorshift generator. Starting from the classic
square, it moves a random piece eight times to a random spot that keeps the
figure connected along whole edges, free of overlaps and within six units
across, then turns and flips the whole figure and sets it near the board's
corner. The pieces start in a tray to the right of the outline.

## State and records

`records()` reports `app_id`, `seed`, the puzzle number, every piece's turn,
flip and position, how many pieces are inside the outline, how many pairs
overlap, the moves and hints used, whether it is solved, the status message,
the board text, the hash, `history_length`, and `app_result` (`result_kind: "puzzle"`).

`snapshot` / `restore` use `HistorySave.write` / `HistorySave.restore` to store
the seed, every accepted command, and the hash. Restoring replays the commands
and falls back to `init(0)` when the replay hash does not match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tangram/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tangram/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tangram/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tangram/program/build.sh
node pkgs/id/apps/tangram/test-web.mjs
```

`test-web.mjs` plays random sessions on five seeds, solves each puzzle with
hints and again by hand with the matching pieces swapped, round-trips
snapshots, deals new puzzles and tries illegal input, comparing the browser
build with an independent JavaScript port after every command.

## Manifest & Platform Summary (`app.toml`)

- **App ID / Name / Version:** `tangram` / Tangram / `0.1.0` (`primary_genre = "indie"`, `genres = ["indie", "strategy"]`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/tangram"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Web WASM bundle:** `web/tangram-web.wasm`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` `wants` returns `"{}"`)
- **Inline tests:** `game/Game.roc` contains 16 inline `expect` checks executed via `roc test pkgs/id/apps/tangram/game/main.roc`.
