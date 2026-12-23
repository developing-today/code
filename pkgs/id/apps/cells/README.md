# Cells (Conway's Game of Life)

A platform-agnostic Roc Conway's Game of Life cellular automaton on a 5x5 grid with B3/S23 Moore-8 dead-exterior rules.
Starts with a Gen 0 glider `[[1,0],[2,1],[0,2],[1,2],[2,2]]` that translates `(+1, +1)` after 4 generations.

- Pure game logic: `game/Game.roc`
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc`
- `roc-stdio` line target: `stdio/main.roc`
- Additional declared `app.toml` host targets (via line/semantic adapters): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
