# Boids Flock

An emergent flocking sandbox for Plaza (`id = "boids-flock"`, `version = "0.1.0"`,
`[interfaces.web]` `mode = "adapter"`, `route = "/boids-flock"`) on `roc-world`,
`roc-web-wasm`, line-oriented `roc-stdio`, and the gateway targets `roc-html`,
`roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
(`default_surface = "text"`, `line_mode = true`,
`wasm_bundle = "web/boids-flock-web.wasm"`, `purity = "impure"`,
`permissions = ["time.tick"]` in `app.toml`). Boids fly over a 48 by 24 torus (starting
with 24 boids by default) and steer by three rules with the flock mates they
can see: separation (move away from boids that are too close), alignment
(match their heading) and cohesion (move toward their centre). A predator,
obstacle circles and a goal point add more forces.

## The challenge

Hold the flock's cohesion — mean neighbours in sight per boid, in
hundredths, shown as `Score` — at or above the level target for 10 straight
ticks before the level deadline. The target is a share of the flock each
boid must see (60% of its flock mates on level 1, so 1380 for the default
24 boids; 3 points more per level, capped at 85%, plus a flat 25 per
level), so changing the flock size neither trivialises nor blocks a level.
An untuned flock gathers to roughly half its mates in sight, so merely
stepping does not win; tuning the weights and setting a goal does.
The deadline is 600 ticks on level 1, 40 fewer per level down to 300.

The outcome latches the first time it is decided:

- **WIN** by completing the 10-tick hold. `next` then starts the next
  level: a fresh flock from seed+level with the setup kept, a higher
  target, a shorter deadline, and from level 3 a predator that is locked
  on and cannot be switched off.
- **LOSE** by reaching the deadline still scattered, or by taking 3
  predator strikes. A strike lands when the predator ends a tick within
  1 cell of a boid, with a 50-tick cooldown between strikes; the view
  warns while the predator is within 4 cells. `reset` (or `rematch`)
  retries the same level with the setup kept.

The flock can keep flying after either outcome, but the outcome never
changes, and `next` before a WIN (or after a LOSE) is rejected. Flying in
circles earns nothing: only a gathered flock scores.

## Controls

The view ends with a button row, and every label works exactly as typed,
bracketed or bare, in any case, on the text box and the Quake terminal
alike:

```
Buttons: [Run] [Pause] [Step] [Hint] [Predator] [Reset] [Next]
```

The same text commands work on every surface (ASCII case-insensitive, up to
400 UTF-8 bytes per raw input):

- `step` or `step N` (1 to 10000) advances the flock; `run` (alias `play`)
  and `pause` (alias `stop`) start and stop the clock. `tick` advances one
  step when running and is rejected with a notice while paused.
- `hint` gives contextual advice, at most 3 times per attempt, and each
  hint burns 30 ticks of the deadline — a hint taken with no time left
  loses the level. `help` lists the commands.
- `sep N`, `align N`, `cohere N` set the three rule weights (0 to 10; the
  defaults are 6, 4 and 3).
- `boids N` respawns a flock of 2 to 40 boids from seed+level (default
  24). Flock size is setup only: it can change before the first tick (or
  after a `reset`), not mid-flight.
- `predator on|off` releases or calls back the predator, which closes a
  quarter of the way toward the nearest boid each tick; boids within 8
  cells flee it. Bare `predator` (the `[Predator]` button) toggles it.
  From level 3 the predator is locked on.
- `obstacle X Y R` adds an obstacle circle of radius 1 to 6 (at most 6
  obstacles), and `clear obstacles` removes them all.
- `goal X Y` sets a point the flock drifts toward, and `goal off` removes
  it. On the web or world board, a primary pointer release click
  (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":X,"y":Y}`
  with `0 <= X < 48` and `0 <= Y < 24`) sets the goal under the pointer.
- `reset` (aliases `rematch`, `restart`) retries the level with the setup
  kept — weights, flock size, predator, obstacles and goal survive; the
  clock, hints, strikes and outcome start over.
- `next` starts the next level after a WIN, also keeping the setup.

Coordinates are cells, starting at 0 in the top-left corner (`0..47` by
`0..23`). Nothing typed is silently ignored: unknown commands,
out-of-range values, inputs longer than 400 UTF-8 bytes, and commands
that would change nothing (a duplicate obstacle, `pause` while paused,
`next` before a WIN, …) leave the flock untouched and show a
`Notice: Rejected: …` line explaining why. Host events are the exception:
a clock tick while paused and non-click pointer events stay silent.

## Wants protocol

While running, `wants(model)` subscribes to a 10 Hz host tick:

```json
{ "v": 1, "subscribe": ["time.tick:100"], "requests": [] }
```

While paused, `wants(model)` returns `{}`.
Incoming `{"cap":"time.tick",...}` host events advance the simulation by one
tick when running and are ignored when paused.

## Rules and determinism

Positions and velocities are integers in 1/256 of a cell (`12288 x 6144`
sub-units), and every division truncates toward zero, so all surfaces
compute the same flock. Each tick every boid reads the previous positions of
the whole flock: neighbours within 6 cells give cohesion and alignment,
those within 2 cells push it away, and the sum of all forces is clamped to
`[-48, 48]` per axis before updating velocity. Each velocity axis is clamped
to `[-160, 160]`, and if the Manhattan speed `|vx| + |vy|` falls below `48`,
velocity is boosted (`v + v / 2`, or `(48, 0)` from rest). The world wraps
at its edges. The seed alone places the starting flock, and the seed plus
the command list fix every later state. Strikes, the cohesion hold, hint
penalties and the latched outcome are bookkeeping on top of the same
motion, so older histories replay to the same flock, tick and hash.

## State and records

The canonical `snapshot` JSON (`{"version":1,"seed":...,"history":[...],"tick":...,"hash":"..."}`)
holds the seed and every accepted command (consecutive `step`/`tick`
commands merge into one `step N` entry up to 10000 per entry; `reset` and
`next` are recorded too, so the preserved setup replays), plus the tick
and a deterministic hash that must agree with a replay. A non-empty
notice rides along as an extra `"notice"` field, since a rejection is not
in the history; an idle or legacy snapshot without one is byte-identical
to before and restores as it always did. Invalid snapshots restore a
fresh seed-zero flock.

`records` returns a JSON object with keys `app_id`, `seed`, `tick`,
`running`, `boids`, `separation`, `alignment`, `cohesion`, `predator`,
`predator_x`, `predator_y`, `obstacles`, `goal`, `neighbours_x100`,
`level`, `score`, `score_target`, `won`, `lost`, `outcome`,
`best_cohesion_x100`, `hold`, `deadline`, `ticks_left`, `strikes`,
`hints`, `penalty_ticks`, `notice`, `mean_speed`, `flock`, `board`,
`hash`, `moves`, and `app_result` (`result_kind: "sandbox"`, `outcome`:
`"in_progress"`, `"won"` or `"lost"`).

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
# Run the 30 inline `expect` tests in game/Game.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/boids-flock/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/boids-flock/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/boids-flock/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/boids-flock/stdio/build.sh
node pkgs/id/apps/boids-flock/test-web.mjs
```

`test-web.mjs` checks the browser build against an independent JavaScript port
of the rules after every command. All rules live in `game/Game.roc`; the three
platform entrypoints only expose that shared implementation. The app keeps its
own small integer stepper rather than the `id-sim-sdk`, `id-scene` and
`id-live` packages.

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
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
