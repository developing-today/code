# Apex Chrono

Multi-lap technical racing time-trial written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Complete **3 laps** of a 12-sector technical circuit (120 track units per lap) as fast as possible:

- **Steering & Racing Line**: Hold the ideal apex lane (`*`) through curves to shave `-40ms` and charge `+18` Drift Boost.
- **Drift Control**: Use `drift` through tight curves to stay planted without gravel scrub and gain `+24` Boost charge.
- **Boost Surge**: Spend `40` Boost with `boost` for an immediate `+3` speed surge.
- **Checkpoints & Splits**: Checkpoints trigger at sectors 4, 8, and 12 (start/finish), recording each lap split into `splits_ms` and updating `best_lap_ms`.

## Controls

| Command                     | Effect                                                    |
| --------------------------- | --------------------------------------------------------- |
| `gas` / `w` / `up`          | Accelerate (`+1` speed, max 6) and advance 1 tick         |
| `brake` / `s` / `down`      | Brake (`-2` speed, min 1) for tight corners               |
| `left` / `a`                | Steer 1 lane left and advance 1 tick                      |
| `right` / `d`               | Steer 1 lane right and advance 1 tick                     |
| `drift` / `e`               | Controlled corner drift (negates curve push, `+24` boost) |
| `boost` / `b` / `space`     | Spend 40 boost for a `+3` speed burst                     |
| `wait` / `.`                | Coast at current speed for 1 tick                         |
| `retire`                    | End run early (`outcome: "retired"`)                      |
| `reset` / `seed <n>`        | Restart run or switch deterministic circuit seed          |
| `records` / `help` / `back` | Toggle JSON telemetry, help overlay, or track view        |

## `app_result` Schema

`records(model)` ([`game/Game.roc`](game/Game.roc) L466–L503) emits a top-level JSON object (`app_id`, `seed`, `laps`, `best_lap_ms`, `total_time_ms`, `splits_ms`, `ticks`, `score`, `outcome`, `over`, `app_result`) whose nested `app_result` object contains `app_id: "apex-chrono"`, `result_kind: "time_trial"`, `players` (`["driver"]`), `outcome`, `score`, `leaderboard_eligible`, `laps`, `laps_total`, `best_lap_ms`, `total_time_ms`, `splits_ms` (array of lap split times in ms), `checkpoints`, `apex_hits`, `off_track_hits`, `boosts_used`, and `summary`.

## Verification

```sh
roc check pkgs/id/apps/apex-chrono/program/main.roc
roc test pkgs/id/apps/apex-chrono/game/main.roc
```

### Manifest (`app.toml`) & Wants Protocol Audit

Verified line-by-line at `45e7768a214b` against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (0 code drift):

| Field / Contract     | Manifest (`app.toml`)                                                                                                     | Implementation Evidence                                                                                                                              |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| App identity         | `id = "apex-chrono"`, `version = "0.1.0"`, `primary_genre = "racing"`                                                     | Matches `app_id: "apex-chrono"` in [`game/Game.roc`](game/Game.roc) L472, L490                                                                       |
| Program entrypoint   | `[program]` `kind = "roc-world"`, `source = "program/"`                                                                   | [`program/main.roc`](program/main.roc) binds `Game.program` (`roc-world/platform.roc`)                                                               |
| Web & Stdio adapters | `[interfaces.web]` `mode = "adapter"`, `route = "/apex-chrono"`; `[platforms]` `wasm_bundle = "web/apex-chrono-web.wasm"` | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (Midway wrapper), [`stdio/main.roc`](stdio/main.roc) (`Game.stdio_program`)           |
| Purity & Wants       | `purity = "pure"`, `permissions = []`, `line_mode = true`, `default_surface = "text"`                                     | `wants = \|_st\| "{}"` at [`game/Game.roc`](game/Game.roc) L463–L464 (empty wants per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) |
| Snapshot & Tests     | 8 supported platforms (`roc-world`..`roc-ssh`)                                                                            | `snapshot`/`restore` (`AC1:` tape) L505–L534; 7 inline `expect` blocks L550–L597                                                                     |

## Living Roc Host ABI Cross-Reference

Apex Chrono targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `45e7768a214b`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
