# Beat Cascade

Four-lane falling-note rhythm arcade game written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Notes cascade down four lanes (`D`, `F`, `J`, `K`) across an 8-row highway toward the judgment bar (`===`). Strike single notes or two-note chords right on the line to build combo multipliers (`1x`..`4x`), keep your Groove Meter above 0, and earn an `S`/`A`/`B`/`C`/`D`/`F` grade.

- **Judgment Windows**: Row 7 = `PERFECT` (+300x, 100%), Row 6 = `GREAT` (+200x, 75%), Row 5 = `GOOD` (+100x, 40%), empty or missed past Row 7 = `MISS`.
- **Difficulty Modes**: `mode easy`, `mode normal`, `mode hard` (controls note density and chord frequency).

## Controls

| Command                            | Effect                                               |
| ---------------------------------- | ---------------------------------------------------- |
| `d`/`1`, `f`/`2`, `j`/`3`, `k`/`4` | Strike single lane and advance 1 beat                |
| `df`, `fj`, `jk`, `dk`, `dj`, `fk` | Strike a two-lane chord and advance 1 beat           |
| `step` / `wait` / `.`              | Advance 1 beat without striking (use on empty beats) |
| `mode <easy\|normal\|hard>`        | Switch difficulty chart and restart                  |
| `reset` / `seed <n>`               | Restart current chart or pick new seed               |
| `records` / `help` / `back`        | Toggle JSON telemetry, help overlay, or highway view |

## `app_result` Schema

`records(model)` ([`game/Game.roc`](game/Game.roc) L528–L564) emits a top-level JSON object (`app_id`, `seed`, `beat`, `score`, `max_combo`, `accuracy_bps`, `grade`, `outcome`, `over`, `app_result`) whose nested `app_result` object contains `app_id: "beat-cascade"`, `result_kind: "score"`, `players` (`["player"]`), `outcome` (`"cleared"`/`"failed"`/`"in_progress"`), `score`, `leaderboard_eligible`, `perfects`, `greats`, `goods`, `misses`, `max_combo`, `accuracy_bps`, `grade`, `difficulty`, and `summary`.

## Verification

```sh
roc check pkgs/id/apps/beat-cascade/program/main.roc
roc test pkgs/id/apps/beat-cascade/game/main.roc
```

### Manifest (`app.toml`) & Wants Protocol Audit

Verified line-by-line at `08ae1f80aa2c` against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (0 code drift):

| Field / Contract     | Manifest (`app.toml`)                                                                                         | Implementation Evidence                                                                                                                              |
| -------------------- | ------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| App identity         | `id = "beat-cascade"`, `version = "0.1.0"`, `primary_genre = "rhythm"`                                        | Matches `app_id: "beat-cascade"` in [`game/Game.roc`](game/Game.roc) L535, L552                                                                      |
| Program entrypoint   | `[program]` `kind = "roc-world"`, `source = "program/"`                                                       | [`program/main.roc`](program/main.roc) binds `Game.program` (`roc-world/platform.roc`)                                                               |
| Web & Stdio adapters | `[interfaces.web]` `mode = "adapter"`, `route = "/beat-cascade"`, `wasm_bundle = "web/beat-cascade-web.wasm"` | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (Midway wrapper), [`stdio/main.roc`](stdio/main.roc) (`Game.stdio_program`)           |
| Purity & Wants       | `purity = "pure"`, `permissions = []`, `line_mode = true`, `default_surface = "text"`                         | `wants = \|_st\| "{}"` at [`game/Game.roc`](game/Game.roc) L525–L526 (empty wants per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) |
| Snapshot & Tests     | 8 supported platforms (`roc-world`..`roc-ssh`)                                                                | `snapshot`/`restore` (`BC1:` tape) L566–L595; 5 inline `expect` blocks L624–L661                                                                     |

## Living Roc Host ABI Cross-Reference

Beat Cascade targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `25334fc817e1`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).

## Manifest (`app.toml`) Audit

Line-by-line parity check of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (661 lines, 5 col-0 `expect` checks at `L624-656`, `program` `L34-44`, `stdio_program` `L46-51`, `wants` `L525-526`, `records` `L528-564`, `app_id` `L535,552`), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and build wrappers (`program/build.sh:10`, `web/build.sh:10`, `stdio/build.sh:10`) on `2027-01-02T11:02:32Z` (`2027-01-02T05:02:32-06:00`, `origin/main` `3dba1da61b`, producer `Gemini` [runtime exposes only generic name `Gemini`], seed `Gemini|2027-01-02T11:02:32Z`; 0 code drift; `compiled_by_producer: false`):

| Manifest Key                                | Declared Value (`app.toml`)                     | Verified Source / Contract                                                                                          | Status |
| ------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id` / `name` / `version`             | `"beat-cascade"` / `"Beat Cascade"` / `"0.1.0"` | `app.toml:2-4`, `game/Game.roc:535,552` (`"app_id": "beat-cascade"` in `records`)                                   | Match  |
| `[app].primary_genre` / `genres`            | `"rhythm"` / `["rhythm", "arcade", "music"]`    | `app.toml:6-7`                                                                                                      | Match  |
| `[app].topics` / `tags`                     | `["arcade", "music"]` / 7 tags                  | `app.toml:8-9`                                                                                                      | Match  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                    | `app.toml:12-13`, `program/main.roc:10` binds `Game.program` (`game/Game.roc:44`), `program/build.sh:10`            | Match  |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/beat-cascade"`                 | `app.toml:16-17`, `web/main.roc:10` (`Game.program`)                                                                | Match  |
| `[platforms].supported`                     | 8 targets (`roc-world` .. `roc-ssh`)            | `app.toml:20`, `program/main.roc`, `web/main.roc`, `stdio/main.roc:10` (`Game.stdio_program` at `game/Game.roc:51`) | Match  |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                               | `app.toml:21-22`, `stdio/build.sh:10`                                                                               | Match  |
| `[platforms].wasm_bundle`                   | `"web/beat-cascade-web.wasm"`                   | `app.toml:23`, `web/build.sh:10` (`pkgs/id/scripts/build-midway.sh`)                                                | Match  |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                 | `app.toml:24-25`, `wants = \|_st\| "{}"` (`game/Game.roc:525-526`)                                                  | Match  |

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
