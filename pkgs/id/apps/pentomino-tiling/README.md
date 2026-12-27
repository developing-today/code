# Pentomino Tiling (pentomino-tiling)

Pentomino tiling on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`). Cover a rectangle of sixty cells with all twelve pentominoes, each used exactly once. Pieces may be turned and flipped.

The app is pure: it reads no clock and no random source. Each puzzle's rectangle comes from the match seed and the puzzle number, so the same commands give the same puzzles on every platform. The seed is the world seed, or the number given to `new <seed>`.

## How a puzzle goes

1. The rectangle is 6 by 10, 5 by 12 or 4 by 15, chosen by the seed and the puzzle number.
2. The pieces are named F, I, L, N, P, T, U, V, W, X, Y and Z. `show <piece>` lists a piece's orientations, numbered from 0, as rows of `#` and `.` joined by slashes. A piece has one, two, four or eight orientations.
3. `place <piece> <orientation> <row> <col>` puts the top-left corner of that orientation's box on a cell. Rows and columns count from 0. A piece already on the board, a cell off the board or an overlap is refused.
4. `remove <piece>` takes a piece back to the tray, and `undo` takes back the piece placed last.
5. `hint` follows one known tiling of the rectangle, turned or flipped by the seed. It takes back the first placed piece that does not match that tiling, or else places the piece that covers the first empty cell. Hints are capped per puzzle (12 on puzzle 1, then 9, 6, 4, then 3) and cost score (150 on puzzle 1, 50 more each puzzle after), so later puzzles cannot be hint-spammed to a tiling.
6. Each puzzle has a move budget: 48 accepted `place`/`remove`/`undo`/`hint` moves on puzzle 1, two fewer per puzzle down to 30. The view counts moves down and warns near the end. Spending the budget untiled **loses** the puzzle; `retry` redeals the same puzzle with a fresh board and budget (seed, viewer, tally and hints already spent are kept), or `next` skips it.
7. The rectangle is tiled when all twelve pieces are on it. Any tiling counts, not only the one hints follow. `next` deals the next puzzle, and the tally counts puzzles tiled and lost and hints taken.

## What is shown

A live arcade score kept across puzzles (500 a tiled puzzle, 10 a covered cell and 50 a placed piece on the current board, minus every hint's cost), the goal line (budget and hints left), and a declared button row `Buttons: [hint] [undo] [next] [retry] [reset] [help]` — each label an exact command, accepted in any case — show in the view; tiling reports moves used, the score and a grade by hints taken on that puzzle (S/A/B/C). Commands with missing, extra or non-numeric arguments are refused with a usage notice and change nothing. `reset` restarts the match on the same seed keeping the viewer. Views and records carry the board, the tray, the number of cells covered, the tally and the journal, never the tiling that hints follow. A snapshot is the seed and the accepted moves; a restore replays them, and a move list that does not replay is refused. The viewer may be `p1`, who places pieces, or `spectator`, who only watches.

## Commands

| Command                                   | Effect                                       |
| ----------------------------------------- | -------------------------------------------- |
| `as p1\|spectator`                        | Choose the viewer                            |
| `show <piece>`                            | List a piece's numbered orientations         |
| `place <piece> <orientation> <row> <col>` | Put a piece on the board                     |
| `remove <piece>`                          | Take a piece back to the tray                |
| `undo`                                    | Take back the piece placed last              |
| `hint`                                    | Fix one wrong piece or place one right piece |
| `next`                                    | Deal the next puzzle once this one is tiled or lost |
| `retry`                                   | Redeal this puzzle (not once tiled)          |
| `new <seed>`                              | Start a new match                            |
| `help`, `quit`                            | Show the commands, or end the session        |

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/pentomino-tiling/app.toml` (`id = "pentomino-tiling"`, `name = "Pentomino Tiling"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`)
- **Program & web interface:** `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/pentomino-tiling"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/pentomino-tiling-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `core/App.roc:158`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (29 `expect` checks via `roc test pkgs/id/apps/pentomino-tiling/core/main.roc`)
