# Colony

A platform-agnostic Roc colony hauling simulation on a 4x2 board.
Haul ore from `(2,1)` and `(3,1)` one unit at a time to the stockpile at `(0,1)` with event-id deduplication and succession snapshots.

- Pure game logic: `game/Game.roc`
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc`
- `roc-stdio` line target: `stdio/main.roc`
- Declared platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `purity = "pure"`, `permissions = []`)
