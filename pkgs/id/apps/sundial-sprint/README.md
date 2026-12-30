# Sundial Sprint

Stay inside a rotating 3-sector wedge of shade on a 12-sector sundial ring. Hold an unbroken perfect arc until noon (`ticks % 12 == 0`) to score a Full Noon Combo (+150).

- **A / D (CCW / CW)** adjust angular momentum (`CCW`, `HOLD`, `CW`). **S (Hold)** brakes to match a sector.
- **X / Space (Dash)** adds an extra +1 sector step in your direction (1-beat cooldown).
- Stepping into sunlight adds `+1` Heat, resets combo, and breaks `perfect_arc` for the current 12-beat arc (forfeiting the noon full combo bonus). Reaching `Heat 3/3` ends the run (`scorched`).
- Survive 24 beats (two full sundial rotations) to finish. Odd seeds reverse the sun's rotation. Snapshots use versioned `SS1` replay tapes with forgery rejection.

## Platforms and build

`app.toml` registers `id = "sundial-sprint"` for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/sundial-sprint-web.wasm"`.

From this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

`sundial-sprint` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`) targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) declared in `app.toml` (`[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/sundial-sprint"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sundial-sprint-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for native/host execution.
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/sundial-sprint`.
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio(Game.program, ...)` via `id-midway-kit`): Bridges the shared `Game.program` contract to line-mode stdio inspection and CLI play.
- **Accessibility (`[accessibility]`)**: `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "adjustable"`, `colour_dependence = "none"`, `text_alternatives = "full"`.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "impure"`, `permissions = ["time.tick"]`.
- **Runtime `wants` (`game/Game.roc:319-322`)**: Returns `"{}"` when `m.phase != "in_progress"` or idle before the first input (`m.ticks == 0 and m.pending == ""`), and otherwise emits `{"v":1,"subscribe":["time.tick:${tempo(m).to_str()}"],"requests":[]}` (`420` ms initial cadence, tightening to `340` ms from `m.ticks >= 12`), conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Impure manifest declaration, `["time.tick"]` permission, dynamic `time.tick` cadence (`26` inline `expect` declarations in `game/Game.roc`), and Roc platform bindings match `app.toml` with zero runtime ABI drift observed.
