# Mine Sweep

Open every safe square of a seeded minefield without setting off a mine. Each open square shows how many of its eight neighbours hold mines.

| Level | Board | Mines |
| ----- | ----- | ----- |
| Easy | 9 by 9 | 10 |
| Normal | 16 by 16 | 40 |
| Hard | 30 by 16 | 99 |

WASD moves the cursor (`>`). X opens the square under it. The mines are laid on the first opening, away from that square and its neighbours, so the first opening always clears a patch. A square with no neighbouring mines (`.`) opens all of its neighbours too. X on an open number whose flags already match it opens the rest of its neighbours (chording); a wrong flag there sets off a mine. F cycles a hidden square through flag (`F`), question mark (`?`) and back. Flags stop X and flooding; question marks do not. V before play picks the level.

The header shows the mine counter (mines minus flags) and the turn count, which stands in for a timer: every open, chord and flag is a turn. A loss shows every mine (`*`), the one that went off (`@`) and any wrong flags (`x`). The score is one point per open safe square, plus 10 per mine on a win.

The mines come from the seed and the first opening, so the same inputs always replay the same way. The result record holds counts only, never where an unopened mine is. Saves replay at most 1800 inputs.

## Manifest contract (`app.toml`)

- **ID / Version**: `minesweeper` (`0.1.0`) — *Mine Sweep*
- **Program entrypoint**: `kind = "roc-world"`, `source = "program/"`
- **Web interface**: `mode = "adapter"`, `route = "/minesweeper"`, `wasm_bundle = "web/minesweeper-web.wasm"`
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio"]`
- **Surface & mode**: `default_surface = "text"`, `line_mode = true`
- **Purity & permissions**: `purity = "pure"`, `permissions = []` (`game/Game.roc` `wants` returns `{"v":1,"subscribe":[],"requests":[]}`)

## Build and test

From `pkgs/id/apps/minesweeper` inside `nix develop ./pkgs/id`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
