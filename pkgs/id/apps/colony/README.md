# Colony

A platform-agnostic Roc colony hauling simulation on a 4x2 board.
Haul ore from `(2,1)` and `(3,1)` one unit at a time to the stockpile at `(0,1)` with event-id deduplication and succession snapshots.

- Pure game logic: `game/Game.roc` (`18` inline `expect` tests; `wants = |_model| "{}"`)
- `roc-world` target: `program/main.roc` (`bash program/build.sh` → `program/colony.wasm`)
- `roc-web-wasm` target: `web/main.roc` (`bash web/build.sh` → `web/colony-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc` (`bash stdio/build.sh` → `stdio/colony-stdio`)
- Declared platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []`)

## Manifest Contract (`app.toml`)

- **App ID / Version**: `colony` (`0.1.0`), genres `simulation`, `sandbox` (`primary_genre = "simulation"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/colony"`, `wasm_bundle = "web/colony-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "screen"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

## Verification

- Pure tests: `roc test game/main.roc`
- Type checks: `roc check program/main.roc`, `roc check web/main.roc`, `roc check stdio/main.roc`
