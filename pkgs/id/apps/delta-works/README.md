# Delta Works

A turn-based irrigation puzzle for one engineer or a group sharing the same cursor. Fill both ponds before the turn limit without flooding the village. Winning unlocks the next valley at a harder level; losing lets you retry the same valley at the same level.

## Play

| Command                                    | Effect                                                                                        |
| ------------------------------------------ | --------------------------------------------------------------------------------------------- |
| `w` `a` `s` `d`                            | Move the survey cursor north, west, south or east for free. The cursor crosses any tile.      |
| `x` / `work`                               | Dig through soil or a bank, or raise a bank across a dry channel. Costs one job and one turn. |
| `z` / `wait`                               | Wait one turn without spending a job.                                                         |
| `help`                                     | Show the command list. Costs nothing.                                                         |
| `reset`                                    | Start again with the same valley **at the same level**.                                       |
| `^ < v >`                                  | Button move (same as `w a s d`); `work` = `x`, `wait` = `z`.                                  |
| `next`                                     | After irrigating, survey the next valley one level harder. Locked until you win.              |

Word aliases work everywhere the keys do — in the text box and the terminal as well as on the button deck: `north`/`west`/`south`/`east` (also `up`/`left`/`down`/`right`), `dig`/`bank`/`build` for `work`, `pass`/`hold` for `wait`, `retry`/`restart` for `reset`, `rematch`/`continue` for `next`, and `?` for `help`. Capitals and surrounding spaces are accepted.

The bracketed row under the map is the declared button deck, and it is state-aware: in play it offers `[^] [<] [v] [>] [work] [wait] [help] [reset]`, after a win `[next] [reset] [help]`, and after a loss `[reset] [help]` — never a dead control. Every refused order explains itself in the status line (rock, standing water, no jobs left, the edge of the survey, a locked `next`, an unknown command, or a run that is already over) and costs nothing.

The survey cursor `@` covers one tile. The line below the map shows what is underneath and what you can do there. Rock `#` is permanent. Soil `:` and banks `=` hold back water until dug into dry channels `.`. Only dry ground can be changed.

The dam `S` breaks **on turn three**, after that turn's order. Every turn from then on, water `~` travels one square north, south, east and west along every open route. It stays in place once it arrives. Cutting a channel beside standing water fills the new channel on that same turn. A filled pond `*` continues to pass water downstream. The status line warns `DANGER` the turn before the dam breaks, when water reaches the village gate, and when three or fewer turns remain; it also calls out when no water is moving and when water is about to fill a pond.

Reach both ponds `O` by the turn limit. Water reaching the village `V` ends the run immediately, even if both ponds fill on that turn. Running out of turns is a drought, and so is spending your last job with no water moving — that dead position is called at once instead of making you wait out the clock. Each pond earns 100 points. Saving the valley earns another 500, plus 250 per level above the first, 25 per unused job and 10 per turn remaining.

## Levels

| Level | Jobs | Turns | Win bonus |
| ----- | ---- | ----- | --------- |
| 1     | 6    | 18    | 500       |
| 2     | 5    | 17    | 750       |
| 3     | 4    | 16    | 1000      |
| 4     | 4    | 15    | 1250      |

`next` after a win moves to the next mirrored valley and up one level (level 4 is peak pressure; further wins survey new valleys at level 4). The known winning route needs four jobs and fifteen turns, so even level 4 stays winnable in every valley orientation — with no slack at all.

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

All players act as one engineer in host input order. No clock, platform services or pointer are required. The program publishes turn, jobs spent, ponds filled, level, job and turn limits and a stable state hash alongside a completion result. Outcomes are `in_progress`, `irrigated`, `flooded` and `drought`.

## Simulation and persistence

Each pulse visits the previous front and inspects four neighbours per active tile. New arrivals mark tiles immediately to prevent double counting. They propagate on the next pulse. Excavating beside an old pool wakes its adjacent wet tiles even if the previous front is empty. The test oracle scans all 117 tiles against the previous map and compares every pulse on the winning route, a late reopening and an unattended flood in every orientation.

A `D1` snapshot stores the valley, current cursor and up to eighteen three-byte orders with their coordinates. The maximum is 59 bytes regardless of free cursor movement. Levels above 1 append an additive `L<level>` suffix — unambiguous, since the second-to-last byte of a legacy save is a cursor coordinate, never `L` — so every legacy level-1 snapshot still restores exactly as before. Loading replays the orders at the saved level and requires an exact re-encoding. Invalid saves start a new valley-zero run. The refusal/help notice is transient feedback and is not saved; restoring clears it. The state hash covers the map, orientation, cursor, turn, job count, pond count and outcome, plus the level above level 1 (level 1 keeps its legacy hash). It excludes the input history and traversal order.

## Hosts and checks

Supports the eight platforms declared in `app.toml` at route `/delta-works`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/delta-works-web.wasm"`, `purity = "pure"`, and `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"`).

From `pkgs/id/apps/delta-works` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc        # 25 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
