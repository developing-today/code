# Delta Works

A turn-based irrigation puzzle for one engineer or a group sharing the same cursor. You have six earthworks and eighteen turns to fill both ponds without flooding the village.

## Play

| Command         | Effect                                                                                        |
| --------------- | --------------------------------------------------------------------------------------------- |
| `w` `a` `s` `d` | Move the survey cursor north, west, south or east for free. The cursor crosses any tile.      |
| `x`             | Dig through soil or a bank, or raise a bank across a dry channel. Costs one job and one turn. |
| `z`             | Wait one turn without spending a job.                                                         |
| `reset`         | Start again with the same valley.                                                             |
| `^ < v >`       | Button move (same as `w a s d`); `work` = `x`, `wait` = `z`.                                  |
| `next`          | After irrigating, survey the next valley.                                                     |

The survey cursor `@` covers one tile. The line below the map shows what is underneath and what you can do there. Rock `#` is permanent. Soil `:` and banks `=` hold back water until dug into dry channels `.`. Only dry ground can be changed. Rejected orders cost nothing.

The dam `S` breaks **on turn three**, after that turn's order. Every turn from then on, water `~` travels one square north, south, east and west along every open route. It stays in place once it arrives. Cutting a channel beside standing water fills the new channel on that same turn. A filled pond `*` continues to pass water downstream.

Reach both ponds `O` by turn eighteen. Water reaching the village `V` ends the run immediately, even if both ponds fill on that turn. Each pond earns 100 points. Saving the valley earns another 500, plus 25 per unused job and 10 per turn remaining.

**Opening tip** — Follow the main channel from the dam toward the village. A bank just beyond the two useful branches can keep the village dry while both branches fill.

## Replay

The low two seed bits mirror the valley east to west and north to south. Seed zero has a dam on the left. Send each character below as a separate input.

| Through turn | Inputs for this stretch | Result                                             |
| ------------ | ----------------------- | -------------------------------------------------- |
| 1            | `x`                     | Open the upper branch.                             |
| 2            | `sssdx`                 | Close the main channel before the village spur.    |
| 3            | `aassx`                 | Open the lower branch as the dam breaks.           |
| 4            | `ddddsx`                | Cut the last gap before the lower pond.            |
| 15           | `zzzzzzzzzzz`           | Both ponds fill. The village stays dry. Score 780. |

All players act as one engineer in host input order. No clock, platform services or pointer are required. The program publishes turn, jobs spent, ponds filled and a stable state hash alongside a completion result. Outcomes are `in_progress`, `irrigated`, `flooded` and `drought`.

## Simulation and persistence

Each pulse visits the previous front and inspects four neighbours per active tile. New arrivals mark tiles immediately to prevent double counting. They propagate on the next pulse. Excavating beside an old pool wakes its adjacent wet tiles even if the previous front is empty. The test oracle scans all 117 tiles against the previous map and compares every pulse on the winning route, a late reopening and an unattended flood in every orientation.

A `D1` snapshot stores the valley, current cursor and up to eighteen three-byte orders with their coordinates. The maximum is 59 bytes regardless of free cursor movement. Loading replays the orders and requires an exact re-encoding. Invalid saves start a new valley-zero run. The state hash covers the map, orientation, cursor, turn, job count, pond count and outcome. It excludes the input history and traversal order.

## Hosts and checks

Supports the eight platforms declared in `app.toml` at route `/delta-works`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/delta-works-web.wasm"`, `purity = "pure"`, and `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"`).

From `pkgs/id/apps/delta-works` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc        # 16 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
