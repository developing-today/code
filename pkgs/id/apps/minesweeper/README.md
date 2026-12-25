# Mine Sweep

Open every safe square of a seeded minefield without setting off a mine. Each open square shows how many of its eight neighbours hold mines.

| Level  | Board    | Mines |
| ------ | -------- | ----- |
| Easy   | 9 by 9   | 10    |
| Normal | 16 by 16 | 40    |
| Hard   | 30 by 16 | 99    |

WASD moves the cursor (`>`). X opens the square under it. The mines are laid on the first opening, away from that square and its neighbours, so the first opening always clears a patch. A square with no neighbouring mines (`.`) opens all of its neighbours too. X on an open number whose flags already match it opens the rest of its neighbours (chording); a wrong flag there sets off a mine. F cycles a hidden square through flag (`F`), question mark (`?`) and back. Flags stop X and flooding; question marks do not. V before play picks the level.

The header shows the mine counter (mines minus flags) and the turn count, which stands in for a timer: every open, chord and flag is a turn. A loss shows every mine (`*`), the one that went off (`@`) and any wrong flags (`x`). The score is one point per open safe square, plus 10 per mine on a win.

The mines come from the seed and the first opening, so the same inputs always replay the same way. The result record holds counts only, never where an unopened mine is. Saves replay at most 1800 inputs.

## Platforms and build

`app.toml` declares `id = "minesweeper"` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/minesweeper"`), and `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants` returns `{"v":1,"subscribe":[],"requests":[]}`), and `wasm_bundle = "web/minesweeper-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
# Run the 16 inline `expect` tests in game/Game.roc
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Lane RQ: cursor wraps around every edge; arrows/`hjkl`/`left`/`right`/`up`/`down`, `open`/`dig`, `flag`/`mark` aliases; `reset` keeps the chosen level and `next` deals the next seed at the same level; too-many-flags warning.
