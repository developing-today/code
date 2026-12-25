# Territory

A platform-agnostic Roc 8-player territory capture game on a 16x8 grid (seats `A..H`, 9th+ participants spectate, 4-adjacent expansion, offline cell preservation and rejoin-by-name reclamation).

- Game logic: `game/Game.roc` (`16` inline `expect` tests; `wants` subscribes to `["players"]`)
- `roc-world` target: `program/main.roc` (`bash program/build.sh` → `program/territory.wasm`)
- `roc-web-wasm` target: `web/main.roc` (`bash web/build.sh` → `web/territory-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc` (`bash stdio/build.sh` → `stdio/territory-stdio`)
- Declared platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `line_mode = true`, `purity = "impure"`, `permissions = ["players"]`)

## Manifest Contract (`app.toml`)

- **App ID / Version**: `territory` (`0.1.0`), genres `board`, `strategy` (`primary_genre = "board"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/territory"`, `wasm_bundle = "web/territory-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "screen"`, `line_mode = true`
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["players"]`

## Verification

- Pure tests: `roc test game/main.roc`
- Type checks: `roc check program/main.roc`, `roc check web/main.roc`, `roc check stdio/main.roc`
