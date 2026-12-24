# Stunt Bike Trials

A deterministic side-view motorbike trials course for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Ride from the start to the
finish flag over rolling terrain without touching the ground with your head.
Throttle drives the rear wheel and lifts the front, so full gas on its own
flips the bike over backwards: lean forward to keep the front wheel down on
climbs, and lean back to stop a nose dive on descents.

## Manifest and capabilities

Declared in `app.toml`:

- `id`: `"stunt-bike-trials"`, `route`: `"/stunt-bike-trials"`, `mode`: `"adapter"`
- `supported`: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- `default_surface`: `"text"`, `line_mode`: `true`, `wasm_bundle`: `"web/stunt-bike-trials-web.wasm"`
- `purity`: `"impure"`, `permissions`: `["time.tick"]`
- `wants`: returns `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` while `running` and `state == riding`, and `{"v":1,"subscribe":[],"requests":[]}` otherwise.

## Controls

Inputs are capped at 400 UTF-8 bytes (and may also be JSON host events).

- `gas`, `coast` and `brake` set the throttle. Gas only drives while the rear
  wheel touches the ground; brake works while either wheel does.
- `lean back`, `lean forward` and `lean center` rock the frame.
- `step` or `step N` (1 to 1000) advances the ride by ticks; `run` lets the host
  tick it ten times a second (`tick` advances 1 tick while running) and `pause`
  stops that.
- `restart` puts the bike back at the last checkpoint flag after a crash, or at
  any time while riding, and adds a fault. The clock keeps running.
- `retry` starts a new run from the start of the same course and keeps the best
  run, which then rides along as the ghost `g`.
- `course 1`, `course 2` or `course 3` picks the Meadow, the Quarry or the Ridge
  and clears the best run. `reset` returns to the Meadow with the seed's course.

The window follows the bike: `o` are the wheels, `@` is the rider's head (`X`
after a crash), `P` are checkpoint flags, `F` is the finish and `#` is ground.
A run ends when the head touches the ground, when the bike reaches the finish,
or after 600 seconds (6000 ticks).

## Physics

All positions and speeds are integers, 256 sub-units to a cell. The terrain is
piecewise linear between control points eight cells apart, and the seed adds
small bumps to every inner control point, so each seed rides a little
differently. The bike is two wheels held one wheelbase apart. Every tick runs
four sub-steps in a fixed order: gravity, throttle and lift, brake, lean,
movement with a speed limit, the wheelbase constraint, ground contact (which
cancels the speed pushing into the slope and adds a little rolling friction)
and the head check. Integer division truncates toward zero and square roots
are floor square roots, so every host computes the same ride.

## State and records

`records()` emits JSON with 21 top-level keys: `app_id`, `seed`, `course`,
`state`, `time`, `running`, `throttle`, `lean`, `checkpoint`, `faults`,
`progress`, `rear`, `front`, `head`, `best_time`, `best_faults`, `ghost`,
`board` (48 by 14), `hash`, `moves`, and `app_result` (`app_id:
"stunt-bike-trials"`, `result_kind: "time_trial"`, `players: ["player"]`,
`outcome: "in_progress" | "finished" | "crashed" | "timeout"`, `summary`). A
finished run that is faster than the best, or as fast with fewer faults,
becomes the new best.

`snapshot()` emits JSON `{"version":1,"seed":...,"history":[...],"time":...,"hash":"..."}`
holding the seed, every accepted command (consecutive steps share one history
entry), the time, and the hash. `restore()` validates all five fields and
`version == 1`, replays `history` from `init(seed)` (rebuilding the ghost), and
falls back to `init(0)` when any command does not apply or the replayed history,
time, or hash disagrees.

## Build and test

From the repository root (remote CI is the supported verification path;
`game/Game.roc` defines 22 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/stunt-bike-trials/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/stunt-bike-trials/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stunt-bike-trials/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stunt-bike-trials/program/build.sh
node pkgs/id/apps/stunt-bike-trials/test-web.mjs
```

Build outputs: `program/stunt-bike-trials.wasm`, `web/stunt-bike-trials-web.wasm`,
and `stdio/stunt-bike-trials-stdio`. `test-web.mjs` replays a scripted rider
through every course on four seeds and compares the browser build with an
independent JavaScript port after every command.
