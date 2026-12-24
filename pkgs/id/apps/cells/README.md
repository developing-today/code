# Cells (Conway's Game of Life)

A platform-agnostic Roc Conway's Game of Life cellular automaton on a 5x5 grid with B3/S23 Moore-8 dead-exterior rules.
Starts with a Gen 0 glider `[[1,0],[2,1],[0,2],[1,2],[2,2]]` that translates `(+1, +1)` after 4 generations.

- Pure game logic: `game/Game.roc` (`21` inline `expect` tests; `wants = |_model| "{}"`)
- `roc-world` target: `program/main.roc` (`bash program/build.sh` → `program/cells.wasm`)
- `roc-web-wasm` target: `web/main.roc` (`bash web/build.sh` → `web/cells-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc` (`bash stdio/build.sh` → `stdio/cells-stdio`)
- Additional declared `app.toml` host targets (via line/semantic adapters): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

## Manifest Contract (`app.toml`)

- **App ID / Version**: `cells` (`0.1.0`), genres `indie`, `strategy` (`primary_genre = "indie"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/cells"`, `wasm_bundle = "web/cells-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "screen"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

## Verification

- Pure tests: `roc test game/main.roc`
- Type checks: `roc check program/main.roc`, `roc check web/main.roc`, `roc check stdio/main.roc`
