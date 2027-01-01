# Marble Roll

Tilt a marble (`O`) down a seeded course to the goal (`G`). The course is a heightfield drawn with skewed rows for an isometric look: a winding track of floor tiles, each showing its height, that steps down from 3 to 0, with checkpoints (`C`) along the way. The view always shows a `GOAL:` line (deadline, par, checkpoints banked), a `DANGER:` line for the current state, and a verbatim `Buttons: [...]` row: every label in that row is a command you can type exactly as shown, and only commands that do something in the current state are listed, so button-only play works.

Lowercase `w`, `a`, `s`, and `d` tilt the course up, left, down, or right; a tilt stays until you change it, and up or down can combine with left or right. Lowercase `x` levels the course, and `b` brakes (halves the speed at once, for 10 points). The first tilt starts the clock, one beat every 120 ms (`time.tick:120`); in the terminal, enter `tick` (or `time.tick`, or a JSON `{"cap":"time.tick",...}` event) for one beat once rolling. Uppercase spellings (`W`, `Reset`, ...) drive the same commands. Anything that cannot work right now — an unknown command, `n` before a win, `v` after the first tilt, `b` at rest, `x` on a level course, repeating a tilt, or playing on after the run ends — is refused with a notice saying why, and changes nothing else. Enter `records` in `roc-stdio` to print the JSON records projection.

Positions and speeds are whole numbers in sixteenths of a tile. Each beat the tilt adds 1 to the speed on each tilted axis, friction takes an eighth, and the speed is capped at 8. Rolling down a step is fine, but a step up or a rim (`#`) bounces the marble back at half speed, one axis at a time. Rolling off an open edge drops it back on the last checkpoint, still and level, with the clock still running. On Normal and Hard a two-tile gap in the track (`-`) is crossed by a moving platform (`=`) that waits at each end and carries the marble with it while it stands on it.

Runs start on Normal by default (seeds wrap modulo 90). Lowercase `v` before the first tilt cycles difficulty Normal -> Hard -> Easy -> Normal: Easy has rims all along the track and no platform; Normal has open edges on about half the sides and a platform that waits 10 beats; Hard has no rims at all and a platform that waits 7 beats. Par is 4 beats for every tile of track, and the deadline tightens with the level — five pars on Easy, four on Normal, three on Hard. Reaching the deadline without the goal loses the run (grade F, 0 points).

Each new checkpoint banks 150 points on the spot (once per checkpoint). Reaching the goal scores 1000 plus the banked checkpoint points, plus 5 for every beat under par or less 2 for every beat over, less 100 for every fall and 10 for every brake, floored at 0; a live score tracks the same penalties while rolling. The finish grade is S (no falls, at or under par), A, B, C, or D by pace and falls, and F for a loss. After a win, `n` advances to the next seeded course one level harder (Hard stays Hard); `reset` restarts the current seed at the current level, after which `v` can change the level before the first tilt. Inputs stop being recorded at 900 recorded actions/beats, but beats and `reset` keep working so a full tape can never freeze the run. Snapshots use `MR1<seed+10><difficulty><path>` (recording keys plus `.` per beat, up to 900 bytes); `restore` replays them, legacy snapshots restore and re-snapshot byte-identically, and a forged tape that does not replay to exactly itself falls back to seed 0 on Normal.

## Platforms and build

Declared in `app.toml` (`id = "marble-roll"`, `name = "Marble Roll"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/marble-roll"`):

- Platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`
- Surface: `default_surface = "text"`, `line_mode = true`, web route `/marble-roll`, bundle `web/marble-roll-web.wasm`
- Purity & permissions: `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc:375` `wants` delegates to `RocCap.beat_subscription(m.running and m.phase == "in_progress", 120)` for `time.tick:120` while running, and `game/Game.roc` defines 25 `expect` checks)

From the repository root:

```sh
nix develop ./pkgs/id --command bash -c '
  roc test pkgs/id/apps/marble-roll/game/main.roc &&
  bash pkgs/id/apps/marble-roll/program/build.sh &&
  bash pkgs/id/apps/marble-roll/web/build.sh &&
  bash pkgs/id/apps/marble-roll/stdio/build.sh
'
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
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))**:
  [`game/Game.roc`](game/Game.roc) (lines 374–375) implements
  `wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 120)`,
  subscribing to `time.tick:120` while running, matching `purity = "impure"` and
  `permissions = ["time.tick"]` in [`app.toml`](app.toml).

## Manifest Drift & Census Verification

- **Manifest & source alignment:** Audited line-by-line against [`app.toml`](app.toml) (`id = "marble-roll"`, `name = "Marble Roll"`, `version = "0.1.0"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/marble-roll-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`), `game/Game.roc` (`program` at `L28-38`, `wants` at `L374-375` subscribing to `time.tick:120` via `RocCap.beat_subscription`, `layout` at `L512-513`, `records` at `L515-516`, `snapshot` at `L542-543`, `restore` at `L545-546`, and 25 inline `expect` checks), and `program/` / `web/` / `stdio/` build scripts.
- **Census & scheduled CI:** Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; scheduled CI coverage runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
