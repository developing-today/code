# Sundial Sprint

Stay inside a rotating 3-sector wedge of shade on a 12-sector sundial ring. Hold an unbroken perfect arc until noon (`ticks % 12 == 0`) to score a Full Noon Combo (+150).

- **A / D (CCW / CW)** adjust angular momentum (`CCW`, `HOLD`, `CW`). **S (Hold)** brakes to match a sector.
- **X / Space (Dash)** adds an extra +1 sector step in your direction (1-beat cooldown).
- Stepping into sunlight adds `+1` Heat, resets combo, and breaks `perfect_arc` for the current 12-beat arc (forfeiting the noon full combo bonus). Reaching `Heat 3/3` ends the run (`scorched`).
- Survive 24 beats (two full sundial rotations) to finish. Odd seeds reverse the sun's rotation. Snapshots use versioned `SS1` replay tapes with forgery rejection.

## Platforms and build

[`app.toml`](app.toml) registers `id = "sundial-sprint"` for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/sundial-sprint-web.wasm"`.

From this app's directory:

```sh
roc test game/main.roc
python3 -I ../../scripts/roc_app_census.py --check --app sundial-sprint
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

`sundial-sprint` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`) targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) declared in `app.toml` (`[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/sundial-sprint"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sundial-sprint-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program` at `game/Game.roc:30-40`): Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`) in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`, `web_abi_version() -> 1`) in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) for browser adapter delivery at `/sundial-sprint`.
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)): Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Accessibility (`[accessibility]`, `app.toml:25-29`)**: `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "adjustable"`, `colour_dependence = "none"`, `text_alternatives = "full"`.

### Capabilities & Wants Contract

- **Manifest declaration ([`app.toml`](app.toml), `app.toml:22-23`)**: `purity = "impure"`, `permissions = ["time.tick"]`.
- **Runtime `wants` (`game/Game.roc:319-322`)**: Returns `"{}"` when `m.phase != "in_progress"` or idle before the first input (`m.ticks == 0 and m.pending == ""`), and otherwise emits `{"v":1,"subscribe":["time.tick:${tempo(m).to_str()}"],"requests":[]}` (`420` ms initial cadence, tightening to `340` ms from `m.ticks >= 12`), conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Audit status**: Impure manifest declaration, `["time.tick"]` permission, dynamic `time.tick` cadence (`26` inline `expect` declarations in `game/Game.roc`), and Roc platform bindings match [`app.toml`](app.toml) with zero runtime ABI drift observed.

## Scheduled CI coverage

- [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
