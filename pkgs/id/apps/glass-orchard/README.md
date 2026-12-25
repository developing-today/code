# Glass Orchard

Amber (A) and Blue (B) share a five-by-five orchard. Each takes six turns to lay translucent glass over pairs of fruit. The number on each fruit is its value. Only the top color earns those points. The player with the higher total after turn 12 wins. Equal scores draw.

## Play

Move the brackets with **WASD**. The brackets mark the first fruit. Each rack shows the direction and cell number of the second fruit. A dash means the pane would cross the edge.

- **X** takes a pane from the first rack, alternating between right and diagonally down-right.
- **Z** takes a pane from the second rack, alternating between down and diagonally down-left.

The unused rack stays as it was. Covering your own fruit again can change your opponent's options without changing your score. Try **X** on the first turn and **Z** on the second without moving. Blue takes the corner and the fruit below it for three points. Amber keeps the two points to the right.

## Share a match

Share the controls for hotseat play. To claim separate seats in a shared world, press **P** before play as Amber and **P** from another participant as Blue. Only the active seat can steer or place. The host supplies positive, stable participant IDs. A disconnected player needs the same ID to resume. Send `reset` to start over. In paired play, only a seat can reset and only before play or after harvest.

Hosts queuing moves can send one event containing the turn (1 to 12), rack (`x` or `z`) and absolute cell (0 to 24, left to right from the top row). For example, `1x0` followed by `2z0` plays the opening above. Numbered moves ignore cursor drift and reject stale or future turns, including a retry after control returns to the same seat. Use plain keys for live input only. Clear queued moves between matches because turn numbers restart.

A version 1 checkpoint holds both seat IDs, the cursor and up to twelve placements. Replay rebuilds the racks, visible layers and totals. On a fresh board, play `xzdxzsxzdxzsxzdxz` one key at a time for a Blue win, 18 to 2.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `glass-orchard` (`id = "glass-orchard"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, web adapter route `/glass-orchard`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/glass-orchard-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["players"]`
- **Host capability subscription (`wants`) & tests:** `game/Game.roc` unconditionally emits `{"v":1,"subscribe":["players"],"requests":[]}` and defines 18 `expect` checks.

Build each target from `pkgs/id` using `bash apps/glass-orchard/program/build.sh`, `bash apps/glass-orchard/web/build.sh`, and `bash apps/glass-orchard/stdio/build.sh`.
