# Masyu (masyu)

Masyu targets all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `id = "masyu"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/masyu`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/masyu-web.wasm"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, and 17 inline `expect` tests in `core/App.roc`. Draw one closed loop through the centres of the cells so that it passes through every pearl.

- The loop runs between the centres of side-by-side cells. It never crosses itself and never branches.
- At a white pearl (`o`) the loop goes straight through, and it turns in the cell before the pearl, the cell after it, or both.
- At a black pearl (`*`) the loop turns, and it goes straight through the cell before the pearl and the cell after it.

The app is pure: it reads no clock and no random source. Each puzzle, and how it is flipped, comes from the match seed and the puzzle number, so the same commands give the same puzzles on every platform. The seed is the world seed, or the number given to `new <seed>`.

## How a puzzle goes

1. A puzzle is a 6 by 6, 7 by 7 or 8 by 8 board of pearls.
2. `link <row> <col> <up|down|left|right>` draws a line from a cell to its neighbour, or erases it if it is already there. Rows and columns count from 0, and `u`, `d`, `l` and `r` work too. `reset` erases every line.
3. `check` counts the pearls whose rule holds, the dead ends and the branches.
4. `hint` follows one loop that solves the puzzle. It erases the first line that loop does not use, or else draws the first line it does. Hints are counted.
5. The puzzle is solved as soon as the lines form one loop with no dead end or branch and every pearl's rule holds. Any such loop counts, not only the one hints follow. `next` deals the next puzzle, and the tally counts puzzles solved and hints taken.

## What is shown

A live arcade score (100 a pearl met, 25 off a dead end, 50 off a branch, 150 off a hint, 500 for the solve) and a button row show in the view; solving reports the score and a grade by hints taken (S/A/B/C). Views and records carry the pearls, the lines drawn, the tally and the journal, never the loop that hints follow. A snapshot is the seed and the accepted moves; a restore replays them, and a move list that does not replay is refused. The viewer may be `p1`, who draws, or `spectator`, who only watches.

## Commands

| Command                                    | Effect                                       |
| ------------------------------------------ | -------------------------------------------- |
| `as p1\|spectator`                         | Choose the viewer                            |
| `link <row> <col> <up\|down\|left\|right>` | Draw or erase the line to a neighbour        |
| `reset`                                    | Erase every line                             |
| `check`                                    | Count pearls met, dead ends and branches     |
| `hint`                                     | Erase one wrong line or draw one right line  |
| `undo`                                     | Take back the last link, reset or hint       |
| `next`                                     | Deal the next puzzle once this one is solved |
| `new <seed>`                               | Start a new match                            |
| `help`, `quit`                             | Show the commands, or end the session        |
