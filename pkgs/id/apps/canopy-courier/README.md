# Canopy Courier

Swing across three seed pods on fixed-length vines and release at the forward apex to reach the optional high depot (`D`, +200 bonus, Grade S) before landing at the main delivery station (`H`).

- **W / S (Pump / Brake)** adjust vine swing energy (`1..3`). Reaching energy `3` lets the pendulum reach the forward apex (`angle == 6`).
- **X / Space (Release / Grab)** detaches from the current vine or grabs the next seed pod when within range.
- **A / D (Left / Right)** micro-lean while airborne to line up a grab or landing.
- Releasing at the forward apex (`angle == 6`, `energy == 3`) launches on a high trajectory that reaches the optional high depot (`depot_reached == true`). Releasing early or off-apex follows a lower arc that misses the depot or drops to the canopy floor (`fell`).
- Odd seeds shift the high depot position. Snapshots use versioned `CCV1` replay tapes with forgery rejection.

## Platforms and build

`app.toml` registers `id = "canopy-courier"` for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/canopy-courier-web.wasm"`.

From this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

`canopy-courier` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "physics"]`) targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) declared in `app.toml` (`[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/canopy-courier"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/canopy-courier-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for native/host execution.
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/canopy-courier`.
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio(Game.program, ...)` via `id-midway-kit`): Bridges the shared `Game.program` contract to line-mode stdio inspection and CLI play.
- **Accessibility (`[accessibility]`)**: `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "adjustable"`, `colour_dependence = "none"`, `text_alternatives = "full"`.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "impure"`, `permissions = ["time.tick"]`.
- **Runtime `wants` (`game/Game.roc:450-453`)**: Returns `"{}"` when `m.phase != "in_progress"` or idle before the first input (`m.ticks == 0 and m.pending == ""`), and otherwise emits `{"v":1,"subscribe":["time.tick:${tempo(m).to_str()}"],"requests":[]}` (`410` ms initial cadence, tightening to `340` ms from `m.pod >= 2`), conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Impure manifest declaration, `["time.tick"]` permission, dynamic `time.tick` cadence (`26` inline `expect` declarations in `game/Game.roc`), and Roc platform bindings match `app.toml` with zero runtime ABI drift observed.
