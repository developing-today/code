# Lunar Lander (`lunar-lander`)

Pure fixed-point Q16.16 thrust-and-gravity descent game built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#25997`).

## Features

- **Q16.16 Physics (`id-sim-sdk`):** 60 Hz fixed-timestep gravity, seed-derived horizontal wind gusts, fuel consumption, and checked `Kinematics.step` integration.
- **Rotation & Directional Thrust:** Tilt the craft across `-2..+2` angles (`a`/`left`, `d`/`right`, `s`/`level`) to split main engine thrust between lateral and vertical components.
- **Authored Terrain & Scored Pads (3 Stages):** Each sector features a deterministic heightfield with a wide `1x` pad and a narrow `2x`/`3x` bonus pad. Soft landings score by descent rate, remaining fuel, and pad multiplier.
- **Persistence & Replay:** Host-tick `wants` subscribes `time.tick:100`; thrust/tilt buttons fly six physics ticks per press, `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` → `"pinned_permanent"` on landing or Stage `>= 2`), and FNV-1a checksum-verified `LL2|...` snapshot/restore envelopes failing closed to `init(0)`.

## Controls

- `thrust` / `w`: Engage main engine.
- `coast` / `o`: Cut main engine.
- `a` / `left`: Tilt craft left (thrust shifts left).
- `d` / `right`: Tilt craft right (thrust shifts right).
- `s` / `level`: Level craft upright (`angle = 0`).
- `tick` / `step <n>`: Advance simulation by 1 or `n` fixed ticks.
- `next` / `x`: Advance to next stage after a soft landing.
- `reset`: Restart current seed from Stage 1.

## Hosts and checks

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest metadata

`app.toml` (`id = "lunar-lander"`, `name = "Lunar Lander"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "simulation"]`, `[program]` `kind = "roc-world"` with `source = "program/"`, `[interfaces.web]` `mode = "adapter"` at route `/lunar-lander`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/lunar-lander-web.wasm"`. `game/Game.roc` subscribes to `time.tick:100` while `model.outcome == "flying"` and includes 20 inline `expect` tests.

Buttons: [< Tilt] [^ Thrust] [v Coast] [> Tilt] [Level] [Next] [Reset]. Text input stays available (tick/step/next/reset); ~ pops out the terminal.

## Host ABI & Platform Contracts

- **Specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Entrypoints:**
  - `program/main.roc` binds `Game.program` against `../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `Game.program` against `../../examples/roc-web-wasm/platform.roc`.
  - `stdio/main.roc` wraps `Game.program` with `Inspect.stdio_full(Game.program, "lunar-lander")` from `../../packages/id-midway-kit/package.roc` against `../../examples/roc-stdio/platform.roc`.
- **Capability Wants:** `game/Game.roc` (lines 411–412) emits `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` while `model.outcome == "flying"`, and `"{}"` otherwise, matching `permissions = ["time.tick"]` in `app.toml`.
- **Build Scripts:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` accept no arguments (exiting with status `2` on unexpected arguments) and delegate to `../../scripts/build-midway.sh`.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)
