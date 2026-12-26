# Switchback

Ride a narrow viaduct above the clouds. Reach row 64, collecting stars on the centreline for a high score. Odd seeds mirror the course.

- Press **w** to launch. **w** selects high gear (two rows per tick), **s** low gear (one). Use low gear in bends.
- **a** or **d** queues one left or right move for the next tick. Steer before advancing. Each gear checks every crossed row.
- **x** arms a two-row jump. When your rider reaches a JUMP marker, press **x** before the next tick. The landing must be on the road. Your glider recharges after nine rows.
- **@** is the rider, **^** airborne, **~** a gap, **X** a fall. Stars are worth 20 points each. Every row earns 10 and every tick costs one.
- **reset** returns to the starting line. A line host can issue **tick** manually. A running world subscribes to `time.tick:<300 - 2 * row>` (300 ms at row 0, accelerating by 2 ms per row).

For an even seed, send `w d tick d tick d tick d tick` as separate commands. The first star is at row four. A save includes a version, course orientation, pending controls and at most 64 input bytes. Restore replays the course with the same rules.

## Hosts and checks

Declared in `app.toml` (`id = "switchback"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/switchback"`): supports `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/switchback-web.wasm`), and `roc-stdio` (`stdio/main.roc`), using `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, and `permissions = ["time.tick"]`. In `game/Game.roc`, `wants` emits `"{}"` when finished (`over(m)`), before launch (`m.choice == 64`), or paused (`m.paused`), and subscribes to `time.tick:${300 - 2 * m.row}` (starting at 300 ms and accelerating by 2 ms per row) while an unpaused run is active; `game/Game.roc` contains 17 `expect` checks.

From `pkgs/id/apps/switchback` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
