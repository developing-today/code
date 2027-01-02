# Combo Forge

Best-of-3 2D footsies and frame-advantage fighting game written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Control spacing across a 12-tile stage (`0..11`), build super meter (`0..100`), exploit plus-frames (`+1..+4`) to link multi-hit combos, punish minus-frames (`-2`), and mix throws against blocking rivals.

- **Triangle Priority**: `light` interrupts `throw` and slow `heavy` at neutral; `block` stops `light`/`heavy` and punishes `heavy` for `+2` frame advantage; `throw` breaks `block` at range 1; `special` (50 meter, range 3) beats `light`/`throw` for 32 damage.
- **Frame Advantage & Combos**: Positive `frame_adv` locks out rival reversals so your follow-up `light`, `heavy`, or `special` chains into a scaled combo!

## Controls

| Command                     | Effect                                                        |
| --------------------------- | ------------------------------------------------------------- |
| `forward` / `f` / `d`       | Advance 1 tile toward rival                                   |
| `back` / `b` / `a`          | Retreat 1 tile (auto-guarding light pokes)                    |
| `light` / `j`               | Fast jab (range 2, 10 dmg, `+2` on hit, beats throw)          |
| `heavy` / `k`               | Heavy blow (range 2, 22 dmg, `+3` counter-hit, `-2` on block) |
| `throw` / `t`               | Close-range grapple (range 1, 18 dmg, breaks block!)          |
| `block` / `g`               | Guard (reduces strike to 2 chip, `+2` frame punish vs heavy)  |
| `special` / `u`             | EX Special (50 meter, range 3, 32 dmg, armor vs light/throw)  |
| `wait` / `.`                | Hold neutral and gain `+8` meter                              |
| `reset` / `seed <n>`        | Restart match or switch rival seed                            |
| `records` / `help` / `back` | Toggle JSON telemetry, help overlay, or stage view            |

## `app_result` Schema

`records(model)` ([`game/Game.roc`](game/Game.roc) L534–L569) emits a top-level JSON object (`app_id`, `seed`, `rounds_won`, `rounds_lost`, `max_combo`, `score`, `outcome`, `over`, `app_result`) whose nested `app_result` object contains `app_id: "combo-forge"`, `result_kind: "match"`, `players` (`["fighter", "rival"]`), `outcome` (`"won"`/`"lost"`/`"draw"`/`"in_progress"`), `score`, `leaderboard_eligible`, `rounds_won`, `rounds_lost`, `kills`, `deaths`, `assists`, `opponent_elo`, `max_combo`, `counter_hits`, `throws_landed`, `specials_landed`, and `summary`.

## Verification

```sh
roc check pkgs/id/apps/combo-forge/program/main.roc
roc test pkgs/id/apps/combo-forge/game/main.roc
```

### Manifest (`app.toml`) & Wants Protocol Audit

Verified line-by-line on `2027-01-02T01:21:33Z` (`2027-01-01T19:21:33-06:00`, `base_sha` `df5c6d5f54`, producer `Gemini`, seed `Gemini|2027-01-02T01:21:33Z`) against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc) (673 lines, 6 col-0 `expect` checks at `L629-668`, `program` `L42-52`, `stdio_program` `L54-59`, `wants` `L531-532`, `records` `L534-569`, `app_id` `L539,558`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`), build wrappers (`program/build.sh:10`, `web/build.sh:10`, `stdio/build.sh:10`), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (0 code drift):

| Field / Contract     | Manifest (`app.toml`)                                                                                       | Implementation Evidence                                                                                                                              |
| -------------------- | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| App identity         | `id = "combo-forge"`, `version = "0.1.0"`, `primary_genre = "fighting"`                                     | Matches `app_id: "combo-forge"` in [`game/Game.roc`](game/Game.roc) L539, L558                                                                       |
| Program entrypoint   | `[program]` `kind = "roc-world"`, `source = "program/"`                                                     | [`program/main.roc`](program/main.roc) binds `Game.program` (`roc-world/platform.roc`)                                                               |
| Web & Stdio adapters | `[interfaces.web]` `mode = "adapter"`, `route = "/combo-forge"`, `wasm_bundle = "web/combo-forge-web.wasm"` | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (Midway wrapper), [`stdio/main.roc`](stdio/main.roc) (`Game.stdio_program`)           |
| Purity & Wants       | `purity = "pure"`, `permissions = []`, `line_mode = true`, `default_surface = "text"`                       | `wants = \|_st\| "{}"` at [`game/Game.roc`](game/Game.roc) L531–L532 (empty wants per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) |
| Snapshot & Tests     | 8 supported platforms (`roc-world`..`roc-ssh`)                                                              | `snapshot`/`restore` (`CF1:` tape) L571–L600; 6 inline `expect` blocks L629–L673                                                                     |

## Living Roc Host ABI Cross-Reference

Combo Forge targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `08ae1f80aa2c`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
