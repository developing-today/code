# KenKen

A deterministic 6 by 6 KenKen puzzle for Plaza on `roc-world`, `roc-web-wasm`,
and line-oriented `roc-stdio`. Fill every cell with a digit from 1 to 6 so that
no digit repeats in a row or a column, and every cage reaches its target with
its operation.

## Controls

Commands are ASCII case-insensitive and capped at 200 UTF-8 bytes (inputs over
200 bytes are ignored as invalid):

- `b3 5` writes 5 into row B, column 3. `b3 0` or `clear b3` empties the cell.
- `note b3 125` toggles pencil marks 1, 2 and 5 in an empty cell.
- `select b3` picks a cell; a bare digit from 0 to 6 then fills it. A primary
  pointer release click (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":...,"y":...}`)
  on a grid cell (`x >= 2`, `y >= 3`, `(x - 2) / 7 < 6`, `(y - 3) / 3 < 6`)
  selects that cell.
- `hint` fills the first empty-or-wrong cell (in reading order) with its
  solution digit, through the ordinary placement path: it counts a move, can
  be undone (without refunding the hint), and can solve the puzzle. It costs
  150 score (below) and is refused once the puzzle is solved.
- `undo` takes back the last change to a value or its pencil marks.
- `next` deals the following puzzle, but only after solving; before a win it
  is a no-op that leaves the model (and its history) untouched.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

The view shows a `[Hint] [Undo] [Next] [Reset]` button row and a live score
in its status line: **25 per filled cell, -50 per conflict cell, -150 per
hint, +500 for solving** (signed; it can go negative). The score is derived
from the public grid and the hint count, never the solution. Solving reports
a grade by hints spent: **S** for none, **A** for up to 2, **B** for up to 5,
**C** beyond that.

Once the grid is solved, further moves, notes, hints and undos are refused
until a new puzzle is dealt (`next` or `new`). `stdio/main.roc` exposes
`Game.stdio_program` directly.

## Generation

Each puzzle number seeds a xorshift generator. The solution is a Latin square
built from a cyclic pattern with shuffled rows, columns and symbols. Cages grow
from the first free cell in reading order to one, two, three or four cells by
picking among free neighbours. A single cell shows its value; a pair takes
division when it divides evenly, else subtraction, addition or multiplication;
larger cages take addition or multiplication. Every host computes the same
cages from the same number.

## State, Wants, Records, and Snapshots

- **`wants`**: Returns `{"v":1,"subscribe":[],"requests":[]}` (pure; no host
  clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"kenken"`), `seed`, `puzzle`
  (string), `cages`, `values`, `notes`, `selected` (cell name or `null`),
  `filled`, `conflicts`, `moves`, `score`, `hints`, `grade` (`"S"`–`"C"` once
  won, else `null`), `won`, `message`, `board`, `hash` (string),
  `history_length`, and `app_result` (`app_id: "kenken"`,
  `result_kind: "puzzle"`, `players: ["player"]`,
  `outcome` in `"won" | "in_progress"`, `summary`). The solution never appears
  in the records or the view.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "history": [<canonical commands>], "hash": "<u64>"}`.
  `restore` validates all four required keys and `version == 1`, replays
  `history` (requiring every step to change state), verifies
  `rebuilt.history == history` and the replay `hash`, and falls back to
  `init(0)` on any parse, validation, replay, or hash failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `kenken` (`version = "0.1.0"`,
  `[program] kind = "roc-world"`, `source = "program/"`, web adapter route
  `/kenken`, `wasm_bundle = "web/kenken-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/kenken/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/program/build.sh
node pkgs/id/apps/kenken/test-web.mjs
```

- `roc test pkgs/id/apps/kenken/game/main.roc` runs the 23 inline `expect`
  tests in `game/Game.roc`.
- `program/build.sh` outputs `program/kenken.wasm` and `web/build.sh` outputs
  `web/kenken-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/kenken-stdio` (`--target=x64musl`).
- `test-web.mjs` plays random sessions on five seeds, solves puzzles, deals new
  ones and tries illegal input, comparing the browser build with an independent
  JavaScript port after every command.
