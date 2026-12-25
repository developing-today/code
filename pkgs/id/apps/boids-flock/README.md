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
obstacle circles and a goal point add more forces. There is no win state:
the app is a reproducible simulation toy.

## Controls

The same text commands work on every surface (ASCII case-insensitive, up to
400 UTF-8 bytes per raw input):

- `step` or `step N` (1 to 10000) advances the flock; `run` and `pause` start
  and stop the clock. `tick` advances one step when running and is ignored
  while paused.
- `sep N`, `align N`, `cohere N` set the three rule weights (0 to 10; the
  defaults are 6, 4 and 3).
- `boids N` respawns a flock of 2 to 40 boids from the seed (default 24).
- `predator on|off` releases or calls back the predator, which closes a
  quarter of the way toward the nearest boid each tick; boids within 8 cells
  flee it.
- `obstacle X Y R` adds an obstacle circle of radius 1 to 6 (at most 6
  obstacles; duplicates are ignored), and `clear obstacles` removes them
  all.
- `goal X Y` sets a point the flock drifts toward, and `goal off` removes it.
  On the web or world board, a primary pointer release click
  (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":X,"y":Y}`
  with `0 <= X < 48` and `0 <= Y < 24`) sets the goal under the pointer.
- `reset` returns to the seeded start.

Coordinates are cells, starting at 0 in the top-left corner (`0..47` by
`0..23`). Out-of-range values, unknown commands, inputs longer than 400
UTF-8 bytes, and commands that would change nothing are ignored without
changing state.

## Wants protocol

While running, `wants(model)` subscribes to a 10 Hz host tick:

```json
{ "v": 1, "subscribe": ["time.tick:100"], "requests": [] }
```

While paused, `wants(model)` returns `{"v":1,"subscribe":[],"requests":[]}`.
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
the command list fix every later state.

## State and records

The canonical `snapshot` JSON (`{"version":1,"seed":...,"history":[...],"tick":...,"hash":"..."}`)
holds the seed and every accepted command (consecutive `step`/`tick`
commands merge into one `step N` entry up to 10000 per entry), plus the tick
and a deterministic hash that must agree with a replay. Invalid snapshots
restore a fresh seed-zero flock.

`records` returns a JSON object with keys `app_id`, `seed`, `tick`,
`running`, `boids`, `separation`, `alignment`, `cohesion`, `predator`,
`predator_x`, `predator_y`, `obstacles`, `goal`, `neighbours_x100`,
`mean_speed`, `flock`, `board`, `hash`, `moves`, and `app_result`
(`result_kind: "sandbox"`, `outcome: "in_progress"`).

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
# Run the 21 inline `expect` tests in game/Game.roc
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
