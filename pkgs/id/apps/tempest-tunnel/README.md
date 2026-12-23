# Tempest Tunnel (`tempest-tunnel`)

Pure fixed-timestep geometric tunnel-web rim shooter built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26025`).

## Features
- **3 Geometric Web Shapes Across 5 Waves:** `CIRCLE` (12 lanes, closed), `SQUARE` (12 lanes, closed), and `V-WING` (9 lanes, open), cycling with deterministic spawn tables per web shape.
- **Lane-Indexed Enemies:** `Flipper` (climbs toward rim and flips into adjacent lanes), `Tanker` (splits into two flippers when destroyed above the rim), and `Spiker` (extends spikes down its lane).
- **Superzapper & Wave Warp:** Fire bolts down lanes (`x`), trigger the per-wave superzapper (`z`) to clear active foes (recharged on wave clear), and warp forward to the next web on clear.
- **Persistence & Replay:** Pure `wants = |_m| "{}"`, `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` on Web 1, `"pinned_permanent"` at Web `>= 2`), and FNV-1a checksum-verified `TT1|...` snapshot/restore envelopes that fail closed to `init(0)`.

## Controls
- `a` / `left` / `d` / `right`: Move claw along the rim (wraps on closed webs, clamps on open webs).
- `x` / `fire`: Fire a bolt down the current lane.
- `z` / `zap`: Trigger superzapper (once per wave).
- `tick` / `wait` / `step <n>`: Advance simulation by 1 or `n` fixed ticks.
- `v`: Cycle difficulty (`1` Easy / `2` Normal / `3` Hard) before tick 1.
- `reset`: Restart on the current seed.

## Hosts and checks
```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
