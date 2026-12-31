# Apex Chrono

Multi-lap technical racing time-trial written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Complete **3 laps** of a 12-sector technical circuit (120 track units per lap) as fast as possible:
- **Steering & Racing Line**: Hold the ideal apex lane (`*`) through curves to shave `-40ms` and charge `+18` Drift Boost.
- **Drift Control**: Use `drift` through tight curves to stay planted without gravel scrub and gain `+24` Boost charge.
- **Boost Surge**: Spend `40` Boost with `boost` for an immediate `+3` speed surge.
- **Checkpoints & Splits**: Checkpoints trigger at sectors 4, 8, and 12 (start/finish), recording each lap split into `splits_ms` and updating `best_lap_ms`.

## Controls

| Command | Effect |
| --- | --- |
| `gas` / `w` / `up` | Accelerate (`+1` speed, max 6) and advance 1 tick |
| `brake` / `s` / `down` | Brake (`-2` speed, min 1) for tight corners |
| `left` / `a` | Steer 1 lane left and advance 1 tick |
| `right` / `d` | Steer 1 lane right and advance 1 tick |
| `drift` / `e` | Controlled corner drift (negates curve push, `+24` boost) |
| `boost` / `b` / `space` | Spend 40 boost for a `+3` speed burst |
| `wait` / `.` | Coast at current speed for 1 tick |
| `retire` | End run early (`outcome: "retired"`) |
| `reset` / `seed <n>` | Restart run or switch deterministic circuit seed |
| `records` / `help` / `back` | Toggle JSON telemetry, help overlay, or track view |

## `app_result` Schema

`records(model)` emits canonical `app_result` with `app_id: "apex-chrono"`, `result_kind: "time_trial"`, `outcome`, `score`, `leaderboard_eligible`, `laps`, `laps_total`, `best_lap_ms`, `total_time_ms`, and `splits_ms` (array of lap split times in ms).

## Verification

```sh
roc check pkgs/id/apps/apex-chrono/program/main.roc
roc test pkgs/id/apps/apex-chrono/game/main.roc
```

## Living Roc Host ABI Cross-Reference

Apex Chrono targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `b53c15e31db4`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
