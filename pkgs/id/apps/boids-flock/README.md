# Boids Flock

An emergent flocking sandbox for Plaza on `roc-world`, `roc-web-wasm`, and
line-oriented `roc-stdio`. Boids fly over a 48 by 24 torus and steer by three
rules with the flock mates they can see: separation (move away from boids that
are too close), alignment (match their heading) and cohesion (move toward
their centre). A predator, obstacle circles and a goal point add more forces.
There is no win state: the app is a reproducible simulation toy.

## Controls

The same text commands work on every surface:

- `step` or `step N` (1 to 10000) advances the flock; `run` and `pause` start
  and stop the clock, which steps once per host tick.
- `sep N`, `align N`, `cohere N` set the three rule weights (0 to 10; the
  defaults are 6, 4 and 3).
- `boids N` respawns a flock of 2 to 40 boids from the seed.
- `predator on|off` releases or calls back the predator, which chases the
  nearest boid; boids within 8 cells flee it.
- `obstacle X Y R` adds an obstacle circle of radius 1 to 6 (at most six), and
  `clear obstacles` removes them all.
- `goal X Y` sets a point the flock drifts toward, and `goal off` removes it.
  On the web or world board, a tap sets the goal under the pointer.
- `reset` returns to the seeded start.

Coordinates are cells, starting at 0 in the top-left corner. Out-of-range
values, unknown commands and commands that would change nothing are ignored
without changing state.

## Rules and determinism

Positions and velocities are integers in 1/256 of a cell, and every division
truncates toward zero, so all surfaces compute the same flock. Each tick every
boid reads the previous positions of the whole flock: neighbours within 6 cells
give cohesion and alignment, those within 2 cells push it away, and the sum of
all forces is clamped before it changes the velocity. Speed stays between a
floor and a cap on each axis, and the world wraps at its edges. The seed alone
places the starting flock, and the seed plus the command list fix every later
state.

## State and records

The canonical snapshot holds the seed and every accepted command (consecutive
steps share one entry), plus the tick and a deterministic hash that must agree
with a replay. Invalid snapshots restore a fresh seed-zero flock. Records
report the weights, the predator, obstacles and goal, every boid's position and
velocity, the mean number of neighbours in sight, the mean speed and the hash.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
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
