# Hex Minesweeper

A deterministic single-player Minesweeper on a hexagonal board for
`roc-world`, `roc-web-wasm` and line-oriented `roc-stdio` (#26135).

Every cell has up to six neighbours. A revealed cell shows how many of
them hold mines; a cell with none opens all its neighbours too. Reveal
every safe cell to win. Revealing a mine loses.

## Manifest and capabilities

Declared in `app.toml`:

- `id`: `"hex-minesweeper"`, `route`: `"/hex-minesweeper"`, `mode`: `"adapter"`
- `supported`: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- `default_surface`: `"text"`, `line_mode`: `true`, `wasm_bundle`: `"web/hex-minesweeper-web.wasm"`
- `purity`: `"pure"`, `permissions`: `[]` (`wants` returns `"{}"`)

## Boards

The board is a hexagon with 4, 5 or 6 cells on a side (radius 3, 4 or 5):
37 cells with 6 mines, 61 with 10, or 91 with 16. `init(seed)` picks the
size from the seed. Mines are placed at the first reveal, from the seed
and that cell, and never on the first cell or its neighbours, so the first
reveal always opens an area. The same seed and first reveal always give
the same mines.

## Controls

Rows are numbered from 1 at the top, and cells from 1 at the left of each
row.

| Surface     | Action                                                                                                                                    |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `reveal <row> <place>`, `flag <row> <place>` (toggles), `chord <row> <place>`                                                             |
| stdio, text | `reset` repeats the board; `new <seed>` picks radius via `init(seed)` and `new <seed> <3\|4\|5>` starts with an explicit radius           |
| web, world  | Primary click reveals a hidden cell or chords a number; secondary click toggles a flag. Pointer `y` is the row and `x` the place, from 0. |

Chording a revealed number whose adjacent flags equal it reveals its other
hidden neighbours. The view shows `#` for hidden cells, `F` for flags, a
digit or `.` for revealed cells, and after the end `*` for mines and `X`
for the one that went off. Illegal moves (out of range, malformed, no
change, or any move after the end) leave the state unchanged.

## State

- `snapshot` emits JSON `{"version":1,"seed":...,"radius":...,"history":[...],"board":[...],"status":"..."}` holding the seed, radius, and move history with the board and status as checks.
- `restore` rebuilds the board from `seed` and `radius`, replays `history`, and falls back to `init(0)` if any field is invalid, any move does not apply, or the `board`/`status` checks disagree.
- `records` emits JSON with 9 top-level keys (`app_id`, `seed`, `radius`, `mines`, `board`, `revealed`, `moves`, `status`, and `app_result` containing `app_id`, `result_kind: "completion"`, `players: ["player"]`, `outcome: "in_progress" | "won" | "lost"`, and `summary`). The board reflects what the player sees; mines appear only once the game has ended.

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` defines 20 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hex-minesweeper/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/stdio/build.sh
node pkgs/id/apps/hex-minesweeper/test-web.mjs
```

Build outputs: `program/hex-minesweeper.wasm`, `web/hex-minesweeper-web.wasm`, and `stdio/hex-minesweeper-stdio`. All game rules live in `game/Game.roc`; the three entrypoints only expose it.

Arcade flow (lane RR): live score (10 per safe cell + 500 clear bonus), mines-left/safe-left counts with an over-flagged warning, `[Hint] [Next] [Reset]` buttons, `hint` reveals a safe cell (recorded as the canonical reveal), and `next` after the end deals seed+1 - a bigger radius after a win.
