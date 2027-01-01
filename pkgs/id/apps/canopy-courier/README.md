# Canopy Courier

Swing across three seed pods on fixed-length vines and release at the forward apex to reach the optional high depot (`D`, +200 bonus, Grade S) before landing at the main delivery station (`H`).

- **W / S (Pump / Brake)** adjust vine swing energy (`1..3`). Reaching energy `3` lets the pendulum reach the forward apex (`angle == 6`).
- **X / Space (Release / Grab)** detaches from the current vine or grabs the next seed pod when within range.
- **A / D (Left / Right)** micro-lean while airborne to line up a grab or landing.
- Releasing at the forward apex (`angle == 6`, `energy == 3`) launches on a high trajectory that reaches the optional high depot (`depot_reached == true`). Releasing early or off-apex follows a lower arc that misses the depot or drops to the canopy floor (`fell`).
- Odd seeds shift the high depot position. Snapshots use versioned `CCV1` replay tapes with forgery rejection.

## Platforms and build

`app.toml` registers `id = "canopy-courier"` for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/canopy-courier-web.wasm"`.

From the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/canopy-courier/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/canopy-courier/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/canopy-courier/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/canopy-courier/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/canopy-courier/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/canopy-courier/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/canopy-courier/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/canopy-courier/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/canopy-courier/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app canopy-courier
```

## Host ABI & Platform Contracts

`canopy-courier` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "physics"]`) targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) declared in `app.toml` (`[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/canopy-courier"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/canopy-courier-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Binds [`examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) (`program/build.sh` delegates to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh)).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Binds [`examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/canopy-courier` (`web/build.sh` delegates to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh)).
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio(Game.program)` via [`packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)): Bridges the shared `Game.program` contract to line-mode stdio inspection and CLI play against [`examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md); `stdio/build.sh` delegates to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh)).
- **Accessibility (`[accessibility]`)**: `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "adjustable"`, `colour_dependence = "none"`, `text_alternatives = "full"`.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "impure"`, `permissions = ["time.tick"]`.
- **Runtime `wants` (`game/Game.roc:450-453`)**: Returns `"{}"` when `m.phase != "in_progress"` or idle before the first input (`m.ticks == 0 and m.pending == ""`), and otherwise emits `{"v":1,"subscribe":["time.tick:${tempo(m).to_str()}"],"requests":[]}` (`410` ms initial cadence, tightening to `340` ms from `m.pod >= 2`), conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Audit status**: Impure manifest declaration, `["time.tick"]` permission, dynamic `time.tick` cadence (`26` inline `expect` declarations in `game/Game.roc`), and Roc platform bindings match `app.toml` with zero runtime ABI drift observed.

## Fleet Schedule & CI Governance

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "canopy-courier"`, `name = "Canopy Courier"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "physics"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/canopy-courier"`.
- **Platforms, purity & accessibility:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/canopy-courier-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`, and `[accessibility]` (`input_modalities = ["keypad", "pointer"]`, `timing_pressure = "adjustable"`, `colour_dependence = "none"`, `text_alternatives = "full"`).
- **Source anchors:** `Game.program` (`game/Game.roc:32-42`), `layout` (`389-390`), `records` (`392-393`), `wants` emitting `time.tick` (`450-453`), `snapshot` (`456-457`), `restore` (`462-463`), and `26` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app canopy-courier` alongside the `roc check` and `roc test` commands above.

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), platform entrypoints, and `build-midway.sh` wrappers:

| Manifest Field                              | Declared Value                                                                                                                           | Source / Build Verification                                                                                                                    | Status  |
| :------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------- | :------ |
| `[app].id` / `name` / `version`             | `"canopy-courier"` / `"Canopy Courier"` / `"0.1.0"`                                                                                      | Matches `"app_id":"canopy-courier"` in `records` (`game/Game.roc:535`) and README title                                                        | Aligned |
| `[app].primary_genre` / `genres`            | `"arcade"` / `["arcade", "physics"]`                                                                                                     | Matches vine-swing physics arcade loop in `game/Game.roc`                                                                                      | Aligned |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                                                                                             | `program/main.roc:2,10` binds `roc-world` platform to `Game.program` (`game/Game.roc:42`)                                                      | Aligned |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/canopy-courier"`                                                                                          | Matches web adapter mount and `web/main.roc:2,10` (`Game.program`)                                                                             | Aligned |
| `[platforms].supported`                     | `["roc-world", "roc-web-wasm", "roc-stdio"]`                                                                                             | `program/`, `web/`, and `stdio/` (`stdio/main.roc:12` wraps `Inspect.stdio(Game.program)`) all present via `build-midway.sh`                   | Aligned |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                                                                                                        | Text view with line/key command input                                                                                                          | Aligned |
| `[platforms].wasm_bundle`                   | `"web/canopy-courier-web.wasm"`                                                                                                          | Built by `web/build.sh` delegating to `pkgs/id/scripts/build-midway.sh`                                                                        | Aligned |
| `[platforms].purity` / `permissions`        | `"impure"` / `["time.tick"]`                                                                                                             | Matches `wants` (`game/Game.roc:450-453`) subscribing to `time.tick:<ms>` while active (`WANTS_PROTOCOL.md:46,267`); 26 inline `expect` checks | Aligned |
| `[accessibility]`                           | `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "adjustable"`, `colour_dependence = "none"`, `text_alternatives = "full"` | Matches text-first controls and non-colour-dependent ASCII indicators                                                                          | Aligned |
