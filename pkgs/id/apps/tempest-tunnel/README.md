# Tempest Tunnel (`tempest-tunnel`)

Pure fixed-timestep geometric tunnel-web rim shooter built for `roc-world`, `roc-web-wasm`, and `roc-stdio` (Refs `#26025`).

## Features

- **3 Geometric Web Shapes Across 5 Campaign Waves + Endless Continue:** `CIRCLE` (12 lanes, closed), `SQUARE` (12 lanes, closed), and `V-WING` (9 lanes, open), cycling with deterministic spawn tables per web shape. Clearing web 5 wins; `c`/`continue` deals web 6 and the tunnel keeps escalating (extra life every fifth web, max nine), with kill notices naming each climber down.
- **Lane-Indexed Enemies:** `Flipper` (climbs toward rim and flips into adjacent lanes), `Tanker` (splits into two flippers when destroyed above the rim), and `Spiker` (extends spikes down its lane).
- **Superzapper & Wave Warp:** Fire bolts down lanes (`x`), trigger the per-wave superzapper (`z`) to clear active foes (recharged on wave clear), and warp forward to the next web on clear.
- **Difficulty & Engine Limits:** Starts on Normal (`2`, 3 lives); Easy (`1`) grants 4 lives and Hard (`3`) grants 2 lives. Bounded simulation caps: `max_waves = 5`, `max_depth = 8`, `max_bolts = 8`, `max_enemies = 20`, `max_ebolts = 12`, `max_tick = 1000000`, and `max_rng_draws = 1000000000000`.
- **Persistence & Replay:** Pure `wants = |_m| "{}"`, `id.run/v1` + `app_result` + `RunGraph` proposals, `persistence_hint` (`"auto_saved"` on Web 1, `"pinned_permanent"` at Web `>= 2`), and FNV-1a checksum-verified `TT1|...` snapshot/restore envelopes that fail closed to `init(0)`.

## Controls

- `a` / `left` / `j` / `d` / `right` / `l` (either case): Move claw along the rim (wraps on closed webs, clamps on open webs).
- `x` / `f` / `fire`: Fire a bolt down the current lane.
- `z` / `zap` / `zapper`: Trigger superzapper (once per wave).
- `p` / `P` / `pause`: Toggle pause/resume during active play (freezes ticks, `step <n>`, movement, firing, zapper, and difficulty changes; persisted as `phase_c = 3` in `TT1`).
- `c` / `continue`: After clearing web 5, continue into endless webs.
- `tick` / `wait` / `.` / `step <n>`: Advance simulation by 1 or `n` fixed ticks (`step <n>` accepts `1 <= n <= 500`; out-of-range values are no-ops).
- `v` / `diff`: Cycle difficulty (`2` Normal -> `3` Hard -> `1` Easy -> `2`) before tick 1.
- `reset`: Restart on the current seed and difficulty.

### Line-host (`roc-stdio`) Meta-Commands

- `records` / `state`: Print the `id.run/v1` JSON records output.
- `snapshot`: Print the `TT1|...` snapshot string.
- `restore <payload>`: Restore from a `TT1|...` snapshot string (invalid payloads fail closed to `init(0)`).
- `view`: Return to the text board view.
- `quit` / `exit`: Emit `BYE tempest-tunnel`.

## Manifest & Layout (`app.toml`)

- **App:** `id = "tempest-tunnel"`, `version = "0.1.0"`, `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `mode = "adapter"`, `route = "/tempest-tunnel"`, `wasm_bundle = "web/tempest-tunnel-web.wasm"`.
- **Platforms & capabilities:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_m| "{}"` in `game/Game.roc`; 33 inline `expect` checks).
- **Adapters:** `game/Game.roc` + `game/main.roc` (pure core), `program/main.roc` (`roc-world`), `web/main.roc` + `web/build.sh` (`roc-web-wasm`), `stdio/main.roc` + `stdio/build.sh` (`roc-stdio`).

## Hosts and checks

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
