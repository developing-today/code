# Asteroids

A platform-agnostic Roc Asteroids arcade game built on deterministic fixed-point integer physics (zero floating-point state).
Features 16-heading integer thrust/rotation, toroidal arena wraparound (`4000x2000`), hyperspace jump (`h`), and large -> medium -> small asteroid splitting.

- Deterministic fixed-point simulation logic: `game/Game.roc` (`app.toml` declares `id = "asteroids"`, `name = "Asteroids"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/asteroids"`, `[platforms]` `default_surface = "screen"`, `line_mode = true`, `wasm_bundle = "web/asteroids-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`; `game/Game.roc:1287-1288` emits `{"v":1,"subscribe":["time.tick:33"],"requests":[]}`)
- `roc-world` target: `program/main.roc` (`program/build.sh`)
- `roc-web-wasm` target: `web/main.roc` (`web/build.sh` -> `web/asteroids-web.wasm`)
- `roc-stdio` target: `stdio/main.roc` (`stdio/build.sh`)
- Additional declared gateway targets in `app.toml`: `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

## Goal and flight controls

**Clear wave 5 to win**; lose all ships and the run is lost, and the run
is graded S-F (debt-adjusted score, wave, ships left). Waves grow
from 2 to 6 large rocks and each wave's rocks fly faster; UFO saucers
(200 pts, small hunter 1000 pts) arrive from tick 180, more often on late
waves, and leave after one crossing. Rocks pay 20/50/100 pts by size,
clearing a wave from wave 2 on pays a wave bonus, and every 10000 pts
earns an extra ship (max 9). Winning escalates the difficulty tier on
`next` (more/faster rocks, earlier UFOs, fewer jumps); losing eases it
(slower rocks, extra ship/jump). The screen always shows the GOAL line
or a DANGER warning.

Use A/D or Left/Right to turn, W/Up to thrust, S/Down to brake, Space or
`fire` to shoot and H/`hyperspace` to jump — 3 jumps per wave, refilled
when a wave clears. P/`pause` freezes the clock, `resume` restarts it,
`next_tick` steps once while paused (assisted, capped at 60/run, 5 debt
each), `hint` names the nearest rock and the turn that lines you up on
it (capped at 6/run, 25 debt each), `help` restates the goal,
R/`restart` replays the seed (+50 debt once a run is touched) and `next`
starts a fresh run after a win or loss. Debt is repaid first from score
gains and survives restart, `next` and snapshot restore, so assists and
seed replay cannot be farmed; leaderboard eligibility needs no assist
flag and zero debt. Word commands are case-insensitive and may be
bracketed (`[Fire]` = `FIRE` = `fire`), and the screen declares
state-aware `Buttons: [...]` rows whose labels are exactly those
commands (dead buttons swap out, e.g. `[tick]` when jumps run out), so
buttons, text box and terminal all drive the same game. Unknown, empty
or blocked commands answer `ERROR: ...` with zero gameplay change.
Snapshots carry an additive integrity tag; legacy snapshots without one
restore playable but assisted and 100 in debt.

A host timer drives the game at a 33 ms interval. Hosts without timers
can send `tick` (or `tick N`, 1–60) to step. The angle increases
clockwise from east. Shots inherit the ship's momentum, last 22 ticks and
can wrap across the edge. Large rocks yield two medium rocks. Each medium
rock yields two small ones. Clear the field to start another wave.

See the [collision and replay design](docs/2026-12-13T01-27-32Z_feature_asteroids_flight/2026-12-13T01-27-32Z_feature_asteroids_flight.md).

## Host ABI & Platform Contracts

- **Host ABI specifications:** `program/main.roc` (`line 10`: `program = Game.program`) targets `roc-world` ([`ABI.md`](../../examples/roc-world/ABI.md)); `web/main.roc` (`line 10`: `program = Game.program`) targets `roc-web-wasm` ([`ABI.md`](../../examples/roc-web-wasm/ABI.md)); `stdio/main.roc` (`line 16`: `program = { init, update, view }`) implements a custom 3-callback native line-protocol adapter over `Game.program`.
- **Capability wants contract:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) — `game/Game.roc:1287-1288` unconditionally returns `{"v":1,"subscribe":["time.tick:33"],"requests":[]}`, matching `purity = "impure"` and `permissions = ["time.tick"]` in `app.toml`.
- **Build pipelines:** `program/build.sh` builds `program/asteroids.wasm` and `web/build.sh` builds `web/asteroids-web.wasm` via `roc build --target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, and `wasm-tools strip`/`validate` (with `web/build.sh` also enforcing `wasm_size_budget`); `stdio/build.sh` builds the native `stdio/asteroids-stdio` binary via `--target=x64musl`.

## Build and test

From `pkgs/id/apps/asteroids/` inside the pinned Roc dev shell:

```sh
roc test game/main.roc      # 30 inline expect tests in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T19:17:45Z` (`origin/main` `ad39976d0a28`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                         | Verified source / contract alignment                                                                                                                                                                                                            |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "asteroids"`, `name = "Asteroids"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`                                                                                          | Matches `records` `app_id: "asteroids"` (`game/Game.roc:1191,1206,1274`) and directory `pkgs/id/apps/asteroids/`.                                                                                                                               |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                         | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:95`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) builds `program/asteroids.wasm`.                       |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/asteroids"`                                                                                                                                                                          | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) builds `web/asteroids-web.wasm` and runs `wasm_size_budget`.                          |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "screen"`, `line_mode = true`, `wasm_bundle = "web/asteroids-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L16`) implements the 3-callback native stdio adapter over `Game.program`; [`stdio/build.sh`](stdio/build.sh) builds `stdio/asteroids-stdio`. `game/Game.roc` has 30 inline `expect` checks (`L1590-1897`). |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["time.tick"]`                                                                                                                                                                  | `wants` (`game/Game.roc:1287-1288`) returns `{"v":1,"subscribe":["time.tick:33"],"requests":[]}`, matching [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                       |
