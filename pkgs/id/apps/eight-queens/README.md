# Eight Queens

Place 8 queens on an 8×8 board so that no queen attacks another — no two share a row, a column, or a diagonal. There are 92 solutions.

## Play

- Move the `[]` cursor with WASD or the arrow keys; `x` (or Space/Enter) places or removes a queen there. `h`/`hint` jumps the cursor to a safe square for a points cost. Sending two digits `rc` (row and column, each 0–7) still toggles that square directly.
- Attacked squares are shaded `x`, and a DANGER line calls out attacking pairs — or warns when the cursor square itself is attacked — before you commit. The goal line tracks queens placed (`[QQQ-----] 3/8`), solutions found, and the score at stake.
- `undo` removes the last queen placed; `restart` (or `reset`) clears the board for the current round.
- Solving shows a win banner with a grade (S for a flawless eight-move, no-hint solve; then A/B/C) and the round score: 1000 − 10/move − 50/hint in round 1, floor 100. Send `next` to bank that score and start the next round on a fresh board — each round adds 200 to the base score but charges 5 more per move and 25 more per hint, so later rounds reward cleaner solves. `next` before a solve does nothing.
- The save keeps every distinct solution you have found, so the counter tracks how many of the 92 you have found across sessions. The view's last line declares the button row (`[w] [a] [s] [d] [x] [h] [undo] [restart] [next]`) the host deck builds; every label is a command the game accepts verbatim.

## Portability

This pure solo puzzle (`id = "eight-queens"`, `name = "Eight Queens"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"` at `game/Game.roc:68`, 27 inline `expect` tests in `game/Game.roc`) has no timer or network seats and targets all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) at web route `/eight-queens` (`[interfaces.web] mode = "adapter"`) with `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/eight-queens-web.wasm"`. The save stores the placed queens in move order plus the found-solution keys (each key is the queen's column for rows 0–7) in the legacy `Q1<placed>:<found>` format; once `next` has banked a score, an optional `;<round>.<banked>` suffix is appended, and legacy saves without it restore as round 1 with nothing banked. Loading replays the placements and checks the exact encoding; bad data restarts with an empty board.
