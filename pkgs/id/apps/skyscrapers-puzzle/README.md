# Skyscrapers

A deterministic 5 by 5 Skyscrapers puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Place a tower of height 1 to 5 in
every cell so that no height repeats in a row or a column. Each clue around the
edge counts the towers seen from that side, where a tower hides every shorter
tower behind it.

```
       1  2  3  4  5
       1  2  5  4  3
     +---------------+
A  1 | .  .  .  .  . | 3
B  2 | . [.] .  .  . | 2
```

## Controls

Commands are ASCII case-insensitive and capped at 200 UTF-8 bytes (inputs over
200 bytes are ignored as invalid):

- `b3 5` writes height 5 into row B, column 3. `b3 0` or `clear b3` empties the
  cell. Given cells, shown in parentheses, cannot change.
- `note b3 125` toggles pencil marks 1, 2 and 5 in an empty cell, which then
  shows `*`; the records list every cell's marks.
- `select b3` picks a cell; a bare height from 0 to 5 then fills it. A primary
  pointer release click (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":...,"y":...}`)
  on a grid cell (`6 <= x <= 20`, `4 <= y <= 8`) selects that cell.
- `undo` takes back the last change to a value or its pencil marks.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

The status line counts filled cells, cells that repeat a height in their row or
column, and clues whose line is full but shows a different number of towers.
Once the grid is solved, further moves, notes and undos are refused until a new
puzzle is dealt. `stdio/main.roc` exposes `Game.stdio_program` directly.

## Generation

Each puzzle number seeds a xorshift generator. The solution is a Latin square
built from a cyclic pattern with shuffled rows, columns and heights, and the 20
clues are counted from it. A solver then counts the answers the clues allow,
filling cells in reading order and pruning heights that a clue rules out. While
it finds a second answer, the first cell where that answer differs from the
solution becomes a given, so every deal has exactly one answer. Most deals need
no givens at all. Every host computes the same clues and givens from the same
number.

## State, Wants, Records, and Snapshots

- **`wants`**: Returns `{"v":1,"subscribe":[],"requests":[]}` (pure; no host
  clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"skyscrapers-puzzle"`), `seed`,
  `puzzle` (string), `top`, `bottom`, `left`, `right` (5-digit clue strings),
  `givens`, `values` (25-digit string), `notes`, `selected` (cell name or
  `null`), `filled`, `conflicts`, `clues_off`, `moves`, `won`, `message`,
  `board`, `hash` (string), `history_length`, and `app_result`
  (`app_id: "skyscrapers-puzzle"`, `result_kind: "puzzle"`,
  `players: ["player"]`, `outcome` in `"won" | "in_progress"`, `summary`).
  The solution never appears in the records or the view.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "history": [<canonical commands>], "hash": "<u64>"}`.
  `restore` validates all four required keys and `version == 1`, replays
  `history` (requiring every step to change state), verifies
  `rebuilt.history == history` and the replay `hash`, and falls back to
  `init(0)` on any parse, validation, replay, or hash failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `skyscrapers-puzzle` (`name = "Skyscrapers"`,
  `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`,
  web adapter route `/skyscrapers-puzzle`,
  `wasm_bundle = "web/skyscrapers-puzzle-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio"]`
  (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/skyscrapers-puzzle/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/skyscrapers-puzzle/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/skyscrapers-puzzle/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/skyscrapers-puzzle/stdio/build.sh
node pkgs/id/apps/skyscrapers-puzzle/test-web.mjs
```

- `roc test pkgs/id/apps/skyscrapers-puzzle/game/main.roc` runs the 17 inline
  `expect` tests in `game/Game.roc`.
- `program/build.sh` outputs `program/skyscrapers-puzzle.wasm` and
  `web/build.sh` outputs `web/skyscrapers-puzzle-web.wasm`
  (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`,
  `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/skyscrapers-puzzle-stdio`
  (`--target=x64musl`).
