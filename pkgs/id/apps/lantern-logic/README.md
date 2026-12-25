# Lantern Logic

Some squares of the grid hide a lantern switch. Light a lantern on every switch and nowhere else.

- The number beside each row and under each column says how many switches it holds.
- No two switches touch, not even corner to corner.
- Windows, shown in brackets, never hold a switch. Each shows how many of its eight neighbours do.

W, A, S and D move the cursor. X lights or clears a lantern, and Z puts or clears a dot to note that a square is dark. A row, a column or a window with too many lanterns is marked with `!`, and two touching lanterns are called out at once.

V before play picks the level. The Tutorial is one fixed 5 by 5 grid with four switches and two windows, and it has exactly one solution. Normal is 6 by 6 with six switches, and Hard is 7 by 7 with seven. Those two are dealt from the seed: the switches go down first, then windows open one at a time on random dark squares until a solver finds exactly one solution.

A solve scores 500, plus 25 for every lantern press under twice the switch count. Saves hold the seed, the level and every input, at most 900, and restore replays them.

## Manifest and platforms

`app.toml` declares `id = "lantern-logic"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/lantern-logic`.

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and input:** `default_surface = "text"`, `line_mode = true`
- **Web bundle:** `web/lantern-logic-web.wasm`
- **Purity and permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc:317` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`)

## Build and test

From the repository root (inside `nix develop ./pkgs/id` on a Fleet runner):

```sh
roc test pkgs/id/apps/lantern-logic/game/main.roc
bash pkgs/id/apps/lantern-logic/program/build.sh
bash pkgs/id/apps/lantern-logic/web/build.sh
bash pkgs/id/apps/lantern-logic/stdio/build.sh
```

All three `build.sh` scripts delegate to `pkgs/id/scripts/build-midway.sh`. `game/Game.roc` contains 28 `expect` checks.

`hint` jumps the cursor to the first switch still dark (100 points each), `undo` replays the tape minus its last input (and reopens a won game), and `next` after a solve deals the following seed at the same level. Arrows/words/buttons (`[lantern] [dot] [hint] [undo] [next] [reset]`) canonicalise to the tape keys. The header shows a live score (50 per lantern standing) and a grade on the solve.
