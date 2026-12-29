# Fifteen Puzzle (fifteen-puzzle)

The fifteen puzzle, for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26154).

The app is pure: it reads no clock and no random source. A seed from 1 to 1000000 sets the deal: the gap takes a random walk of 120 steps from the solved frame, never stepping straight back, so every deal can be solved. The same seed and moves give the same game on every platform.

## Rules

1. Fifteen tiles numbered 1 to 15 and one gap sit in a 4×4 frame.
2. A tile next to the gap, above, below or to either side, slides into it.
3. The puzzle is solved when the tiles read 1 to 15 in rows with the gap in the bottom right corner.

A refused command changes nothing and says why, for example `ERROR: not_next_to_gap 14`, `ERROR: no_tile to move down` or `ERROR: solved`.

Each deal carries a **par** — twice the dealt frame's Manhattan distance (a lower bound on any solution), plus 10 per level — and a **move budget** of 3× par, never less than the scramble walk plus 60, so retracing the deal always fits. Solving grades **S** (within ¾ par), **A** (within par), **B** (1¼ par), **C** (1½ par), **D** (2 par) or **F**, counting each hint as 4 extra moves and each undo as 2; while playing, the status line shows the pace grade (effective moves plus the distance still to cover). Running out of budget unsolved **fails** the deal: slides and hints are refused with `ERROR: out_of_moves`, but undo steps back into play and restart replays the deal. Solving on the last budget move still wins. Move, hint and undo replies warn when the frame is close to solved (`CLOSE`), past par (`OVER PAR`) or within 25 moves of the budget (`DANGER`). The live score is 100 per tile home plus 1000 for solving, minus 2 a move, 50 a hint and 25 an undo.

## Commands

| Command                       | Effect                                                      |
| ----------------------------- | ----------------------------------------------------------- |
| `move <tile>`                 | Slide a tile next to the gap into it; `m` is short for it   |
| `up`, `down`, `left`, `right` | Slide the tile next to the gap that way; `u d l r` work too |
| `hint` (`tip`)                | Name the slide bringing tiles closest to home (−50 score)   |
| `undo` (`back`)               | Take a slide back (−25 score); also recovers a failed deal  |
| `status` (`score`)            | Show par, budget, moves left, distance and pace grade       |
| `next`                        | After solving, deal the next seed with a longer scramble    |
| `new [seed]`                  | Start deal 1 to 1000000, or the next deal; keeps your level |
| `restart` (`reset`, `retry`)  | Replay the same deal at the same level, counters cleared    |
| `help` (`?`), `quit` (`q`)    | Show the commands, or end the session                       |

The semantic view's button row offers one **Slide \<tile\>** button per tile that can slide right now (none once solved or failed), the four directions, Hint, Undo, Status, Next deal, New deal, Restart and Help, above a Goal panel restating par, budget and any warning.

A direction names the way the tile moves: `up` slides the tile below the gap up into it.

## Records and saves

The puzzle has no hidden information. Records carry the deal number, the tiles, the rows as text, moves/hints/undos, tiles in place, Manhattan distance, par, budget, moves left, grade, score, level, solved/failed flags, the journal and an `app_result` whose outcome is `solved`, `failed` or `in_progress`.

A snapshot (`FIFTEEN1`, unchanged) holds the seed, tiles, moves, hints, undos, level, the undo history (`past`), the journal, steps and the last message. Par, budget, grade and failure derive from those fields, so older snapshots restore as-is — one saved past its budget restores as failed, recoverable by undo or restart. A restore refuses a frame that does not hold each tile and the gap exactly once, or that cannot be solved, and starts deal 1 instead.

## Host ABI & Platform Contracts

`app.toml` declares `id = "fifteen-puzzle"`, `name = "Fifteen Puzzle"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/fifteen-puzzle"`, and `[platforms]` supporting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/fifteen-puzzle-web.wasm"`, `purity = "pure"`, `permissions = []`).

- **Host ABI & WANTS Protocol**: `core/App.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), with `core/App.roc:184` declaring `wants = |_model| "{}"` (matching `purity = "pure"`, `permissions = []`) and 23 inline `expect` tests.
- **Adapter Bindings**: `program/main.roc` and `web/main.roc` both export `program = App.program` (building `program/fifteen-puzzle.wasm` and `web/fifteen-puzzle-web.wasm`), while `stdio/main.roc` exports `program = App.stdio_program` (building `stdio/fifteen-puzzle-stdio`).

## Build and test

Run from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/fifteen-puzzle/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/fifteen-puzzle/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/fifteen-puzzle/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/fifteen-puzzle/stdio/build.sh
```

The layout follows the other games here: the game lives in `core/App.roc` (`purity = "pure"`, `permissions = []`), the `program/`, `web/` (`web/fifteen-puzzle-web.wasm`) and `stdio/` adapters each wrap it, and `line_mode = true` (`default_surface = "semantic"`) exposes it across `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.
