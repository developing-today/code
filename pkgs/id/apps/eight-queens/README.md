# Eight Queens

Place 8 queens on an 8×8 board so that no queen attacks another — no two share a row, a column, or a diagonal. There are 92 solutions.

## Play

- Move the `[ ]` cursor (starting at square `27`) with `w`/`a`/`s`/`d` or `up`/`left`/`down`/`right`, and toggle a queen at the cursor with `x`/`space`/`enter`/`flip`. You can also send two digits `rc` (row and column, each `0`–`7`) to toggle that square directly.
- Send `h`/`hint` to jump the cursor to the first unattacked empty square (increments the hint counter).
- The board renders queens as `Q`, attacked empty squares as `x`, and safe empty squares as `.`, along with placed queen count, attacking pairs (conflicts), moves, and hints.
- `undo` removes the last queen placed (and increments `moves`); `reset` clears the board (`queens`, `moves`, `hints`, cursor back to `27`) while preserving all `found` solutions.
- Solving scores `1000 - (moves * 10 + hints * 50)` points with a floor of `100` (`0` while unsolved) and records each distinct solution across sessions (`found`/92).

## Portability

Declared in `app.toml` (`id = "eight-queens"`, `name = "Eight Queens"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/eight-queens"`), this pure solo puzzle (`purity = "pure"`, `permissions = []`, `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`, 17 inline `expect` tests in `game/Game.roc`) has no timer or network seats and targets all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/eight-queens-web.wasm"`. `game/Game.roc` exports `Game.program` (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) and `Game.stdio_program` (`init`, `update`, `view`); `records` emits JSON with `queens`, `conflicts`, `found`, `moves`, `hints`, `score`, and `app_result` (`result_kind = "completion"`, `outcome = "solved"` or `"in_progress"`). `snapshot` encodes `Q1<placed>:<found>` (two-digit decimal square indices `00`–`63` in move order plus `.`-prefixed 8-digit found-solution keys); `restore` replays the placements (setting `moves` to the restored queen count), verifies exact round-trip equality (`snapshot(rebuilt) == text`), and falls back to `init(0)` on malformed input.
