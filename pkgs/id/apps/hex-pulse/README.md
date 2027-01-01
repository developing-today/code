# Hex Pulse

A Super Hexagon-inspired 6-lane radial rhythm-dodge survival game written in pure Roc, wrapping [`pkgs/id/packages/id-replay-overlay/`](../../packages/id-replay-overlay/package.roc) (`Overlay`) for frame-accurate multi-attempt ghost timelines and failure marker export.

## Multi-Host Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero ANSI escape bytes (`0x1B`) are emitted by any view or `layout`, and all interactive views stay within 78 columns.

## Gameplay & Mechanics

- **6-Lane Radial Arena (`L0`–`L5`)**: You orbit a central hexagonal core at ring `1` (`R1`) while incoming 6-bit hexagonal wall patterns converge inward from ring `10` (`R10`). Both a radial hexagon map (`HEX CORE`) and a 6-lane radar (`L0..L5` across `R1..R10`) render side by side on every view.
- **Converging Wall Patterns (5 Types)**:
  - `c_wall` (Single-Gap C-Wall): 5 blocked lanes, 1 open gap (`open_lane_count == 1`).
  - `barricade` (Double-Barricade): paired opposite-gap barricades and alternating 3-lane triads (`0b010101` / `0b101010`).
  - `spiral` (Alternating Spiral): 3–4 sequential C-wall waves whose open gap shifts by `+1` or `-1` lane per wave in the current `spin_dir`.
  - `reverse` (Spin-Reversal): reverses arena `spin_dir` (`CW` ↔ `CCW`) and rotates incoming wall masks on even beat ticks.
  - `pulse_beat` (Pulse-Beat): double-speed (`speed = 2`) C-wall paired with a trailing barricade.
- **6 Escalating Difficulty Tiers**:
  - Tier 1 `Point` (ticks `0–9`)
  - Tier 2 `Line` (ticks `10–19`, unlocks `spiral`)
  - Tier 3 `Triangle` (ticks `20–31`, unlocks `reverse` spin-reversals, tighter spawn cadence)
  - Tier 4 `Square` (ticks `32–45`, unlocks `pulse_beat`)
  - Tier 5 `Pentagon` (ticks `46–59`, 4-wave spirals + full pattern mix)
  - Tier 6 `Hexagon` (ticks `60+`, `hexagon_mastery` survival tier up to `max_ticks = 512`)
- **Beat-Sync Near-Miss Graze Bonuses**: Clearing a wall through a narrow 1-lane gap (both adjacent lanes blocked) or rotating into a gap adjacent to a blocked lane triggers a **Graze**, incrementing `graze_streak` and awarding `(15 + streak * 5) * beat_mult` bonus points plus pulse energy (`+15`, or `+25` with `2x` score multiplier on downbeat `beat_phase == 0`).
- **Shield / Focus Pulse (`pulse` / `p`)**: Costs `50` pulse energy (max `100`, starts at `50`). Immediately shatters all walls at `ring <= 2` (`+15` pts each) and grants `3` ticks of **Shield** (absorbs 1 fatal impact and awards `+20` recovery points) plus **Focus** (slows `speed = 2` walls to `speed = 1`).
- **Persistent Bests & Multi-Attempt Ghost Overlay**: `best_ticks`, `best_score`, `best_tier`, `best_graze_streak`, bounded `history` (up to 16 runs), and `id.replay-overlay/v1` multi-attempt `timeline` persist across `reset` and `seed <n>`. Live views sample the prior ghost at the exact current tick (`G` on radar and core).

## Controls

Every view ends with a state-aware `Buttons:` row whose labels match the exact parser commands:

| Command                                    | Effect                                                                  |
| ------------------------------------------ | ----------------------------------------------------------------------- |
| `left` / `l` / `a` / `ccw`                 | Rotate counter-clockwise (`-1` lane, wraps `0 -> 5`) + advance 1 tick   |
| `right` / `r` / `d` / `cw`                 | Rotate clockwise (`+1` lane, wraps `5 -> 0`) + advance 1 tick           |
| `left2` / `l2` / `q`                       | Double-lane counter-clockwise rotate (`-2` lanes) + advance 1 tick      |
| `right2` / `r2` / `e`                      | Double-lane clockwise rotate (`+2` lanes) + advance 1 tick              |
| `flip` / `f` / `180`                       | Cross-core opposite lane jump (`+3` lanes) + advance 1 tick             |
| `hold` / `h` / `s` / `wait` / `tick` / `.` | Hold current lane + advance 1 tick                                      |
| `pulse` / `p` / `shield` / `focus`         | Activate Shield/Focus Pulse (costs 50 energy, shatters `R<=2`, 3t buff) |
| `ghost` / `trace` / `replay`               | Toggle multi-attempt `id-replay-overlay` ghost trace & failure markers  |
| `history` / `runs`                         | Toggle completed run history                                            |
| `reset` / `retry` / `restart`              | Archive current run and retry same seed (preserves bests & timeline)    |
| `seed <n>`                                 | Archive current run and switch to `n mod 1_000_000` (preserves bests)   |
| `records`                                  | Toggle raw JSON export (`app_result` + `id.replay-overlay/v1`)          |
| `help` / `?` / `menu`                      | Toggle controls reference                                               |
| `back` / `board` / `close` / `look`        | Return to the radial arena                                              |

## Export & Save Schemas

### `records` JSON

Emits a single compact JSON object containing:

- `app_id`: `"hex-pulse"`
- `seed`, `attempt`, `ticks`, `score`, `tier`, `tier_name`, `lane`, `spin_dir`, `beat_phase`, `grazes`, `graze_streak`, `best_graze_streak`, `pulse_energy`, `shield_ticks`, `focus_ticks`, `pulses_used`, `walls_cleared`, `active_walls`, `best_ticks`, `best_score`, `best_tier`, `over`, `phase`, `history_count`
- `replay_overlay`: canonical `id.replay-overlay/v1` timeline JSON (`attemptId`, `playerId`, `label`, `seed`, `frames: [{tick,x,y,state}]`, `outcome`)
- `app_result`: `{ "app_id": "hex-pulse", "result_kind": "score", "players": ["p1"], "score", "outcome", "summary" }`

### Canonical Snapshot / Restore (`HP1`)

`snapshot` produces `HP1:<base_seed>:<count>:<tape>`, where `<base_seed>` is the tape-origin seed (`< 1_000_000`) and `<tape>` is `;`-separated canonical commands (`l`, `r`, `l2`, `r2`, `f`, `h`, `p`, `reset`, `seed <n>`), capped at 4096 entries. `restore` strictly validates prefix, canonical decimal integers, command syntax, and full replay reachability (rejecting forged post-crash actions or illegal pulses without energy), falling back cleanly to `init(0)` on any malformed or tampered input.

## Verification

```sh
roc test pkgs/id/apps/hex-pulse/game/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app hex-pulse
```

## Manifest Drift Audit (`app.toml`)

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, build scripts, and host ABI contracts at `origin/main` (`d8bcc0c5daf9`):

| Manifest Field                              | Declared Value                                                                                            | Verified Source / Contract                                                                                                                                                                                                         |
| :------------------------------------------ | :-------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `hex-pulse` / `Hex Pulse` / `0.1.0`                                                                       | [`app.toml`](app.toml) (`primary_genre = "arcade"`, `genres`: `arcade`, `rhythm`, `action`, `survival`, `replay-overlay`)                                                                                                          |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                  | [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`program/hex-pulse.wasm (via `build-midway.sh`)`), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)                                           |
| `[interfaces.web].mode` / `route`           | `adapter` / `/hex-pulse`                                                                                  | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (`web/hex-pulse-web.wasm`), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)                                                                             |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | 8 supported platforms; standalone CLI via [`stdio/main.roc`](stdio/main.roc) and [`stdio/build.sh`](stdio/build.sh) (`stdio/hex-pulse-stdio (via `build-midway.sh`)`), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                           | Matches [`app.toml`](app.toml) and `roc-world` / `roc-stdio` adapters                                                                                                                                                              |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                             | `game/Game.roc:1197-1198` returns `wants =                                                                                                                                                                                         | _m  | "{}"` unconditionally (no host capability requests) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) |
| Inline `expect` coverage                    | `28` inline `expect` checks in `game/Game.roc:1353-1617`                                                  | Verified statically against [`game/main.roc`](game/main.roc); **0 code-level drift**                                                                                                                                               |
