# Marble Roll

Tilt a marble (`O`) down a seeded course to the goal (`G`) before par. The course is a heightfield drawn with skewed rows for an isometric look: a winding track of floor tiles, each showing its height, that steps down from 3 to 0, with checkpoints (`C`) along the way.

Lowercase `w`, `a`, `s`, and `d` tilt the course up, left, down, or right; a tilt stays until you change it, and up or down can combine with left or right. Lowercase `x` levels the course. The first tilt or `x` starts the clock (`running = true`), one beat every 120 ms (`time.tick:120`); in the terminal, enter `tick` (or `time.tick`, or a JSON `{"cap":"time.tick",...}` event) for one beat once running. Enter `reset` to restart the current seed on Normal, or `records` in `roc-stdio` to print the JSON records projection.

Positions and speeds are whole numbers in sixteenths of a tile. Each beat the tilt adds 1 to the speed on each tilted axis, friction takes an eighth, and the speed is capped at 8. Rolling down a step is fine, but a step up or a rim (`#`) bounces the marble back at half speed, one axis at a time. Rolling off an open edge drops it back on the last checkpoint, still and level. On Normal and Hard a two-tile gap in the track is crossed by a moving platform (`=`) that waits at each end and carries the marble with it.

Runs start on Normal by default (seeds wrap modulo 90). Lowercase `v` before the first move (`path == ""`) cycles difficulty Normal -> Hard -> Easy -> Normal: Easy has rims all along the track and no platform; Normal has open edges on about half the sides and a platform that waits 10 beats; Hard has no rims at all and a platform that waits 7 beats. Par is 4 beats for every tile of track.

Each new checkpoint banks 150 points on the spot (once per checkpoint). Reaching the goal scores 1000 plus the banked checkpoint points, plus 5 for every beat under par or less 2 for every beat over, less 100 for every fall, floored at 0. After a win, `n` advances to the next seeded course at the same difficulty. After 600 beats the run is lost, and inputs other than `reset` stop once the run ends or reaches 900 recorded actions/beats. Snapshots use `MR1<seed+10><difficulty><path>` (recording keys plus `.` per beat, up to 900 bytes); `restore` replays them and falls back to seed 0 on Normal if a snapshot is invalid or fails to round-trip.

## Platforms and build

Declared in `app.toml` (`id = "marble-roll"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`):

- Platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`
- Surface: `default_surface = "text"`, `line_mode = true`, web route `/marble-roll`, bundle `web/marble-roll-web.wasm`
- Purity & permissions: `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` delegates to `RocCap.beat_subscription(m.running and m.phase == "in_progress", 120)` for `time.tick:120` while running, and defines 16 `expect` checks)

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/marble-roll/game/main.roc
bash apps/marble-roll/program/build.sh
bash apps/marble-roll/web/build.sh
bash apps/marble-roll/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via `id-midway-kit`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
