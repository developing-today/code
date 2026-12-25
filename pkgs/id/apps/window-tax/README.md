# Window Tax

The assessor taxes every window on the facade, so some rooms must be shuttered. Shutter exactly the right rooms.

- The number beside each row and under each column says how many rooms it shutters.
- No two shuttered rooms share a wall. Corners may touch.
- Tenants, shown in brackets, live in rooms that stay open. A tenant's number says how many of its four diagonals reach the edge of the facade without crossing a shutter. Every tenant keeps at least one.

W, A, S and D (or the arrow keys) move the cursor. X shutters or opens a room, and Z puts or clears a dot to note that a room stays open. The declared button row `[Up] [Left] [Down] [Right] [Shutter] [Dot] [Hint] [Level] [Reset] [Next]`, typed words (`hint`, `next`, `reset`, ...), capitals and WASD are the same commands on text, terminal and button surfaces. A row or a column with too many shutters is marked with `!`, and so is a tenant left with fewer clear diagonals than its number. Two shutters that share a wall are called out at once.

V (Level) cycles the level on this seed at any point, Reset retries this facade, and Next deals the next seed at any point; Next after a win escalates a level (Tutorial to Normal to Hard), after a skip or a loss it keeps the level. H (Hint) costs three presses and first opens a wrongly shuttered room, otherwise shutters one true room. The Tutorial is one fixed 5 by 5 facade with five shutters and three tenants, and it has exactly one solution. Normal is 6 by 6 with eight shutters, and Hard is 7 by 7 with eleven. Those two are dealt from the seed: the shutters go down first, then tenants move into random lit rooms one at a time until a solver finds exactly one solution.

A solve scores 500, plus 25 for every shutter press under twice the shutter count (par); live score is 25 per satisfied row or column. The assessor allows three times the shutter count in presses: past par the view warns `DANGER` with the presses left, and spending past the budget without solving loses the facade (a winning press still counts). Saves hold the seed, the level and every input, at most 900, and restore replays them; a legacy tape that toggled past the press budget before it existed still restores exactly under the old rules.

## Platforms and build

`app.toml` declares `id = "window-tax"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/window-tax` (`mode = "adapter"`), and all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/window-tax-web.wasm"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`, and 40 inline `expect` tests in `game/Game.roc`.

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Buttons/arrows move like WASD (`[Up] [Left] [Down] [Right] [Shutter] [Dot] [Hint] [Level] [Reset] [Next]`). Live score is 25 per satisfied row/column; `h` helps at a cost of three presses; the press budget is three times the shutter count with a `DANGER` warning past par; `next` deals a new facade at any point and escalates a level after a win.
