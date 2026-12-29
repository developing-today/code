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
- `undo` takes back the last change to a value or its pencil marks.
- `hint` places the solution digit in one cell (preferring a clean empty
  cell, else correcting a wrong one) for 30 points; undoing it does not
  refund the cost.
- `check` reports conflicts, broken cages (cages that can no longer hit
  their target), completed cages and empty cells.
- `new` or `next` deals the next puzzle from the current one; after a solve
  it banks the score first. `reset` (or `restart`) restarts the current
  puzzle, keeping the banked score. The view declares a
  `[Hint] [Undo] [Next] [Reset]` button row; the bracketed texts are also
  accepted as commands.

Score is live in the view and records: +10 per filled cell that does not
clash, +25 per completed cage, +250 for solving, −30 per hint, −10 per
mistake (a digit that repeats in its row or column or breaks its cage,
called out immediately), −1 per move, floored at zero per puzzle. Solving
and pressing `next` banks the total into the following puzzles.

Once the grid is solved, further moves, notes, hints and undos are refused
until `next` deals another puzzle. `stdio/main.roc` exposes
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

- **`wants`**: Returns `{}` (pure; no host
  clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"kenken"`), `seed`, `puzzle`
  (string), `cages`, `values`, `notes`, `selected` (cell name or `null`),
  `filled`, `conflicts`, `broken_cages`, `cages_complete`, `moves`, `score`,
  `puzzle_score`, `banked`, `hints`, `mistakes`, `wins`, `won`, `message`,
  `board`, `hash` (string), `history_length`, and `app_result`
  (`app_id: "kenken"`, `result_kind: "puzzle"`, `players: ["player"]`,
  `outcome` in `"won" | "in_progress"`, `score`, `summary`). The solution
  never appears in the records or the view.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "history": [<canonical commands>], "hash": "<u64>"}`.
  `restore` validates all four required keys and `version == 1`, replays
  `history` (requiring every step to change state), verifies
  `rebuilt.history == history` and the replay `hash`, and falls back to
  `init(0)` on any parse, validation, replay, or hash failure. The hash
  formula is unchanged and `next` canonicalizes to the old `new` (the old
  `reset` cleared history rather than entering it), so snapshots written
  before score/hints/next existed still restore.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `kenken` (`name = "KenKen"`, `version = "0.1.0"`,
  `primary_genre = "indie"`, `genres = ["indie", "strategy"]`,
  `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]`
  `mode = "adapter"`, `route = "/kenken"`, `wasm_bundle = "web/kenken-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`game/Game.roc:652` returns `wants = |_model| "{}"`).

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/kenken/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kenken/program/build.sh
node pkgs/id/apps/kenken/test-web.mjs
```

- `roc test pkgs/id/apps/kenken/game/main.roc` runs the 21 inline `expect`
  tests in `game/Game.roc`.
- `program/build.sh` outputs `program/kenken.wasm` and `web/build.sh` outputs
  `web/kenken-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/kenken-stdio` (`--target=x64musl`).
- `test-web.mjs` plays random sessions on five seeds, solves puzzles, deals new
  ones and tries illegal input, comparing the browser build with an independent
  JavaScript port after every command.
