# Asteroids

A platform-agnostic Roc Asteroids arcade game built on deterministic fixed-point integer physics (zero floating-point state).
Features 16-heading integer thrust/rotation, toroidal arena wraparound (`4000x2000`, mapped to `40x20` cells in Screen view), hyperspace jump (`h`), UFO saucers (large `200` pts / small hunter `1000` pts, spawning at `ticks >= 180`), and large -> medium -> small asteroid splitting.

## Architecture & platforms

- Pure game logic: `game/Game.roc` (exported via `game/main.roc`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (bundle: `web/asteroids-web.wasm`, web adapter route: `/asteroids`)
- `roc-stdio` line target: `stdio/main.roc`
- Supported platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & manifest metadata: `default_surface = "screen"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`

## Flight controls & commands

- **Keyboard**: `W` / `Up` to thrust, `A` / `Left` and `D` / `Right` to rotate, `Space` to fire, `H` for hyperspace jump, `P` to toggle pause, `R` to restart (`Enter` also restarts when the game is over).
- **Text commands** (`Game.roc`): `thrust`, `left`, `right`, `fire`, `hyperspace`, `pause`, `resume`, `restart` / `reset`, `tick` (single step), `tick <N>` (up to 60 ticks), and `next_tick` (assisted single-step; marks `next_tick_assisted: true` and `leaderboard_eligible: false`).
- **Stdio session commands** (`stdio/main.roc`): `records` / `state` (returns `Game.program.records` JSON), `snapshot` (returns `Game.program.snapshot` JSON), `space` (mapped to `" "`), `reset` (re-initializes with seed `0`), and `quit` / `exit`.
- **Simulation cadence**: The program subscribes to `time.tick:33` (`33 ms` host timer) via `wants`. Hosts without timers can send `tick` or `tick <N>`. The heading angle (`0..15`, `22.5` degree steps) increases clockwise from east (`0`). Shots inherit the ship's momentum, last 22 ticks (max 4 active shots, 6-tick cooldown), and wrap across edges. Large rocks yield two medium rocks, and each medium rock yields two small ones; clearing the field starts the next wave.

## Protocol surface (`wants`, `records`, `snapshot`)

- `wants`: `{"v":1,"subscribe":["time.tick:33"],"requests":[]}`
- `records`: JSON object containing `arena_w`, `arena_h`, `ship_x`, `ship_y`, `ship_vx`, `ship_vy`, `angle`, `invuln`, `cooldown`, `asteroids`, `shots`, `ast_x`, `ast_y`, `large_count`, `medium_count`, `small_count`, `asteroids_count`, `ufo_active`, `ufo_kind`, `ufo_shots_count`, `lives`, `wave`, `score`, `ticks`, `paused`, `next_tick_assisted`, `phase`, `run_schema` (`"id.run/v1"`), `seed`, `persistence_hint` (`"auto_saved"`), `autosave_milestone`, `state_hash`, `graph_proposal`, and `app_result` (`app_id: "asteroids"`, `result_kind: "score"`, `players: ["pilot"]`, `score`, `outcome`, `leaderboard_eligible`, `summary`).
- `snapshot` / `restore`: Version-3 JSON object (`"v": 3`) capturing full deterministic state (`seed`, `rng`, ship pose/velocity/angle/invuln, `asteroids`, `cooldown`, `shots`, `ufo`, `ufo_shots`, `score`, `next_extra_life`, `lives`, `wave`, `ticks`, `paused`, `next_tick_assisted`, `phase`).

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/asteroids/program/main.roc
bash apps/asteroids/program/build.sh
bash apps/asteroids/web/build.sh
bash apps/asteroids/stdio/build.sh
```

See the [collision and replay design](docs/2026-12-13T01-27-32Z_feature_asteroids_flight/2026-12-13T01-27-32Z_feature_asteroids_flight.md).
