# Territory

A platform-agnostic Roc 8-player territory capture game on a 16x8 grid (seats `A..H`, 9th+ participants spectate, 4-adjacent expansion, offline cell preservation and rejoin-by-name reclamation).

- Pure game logic: `game/Game.roc`
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc`
- `roc-stdio` line target: `stdio/main.roc`
