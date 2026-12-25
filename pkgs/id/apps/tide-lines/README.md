# Tide Lines

Two players race to align four buoys on a 5 by 5 sea. Every placement can move your opponent's pieces.

Use **WASD** to move the shared cursor. **X** places your buoy on an empty square and shifts the entire row one cell in the arrow direction. The end wraps around. After both players move, all arrows reverse. **Z** spends your one anchor to place without shifting the row. An anchor prevents drift only for this move.

Four or more in an unbroken row, column or diagonal after the tide wins. Lines do not wrap. If the shift gives only the opposing colour a line, they win. Two simultaneous lines by different colours or a full board with no winner give a draw.

## Play together

- Share one device by default. The display names the side to move.
- In a shared ID world, press **P** before any placement to reserve X. A second participant presses **P** for O. The host must provide distinct, stable positive participant IDs. Only the current seat can move or place. A third participant can watch.
- Send `reset` to start over. In paired mode only a seat can reset and only before the first move or after the result. A participant who disconnects during a paired game must return with the same ID to continue.

The world stores both seat IDs, the cursor and at most 25 placement codes. Restoring a checkpoint replays the legal placements. Each host sends one lower-case command per event. The hotseat sequence `xsxwddxsxwxsxwddx` wins for X across the top row.

## Platforms and manifest

Declared in `app.toml` (`id = "tide-lines"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/tide-lines`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/tide-lines-web.wasm"`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["players"]`
- **Host capability subscription (`wants`) & tests:** `game/Game.roc` unconditionally emits `{"v":1,"subscribe":["players"],"requests":[]}` and defines 15 inline `expect` checks.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tide-lines/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tide-lines/stdio/build.sh
```
