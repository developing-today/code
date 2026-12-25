# Window Tax

The assessor taxes every window on the facade, so some rooms must be shuttered. Shutter exactly the right rooms.

- The number beside each row and under each column says how many rooms it shutters.
- No two shuttered rooms share a wall. Corners may touch.
- Tenants, shown in brackets, live in rooms that stay open. A tenant's number says how many of its four diagonals reach the edge of the facade without crossing a shutter. Every tenant keeps at least one.

W, A, S and D move the cursor. X shutters or opens a room, and Z puts or clears a dot to note that a room stays open. A row or a column with too many shutters is marked with `!`, and so is a tenant left with fewer clear diagonals than its number. Two shutters that share a wall are called out at once.

V before play picks the level. The Tutorial is one fixed 5 by 5 facade with five shutters and three tenants, and it has exactly one solution. Normal is 6 by 6 with eight shutters, and Hard is 7 by 7 with eleven. Those two are dealt from the seed: the shutters go down first, then tenants move into random lit rooms one at a time until a solver finds exactly one solution.

A solve scores 500, plus 25 for every shutter press under twice the shutter count. Saves hold the seed, the level and every input, at most 900, and restore replays them.

## Platforms and build

`app.toml` declares `id = "window-tax"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/window-tax` (`mode = "adapter"`), and all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/window-tax-web.wasm"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`, and 29 inline `expect` tests in `game/Game.roc`.

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Buttons/arrows move like WASD (`[^][<][v][>] [X shutter] [Z dot] [H hint] [Reset]`). Live score is 25 per satisfied row/column; `h` shutters one true room at a cost of three presses; `next` after a solve deals a new facade.
