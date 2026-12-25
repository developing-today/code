# Window Tax

The assessor taxes every window on the facade, so some rooms must be shuttered. Shutter exactly the right rooms.

- The number beside each row and under each column says how many rooms it shutters.
- No two shuttered rooms share a wall. Corners may touch.
- Tenants, shown in brackets, live in rooms that stay open. A tenant's number says how many of its four diagonals reach the edge of the facade without crossing a shutter. Every tenant keeps at least one.

W, A, S and D move the cursor (arrows, capitals and the declared buttons work too). X shutters or opens a room, and Z puts or clears a dot to note that a room stays open. A row or a column with too many shutters is marked with `!`, and so is a tenant left with fewer clear diagonals than its number. Two shutters that share a wall are called out at once.

The assessor keeps a ledger: shuttering a room that should stay lit is a strike, and three strikes lose the facade (grade F); opening the room again does not erase the strike. The view shows the goal, par presses, the grade pace still attainable, strikes and hints, with a `DANGER` line at two strikes, when every shutter is placed on a wrong facade, or when the hints run out. `?` toggles help.

V before play picks the level. The Tutorial is one fixed 5 by 5 facade with five shutters and three tenants, and it has exactly one solution. Normal is 6 by 6 with eight shutters, and Hard is 7 by 7 with eleven. Those two are dealt from the seed: the shutters go down first, then tenants move into random lit rooms one at a time until a solver finds exactly one solution.

A solve scores 500, plus 25 for every shutter press under twice the shutter count (par), less 75 a strike and 50 a hint, floored at 250; a clean solve scores exactly what it always did. Live score is 25 per satisfied row/column, less 50 a strike and 25 a hint. Grades run S (perfect presses, no strikes or hints), A (by par, at most one of each), B, C and D for slower solves, and F for a loss. Hints shutter one true room at three presses each, at most three a facade. Next after a solve deals a harder facade (Tutorial to Normal to Hard, then Hard on a fresh seed); next after a loss deals a fresh facade at the same level, and Reset retries the same seed.

Saves are WT2 tapes holding the seed, the level and every accepted input, at most 900; strikes, hints, help and feedback are derived by replaying the tape. WT1 saves from before the ledger still restore under the old rules (no strikes, unlimited hints) and save back byte-identical as WT1; Reset, Next or the level key deals a fresh facade under the current rules.

## Platforms and build

`app.toml` declares `id = "window-tax"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/window-tax` (`mode = "adapter"`), and all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/window-tax-web.wasm"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`, and 47 inline `expect` tests in `game/Game.roc`.

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Declared button row for default-controls/text/terminal: `[^ w] [< a] [Down s] [> d] [Shutter x] [Dot z]` / `[Hint h] [Level v] [Help ?] [Next next] [Reset reset]` (the down button is `[Down s]`, since a bare `v` is the level key on a tape). Button labels, words (`hint`, `next`, `Down`), arrows and capitals all fold to the canonical tape keys. Records carry `strikes`, `hints` and `grade_rank` alongside marks, shutters and tenants.
