# Gravity Flip

A VVVVVV-inspired polarity-flipping precision platformer written in pure Roc across **8 linked rooms**, built on the portable `roc-world` library and [`id-replay-overlay`](../../packages/id-replay-overlay/package.roc) (`id.replay-overlay/v1`) for a persistent death-ghost stack.

## Multi-Host Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`).
- Zero ANSI escape bytes (`0x1B`) are emitted by any view or `layout`, and all interactive views stay within 78 columns.

## Gameplay & Mechanics

- **No Jump — Polarity Flip Only**: Flip gravity between `DOWN (+1)` (`V`) and `UP (-1)` (`A`) strictly while grounded on a solid surface (`#`, `<`, `>`, or `=`). Attempting to flip mid-air is rejected without changing polarity.
- **Mid-Air Gravity Lines (`~`)**: Crossing a `~` beam automatically flips gravity polarity mid-air (with a 1-tick entry cooldown).
- **8 Linked Rooms (24 x 10 Grid Each)**:
  1. **Room 1 — Polarity Lab**: Grounded flips over floor spikes, ceiling walk, checkpoint `C`, trinket `*`, exit `E`.
  2. **Room 2 — Conveyor Shaft**: Floor and ceiling conveyors (`>`, `<`) carrying the player across gaps and hazards.
  3. **Room 3 — Flip-Line Chasm**: Mid-air gravity lines (`~`) curving under a vertical divider wall over spikes.
  4. **Room 4 — Shuttle Bay**: Seed-phased moving platform (`=`) ferrying across a wide spike floor.
  5. **Room 5 — Sawtooth Corridor**: Alternating floor/ceiling spike pillars requiring rhythmic grounded flips.
  6. **Room 6 — Counter-Flow**: Opposing conveyors paired with a mid-air gravity line and ceiling trinket drop.
  7. **Room 7 — Pendulum Vault**: Moving platform plus gravity-line ceiling bypass and elevated trinket alcove.
  8. **Room 8 — Polarity Core**: Finale combining conveyors, moving platform, gravity line, final trinket, and the Goal Beacon (`G`).
- **Spikes (`^`, `v`, `X`), Checkpoints (`C`) & Death-Ghost Stack**: Touching any spike logs the failed life (including frame timeline and exact `(x, y, tick, cause)` death marker) into `Overlay.Timeline`, increments `deaths`/`total_deaths`, and respawns at the active checkpoint while keeping collected trinkets.
- **Collectible Shiny Trinkets (`*`)**: 1 per room (8 total), awarding `+250` points each and persisting across checkpoint respawns.
- **Deterministic Seeding**: `init(seed)` and `seed <n>` normalize `seed mod 1_000_000`, deterministically shifting moving-platform phases across seeds while keeping identical seeds bit-identical.
- **Persistent History Across Retries**: `best_score`, `best_ticks`, `best_deaths`, `best_trinkets`, `clears`, `total_deaths`, `attempt`, and the `id.replay-overlay/v1` ghost stack survive `reset` and `seed <n>`.

## Controls

| Command                                  | Effect                                                                    |
| ---------------------------------------- | ------------------------------------------------------------------------- |
| `left` / `a` / `h` `[1..20]`             | Move left 1 tile (or `n` ticks)                                           |
| `right` / `d` `[1..20]`                  | Move right 1 tile (or `n` ticks)                                          |
| `flip` / `f` / `space` / `w` / `s`       | Flip gravity polarity when grounded                                       |
| `wait` / `tick` / `step` / `.` `[1..20]` | Hold horizontal position and advance 1 (or `n`) physics ticks             |
| `rooms` / `map`                          | Toggle 8-room progress & trinket map                                      |
| `trace` / `replay` / `ghosts`            | Toggle `id.replay-overlay/v1` death-ghost stack & markers                 |
| `records`                                | Toggle raw JSON export (`records` with `app_result` and `replay_overlay`) |
| `reset` / `retry` / `restart`            | Archive current run and restart from Room 1 (same seed)                   |
| `seed <n>`                               | Archive current run and switch to seed `n mod 1_000_000`                  |
| `help` / `?` / `legend`                  | Toggle controls & tile legend                                             |
| `back` / `look` / `board`                | Return to the active room view                                            |

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object with `app_id: "gravity-flip"`, run/best metrics (`seed`, `base_seed`, `attempt`, `phase`, `over`, `won`, `room`, `rooms_cleared`, `rooms_total`, `ticks`, `flips`, `deaths`, `total_deaths`, `gravity`, `grounded`, `player_x`, `player_y`, `checkpoint_room`, `checkpoint_x`, `checkpoint_y`, `trinkets`, `trinkets_total`, `trinket_mask`, `score`, `best_score`, `best_ticks`, `best_deaths`, `best_trinkets`, `clears`), canonical `replay_overlay` (`id.replay-overlay/v1` via `Overlay.encode_json`), and `app_result`.

### Canonical Snapshot / Restore

`snapshot` emits `GF1:<base_seed>:<count>:<tape>`, where `<tape>` is `;`-separated canonical commands (`left`, `right`, `flip`, `wait`, `reset`, `seed <n>`). `restore` strictly validates the `GF1` prefix, canonical decimal `base_seed` (`< 1_000_000`) and `count` (`<= 4096`), validates every command, replays from `init(base_seed)` requiring every command to log itself (rejecting forged mid-air flips or post-win moves), and falls back cleanly to `init(0)` on any malformed or tampered input.

## Verification

```sh
roc test pkgs/id/apps/gravity-flip/game/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app gravity-flip
```

## Manifest Drift Audit (`app.toml`)

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, build scripts, and host ABI contracts at `origin/main` (`d8bcc0c5daf9`):

| Manifest Field                              | Declared Value                                                                                            | Verified Source / Contract                                                                                                                                                                                                            |
| :------------------------------------------ | :-------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[app].id` / `name` / `version`             | `gravity-flip` / `Gravity Flip` / `0.1.0`                                                                 | [`app.toml`](app.toml) (`primary_genre = "platformer"`, `genres`: `platformer`, `precision`, `gravity`, `replay-overlay`)                                                                                                             |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                  | [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`program/gravity-flip.wasm (via `build-midway.sh`)`), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)                                           |
| `[interfaces.web].mode` / `route`           | `adapter` / `/gravity-flip`                                                                               | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (`web/gravity-flip-web.wasm`), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)                                                                             |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | 8 supported platforms; standalone CLI via [`stdio/main.roc`](stdio/main.roc) and [`stdio/build.sh`](stdio/build.sh) (`stdio/gravity-flip-stdio (via `build-midway.sh`)`), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                           | Matches [`app.toml`](app.toml) and `roc-world` / `roc-stdio` adapters                                                                                                                                                                 |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                             | `game/Game.roc:1019-1020` returns `wants =                                                                                                                                                                                            | _m  | "{}"` unconditionally (no host capability requests) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) |
| Inline `expect` coverage                    | `29` inline `expect` checks in `game/Game.roc:1331-1548`                                                  | Verified statically against [`game/main.roc`](game/main.roc); **0 code-level drift**                                                                                                                                                  |
