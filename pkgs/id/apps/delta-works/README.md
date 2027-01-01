# Delta Works

A turn-based irrigation puzzle for one engineer or a group sharing the same cursor. Fill both ponds before the turn limit without flooding the village. Winning unlocks the next valley at a harder level; losing lets you retry the same valley at the same level, or ease into an easier retry for less score.

## Play

| Command         | Effect                                                                                                                            |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `w` `a` `s` `d` | Move the survey cursor north, west, south or east for free. The cursor crosses any tile.                                          |
| `x` / `work`    | Dig through soil or a bank, or raise a bank across a dry channel. Costs one job and one turn.                                     |
| `z` / `wait`    | Wait one turn without spending a job.                                                                                             |
| `help`          | Show the command list. Costs nothing.                                                                                             |
| `reset`         | Start again with the same valley **at the same level**.                                                                           |
| `^ < v >`       | Button move (same as `w a s d`); `work` = `x`, `wait` = `z`.                                                                      |
| `next`          | After irrigating, survey the next valley one level harder. Locked until you win.                                                  |
| `ease`          | After a loss only: retry one level easier, or at level 1 with +1 job and +1 turn (max +2, −150 score each, grade capped below S). |

Word aliases work everywhere the keys do — in the text box and the terminal as well as on the button deck: `north`/`west`/`south`/`east` (also `up`/`left`/`down`/`right`), `dig`/`bank`/`build` for `work`, `pass`/`hold` for `wait`, `retry`/`restart` for `reset`, `rematch`/`continue` for `next`, `easier` for `ease`, and `?` for `help`. There is no `quit` or `hint` command: unknown input is an `ERROR:` and changes nothing. Capitals (including all-caps words), surrounding spaces, and the bracketed deck tokens verbatim (`[work]`, `[^]`, `[next]`, …) are accepted, so the button deck, the text box and the terminal all drive the same commands.

The `Buttons:` row under the map is the declared button deck, and it is state-aware down to the tile: every bracketed token is a command accepted verbatim, and only live commands are offered — no move off the edge of the survey, no `[work]` on rock/water or with no jobs left, no `[next]` before a win, no `[ease]` before a loss or past its cap. In play it offers up to `[^] [<] [v] [>] [work] [wait] [help] [reset]`, after a win `[next] [reset] [help]`, and after a loss `[reset] [ease] [help]` (or `[reset] [help]` at maximum ease). Every refused or unknown order is an `ERROR:` in the status line (rock, standing water, no jobs left, the edge of the survey, a locked `next`/`ease`, an unknown command, or a run that is already over) and changes no gameplay state. Below the map, `GOAL:`, `DANGER:`, `SCORE:`, `GRADE:` and `FEEDBACK:` (last paid order) lines are always shown; `help` and `reset` never add score.

The survey cursor `@` covers one tile. The line below the map shows what is underneath and what you can do there. Rock `#` is permanent. Soil `:` and banks `=` hold back water until dug into dry channels `.`. Only dry ground can be changed.

The dam `S` breaks **on turn three** (turn two at level 5, turn one at level 6), after that turn's order. Every turn from then on, water `~` travels one square north, south, east and west along every open route. It stays in place once it arrives. Cutting a channel beside standing water fills the new channel on that same turn. A filled pond `*` continues to pass water downstream. The status line warns `DANGER` the turn before the dam breaks, when water reaches the village gate, and when three or fewer turns remain; it also calls out when no water is moving and when water is about to fill a pond.

Reach both ponds `O` by the turn limit. Water reaching the village `V` ends the run immediately, even if both ponds fill on that turn. Running out of turns is a drought, and so is spending your last job with no water moving — that dead position is called at once instead of making you wait out the clock. Each pond earns 100 points. Saving the valley earns another 500, plus 250 per level above the first, 25 per unused job and 10 per turn remaining. The end-of-run status also grades the run (S/A/B/C for a win, by slack kept and level reached, with assist wins capped at A; D for a loss with a pond filled, F otherwise).

## Levels

| Level | Jobs | Turns | Win bonus |
| ----- | ---- | ----- | --------- |
| 1     | 6    | 18    | 500       |
| 2     | 5    | 17    | 750       |
| 3     | 4    | 16    | 1000      |
| 4     | 4    | 15    | 1250      |
| 5     | 4    | 14    | 1500      |
| 6     | 4    | 13    | 1750      |

`next` after a win moves to the next mirrored valley and up one level. Levels 5 and 6 cannot spare another job or turn, so instead the dam breaks a turn earlier each time and the turn limit follows the water in — the planning window before the flood shrinks to nothing. Level 6 is peak pressure; further wins survey new valleys at level 6. Every level stays winnable and losable in every valley orientation. After a loss, `ease` drops one level, or at level 1 adds bounded slack (+1 job and +1 turn, up to +2) at a score penalty; winning with assist clears it on `next`, and `reset` keeps the current level and assist.

## Replay

The low two seed bits mirror the valley east to west and north to south. Seed zero has a dam on the left. Send each command as a separate input; free cursor moves may be interleaved anywhere.

All players act as one engineer in host input order. No clock, platform services or pointer are required. The program publishes turn, jobs spent, ponds filled, level, job and turn limits and a stable state hash alongside a completion result. Outcomes are `in_progress`, `irrigated`, `flooded` and `drought`.

## Simulation and persistence

Each pulse visits the previous front and inspects four neighbours per active tile. New arrivals mark tiles immediately to prevent double counting. They propagate on the next pulse. Excavating beside an old pool wakes its adjacent wet tiles even if the previous front is empty. The test reference scans all 117 tiles against the previous map and compares every pulse across several tapes in every orientation.

A `D1` snapshot stores the valley, current cursor and each paid order with its coordinates. The maximum is 69 bytes regardless of free cursor movement or junk input. Levels above 1 append an additive `L<level>` suffix and level-1 assist appends `L1A<assist>` — unambiguous, since no legacy byte is ever `L` or `A` — so every legacy snapshot, plain or `L`-suffixed, still restores exactly as before. Loading replays the orders at the saved level/assist and requires an exact re-encoding; forged suffixes (assist above level 1, assist over the cap, a redundant `L1`) do not restore. Invalid saves start a new valley-zero run. The refusal/help notice is transient feedback and is not saved; restoring clears it. The state hash covers the map, orientation, cursor, turn, job count, pond count and outcome, plus the level above level 1 and any assist (plain level 1 keeps its legacy hash). It excludes the input history and traversal order. The program also publishes the assist count alongside turn, jobs, ponds, level and limits.

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and audited against [`game/Game.roc`](game/Game.roc) and the living host specifications:

- **Identity & genres:** `id = "delta-works"`, `name = "Delta Works"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "strategy"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/delta-works"`)
- **Host ABI bindings:** [`program/main.roc`](program/main.roc) ([`roc-world/platform.roc`](../../examples/roc-world/platform.roc), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)) and [`web/main.roc`](web/main.roc) ([`roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), bundle `web/delta-works-web.wasm`) export the 8-field `Game.program` record (`game/Game.roc:27-37`); [`stdio/main.roc`](stdio/main.roc) ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) exports `Inspect.stdio(Game.program)` via [`id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc).
- **Supported platforms & surface:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "text"`, `line_mode = true`.
- **Wants, purity & tests:** [`game/Game.roc`](game/Game.roc) lines 421-422 implement `wants = |_m| "{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`; 35 inline `expect` checks).

## Checks

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/delta-works/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/delta-works/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/delta-works/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/delta-works/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app delta-works
```

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and build scripts (audited `2027-01-01T08:31:00Z`; zero manifest drift, `game/Game.roc` contains `35` inline `expect` checks):

| `app.toml` key                     | Declared value                                                                                            | Verified source / script evidence                                                                                                                 | Status |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                         | `"delta-works"`                                                                                           | `app_id = "delta-works"` in [`game/Game.roc`](game/Game.roc) (`L440`)                                                                             | Match  |
| `[app].name`, `version`            | `"Delta Works"`, `"0.1.0"`                                                                                | Title and manifest metadata match [`app.toml`](app.toml)                                                                                          | Match  |
| `[app].primary_genre`, `genres`    | `"puzzle"`, `["puzzle", "strategy"]`                                                                      | Turn-based irrigation puzzle in [`game/Game.roc`](game/Game.roc) (`35` inline `expect` checks)                                                    | Match  |
| `[program]`                        | `kind = "roc-world"`, `source = "program/"`                                                               | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:27,37`)                                                       | Match  |
| `[interfaces.web]`                 | `mode = "adapter"`, `route = "/delta-works"`                                                              | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program`                                                                                       | Match  |
| `[platforms].supported`            | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc) (`L12`, `Inspect.stdio(Game.program)`) | Match  |
| `[platforms]` surface & bundle     | `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/delta-works-web.wasm"`                | [`web/build.sh`](web/build.sh) (`L9`, delegates to `build-midway.sh`)                                                                             | Match  |
| `[platforms]` purity & permissions | `purity = "pure"`, `permissions = []`                                                                     | `wants` returns `"{}"` at [`game/Game.roc`](game/Game.roc) (`L421-422`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))        | Match  |

### Records JSON Schema (`game/Game.roc:436-462`)

`records` emits 9 top-level keys (`turn`, `works`, `ponds`, `level`, `assist`, `job_limit`, `turn_limit`, `state_hash`, and `app_result`):

| Field        | Type   | Source (`game/Game.roc`)                                                                                                    |
| ------------ | ------ | --------------------------------------------------------------------------------------------------------------------------- |
| `turn`       | number | Current turn counter (`L448`)                                                                                               |
| `works`      | number | Paid dig/bank jobs spent (`L449`)                                                                                           |
| `ponds`      | number | Ponds filled (`0..=2`, `L450`)                                                                                              |
| `level`      | number | Active difficulty level (`1..=6`, `L451`)                                                                                   |
| `assist`     | number | Level-1 assist steps applied (`0..=2`, `L452`)                                                                              |
| `job_limit`  | number | Effective job budget for the level/assist (`L453`)                                                                          |
| `turn_limit` | number | Effective turn budget for the level/assist (`L454`)                                                                         |
| `state_hash` | number | Deterministic `state_hash(m)` (`L427-434`, `L455`)                                                                          |
| `app_result` | object | `{ app_id: "delta-works", result_kind: "completion", players: ["engineer"], score, outcome, summary }` (`L439-446`, `L456`) |
