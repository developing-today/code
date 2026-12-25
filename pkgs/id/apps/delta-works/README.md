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

Word aliases work everywhere the keys do — in the text box and the terminal as well as on the button deck: `north`/`west`/`south`/`east` (also `up`/`left`/`down`/`right`), `dig`/`bank`/`build` for `work`, `pass`/`hold` for `wait`, `retry`/`restart` for `reset`, `rematch`/`continue` for `next`, and `?` for `help`. Capitals (including all-caps words), surrounding spaces, and the bracketed deck tokens verbatim (`[work]`, `[^]`, `[next]`, …) are accepted, so the button deck, the text box and the terminal all drive the same commands.

The `Buttons:` row under the map is the declared button deck, and it is state-aware: in play it offers `[^] [<] [v] [>] [work] [wait] [help] [reset]`, after a win `[next] [reset] [help]`, and after a loss `[reset] [help]` — never a dead control. Every refused order explains itself in the status line (rock, standing water, no jobs left, the edge of the survey, a locked `next`, an unknown command, or a run that is already over) and costs nothing.

The survey cursor `@` covers one tile. The line below the map shows what is underneath and what you can do there. Rock `#` is permanent. Soil `:` and banks `=` hold back water until dug into dry channels `.`. Only dry ground can be changed.

The dam `S` breaks **on turn three** (turn two at level 5, turn one at level 6), after that turn's order. Every turn from then on, water `~` travels one square north, south, east and west along every open route. It stays in place once it arrives. Cutting a channel beside standing water fills the new channel on that same turn. A filled pond `*` continues to pass water downstream. The status line warns `DANGER` the turn before the dam breaks, when water reaches the village gate, and when three or fewer turns remain; it also calls out when no water is moving and when water is about to fill a pond.

Reach both ponds `O` by the turn limit. Water reaching the village `V` ends the run immediately, even if both ponds fill on that turn. Running out of turns is a drought, and so is spending your last job with no water moving — that dead position is called at once instead of making you wait out the clock. Each pond earns 100 points. Saving the valley earns another 500, plus 250 per level above the first, 25 per unused job and 10 per turn remaining. The end-of-run status also grades the run (S/A/B/C for a win, by slack kept and level reached; D for a loss with a pond filled, F otherwise).

## Levels

| Level | Jobs | Turns | Win bonus |
| ----- | ---- | ----- | --------- |
| 1     | 6    | 18    | 500       |
| 2     | 5    | 17    | 750       |
| 3     | 4    | 16    | 1000      |
| 4     | 4    | 15    | 1250      |
| 5     | 4    | 14    | 1500      |
| 6     | 4    | 13    | 1750      |

`next` after a win moves to the next mirrored valley and up one level. Levels 5 and 6 cannot spare another job or turn, so instead the dam breaks a turn earlier each time and the turn limit follows the water in — the planning window before the flood shrinks to nothing. Level 6 is peak pressure; further wins survey new valleys at level 6. A winning route needs four jobs and fifteen turns at level 4 (fourteen and thirteen as the dam breaks earlier), so every level stays winnable in every valley orientation — with no slack at all from level 4 up.

## Replay

The low two seed bits mirror the valley east to west and north to south. Seed zero has a dam on the left. Send each command as a separate input; free cursor moves may be interleaved anywhere.

All players act as one engineer in host input order. No clock, platform services or pointer are required. The program publishes turn, jobs spent, ponds filled, level, job and turn limits and a stable state hash alongside a completion result. Outcomes are `in_progress`, `irrigated`, `flooded` and `drought`.

## Simulation and persistence

Each pulse visits the previous front and inspects four neighbours per active tile. New arrivals mark tiles immediately to prevent double counting. They propagate on the next pulse. Excavating beside an old pool wakes its adjacent wet tiles even if the previous front is empty. The test oracle scans all 117 tiles against the previous map and compares every pulse on the winning route, a late reopening and an unattended flood in every orientation.

A `D1` snapshot stores the valley, current cursor and up to eighteen three-byte orders with their coordinates. The maximum is 59 bytes regardless of free cursor movement. Levels above 1 append an additive `L<level>` suffix — unambiguous, since the second-to-last byte of a legacy save is a cursor coordinate, never `L` — so every legacy level-1 snapshot still restores exactly as before. Loading replays the orders at the saved level and requires an exact re-encoding. Invalid saves start a new valley-zero run. The refusal/help notice is transient feedback and is not saved; restoring clears it. The state hash covers the map, orientation, cursor, turn, job count, pond count and outcome, plus the level above level 1 (level 1 keeps its legacy hash). It excludes the input history and traversal order.

## Hosts and checks

`app.toml` declares `id = "delta-works"`, `name = "Delta Works"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"` (`source = "program/"`), and `[interfaces.web] mode = "adapter"` (`route = "/delta-works"`), supporting all eight platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/delta-works-web.wasm"`, `purity = "pure"`, and `permissions = []` (`game/Game.roc:422` returns `wants = |_m| "{}"`).

From `pkgs/id/apps/delta-works` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc        # 30 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
