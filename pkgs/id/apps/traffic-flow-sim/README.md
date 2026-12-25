# Traffic Flow

A signal timing sandbox (#26078). Cars cross a 15 by 15 grid city and
obey four traffic signals. You edit the signals' phase plans to move as
many cars as you can in 400 ticks.

## The city

Four one-way roads cross at four signalled intersections:

- an eastbound avenue on row 4 and a westbound avenue on row 10;
- a southbound street on column 4 and a northbound street on column 10.

Cars arrive at each road's entry edge. Each road's demand, from 8 to 22
arrivals per 100 ticks, comes from the seed, and so does each car's route:
straight through, or a turn onto the crossing road at its first or second
intersection.

## Each tick

1. Cars move in arrival order, oldest first. A car moves one cell when the
   cell ahead is free, and may enter an intersection only on its green. It
   turns onto its new road as it leaves the turning intersection, and leaves
   the city at the far edge. A car that cannot move waits a tick.
2. Each entry edge, in road order, may get a new car. If the entry cell is
   still occupied, the arrival is turned away.

Every intersection runs a plan: green for the streets for `street` ticks,
then green for the avenues for `avenue` ticks, shifted by `offset`.

Score: 10 for each car through, minus 5 for each arrival turned away, minus
1 for every 10 ticks that the cars through spent waiting.

## Commands

- `tick` or `tick <n>`, `run`: advance (the run stops at tick 400).
- `plan <0-3> <street 1-30> <avenue 1-30> <offset>`: set an intersection's
  plan. Intersections are numbered row by row: 0 at (4,4), 1 at (10,4),
  2 at (4,10), 3 at (10,10).
- `reset`: rerun the same seed with the current plans, to compare timings.
- `new <seed>`: a new city with default plans (8/8, no offset).

In the browser the host clock advances one tick every 100 ms. Clicking an
intersection lengthens its street green (primary) or avenue green
(secondary) by one tick, wrapping from 20 back to 1.

## Map

`>` `<` `v` `^` are cars, `.` is road, and each intersection shows `|` while
the streets have the green and `-` while the avenues do.

## Records

`records` gives every car as `[id, x, y, heading, turn, wait]` (heading 0
east, 1 west, 2 south, 3 north; turn is the intersection where it turns, or
4), the plans, each signal's state, the demand, the counters, the score and
a 32-bit FNV-1a `hash` of the whole state. Snapshots hold the full state
with that hash, and `restore` refuses one whose hash does not match.

## Platforms & Manifest

Declared in `app.toml` (`id = "traffic-flow-sim"`, `name = "Traffic Flow"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/traffic-flow-sim`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/traffic-flow-sim-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`)**: `game/Game.roc` returns `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` while `m.tick < horizon` (400) and `{"v":1,"subscribe":[],"requests":[]}` once the horizon is reached.
- **Build scripts**: `program/build.sh`, `web/build.sh`, and `stdio/build.sh`

## Tests

- `roc test apps/traffic-flow-sim/game/main.roc` runs 22 inline `expect` tests in `game/Game.roc` checking the demand and
  replay hashes against a reference model, turning, the horizon, plan edits,
  clicks, illegal input and snapshots.
- `node test-web.mjs` runs the browser WASM against an independent model
  for five seeds with plan edits, comparing every car after every tick, and
  checks that no car enters an intersection on red.

Lane SW: `step`/`finish` aliases, `next` starts seed+1 keeping your
signal plans, declared button row, congestion/turned-away DANGER
warning, and a finished grade (S at score 2000).
