# Drift Salvage

Guide the tug (`@`) through four intersecting streams of rock. Pick up all four crates (`*`), return to the home dock (`H`) and **stop**. Both edges wrap on each axis. Passing over home at speed leaves the cargo aboard. Docking banks the sector score; press `n`/`next` for the next sector — cargo shifts, fuel and time shrink, and the clock ticks faster.

| Input           | Effect                                              |
| --------------- | --------------------------------------------------- |
| `w` `a` `s` `d` | Queue one unit of thrust north, west, south or east |
| `x`             | Stop both axes on the next tick                     |
| `tick`          | Advance one frame on hosts without a clock          |
| `reset`         | Restart with the same rock orbits                   |
| `^ < v >`       | Button thrust (same as `w a s d`); `stop` = `x`     |
| `next`          | After docking, sail new rock orbits                 |

The tug waits for your first input. Time then advances every 350 ms on clocked hosts. Only the last order before each tick counts. A burn or stop uses one of 24 fuel units. Let go to coast for free. Plan around the rocks (`O`) and their next positions (`+`). Deliver everything in 120 ticks before fuel runs dry.

Velocity saturates at two cells per axis and resets only on braking or restart. The tug visits an intermediate cell at high speed. Rocks move after the tug, so touching a rock before it moves also ends the run. Score 100 per crate, then earn 100 plus remaining fuel and ticks on delivery.

All three hosts use the same integer simulation. A D1 snapshot stores the orbit offset, pending command and up to 120 ticks of input. The game tests cover wrap, cargo crossed at speed, a 28-tick delivery, fuel and time limits, snapshot replay, invalid saves and collisions.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `drift-salvage` (`version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/drift-salvage`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/drift-salvage-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:350"],"requests":[]}` while `m.phase == "in_progress"`, and `{"v":1,"subscribe":[],"requests":[]}` otherwise (22 inline `expect` checks).

Test and build each target from `pkgs/id` using `roc test apps/drift-salvage/game/main.roc`, `bash apps/drift-salvage/program/build.sh`, `bash apps/drift-salvage/web/build.sh`, and `bash apps/drift-salvage/stdio/build.sh`.
