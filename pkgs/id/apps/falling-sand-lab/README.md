# Falling Sand Lab

An element sandbox on a 40 by 20 grid (#26090) with an arcade contract on
top. Paint elements in, let the clock run, and watch them fall, flow, burn
and dissolve — while delivering the level's target element into the
collector before the deadline.

## Goal, Scoring, and Levels

Each level is a collector contract: deliver the target element into the
collector (columns 28-39, rows 17-18) before the tick deadline. Only net
arrivals during ticks count, so drop the element in from above — painting
straight into the collector scores nothing. The view's `GOAL` line shows
the target, quota, progress, score and ticks left, with a `WARNING` line
at 100 ticks or fewer escalating to `DANGER` at 30 or fewer.

- Targets cycle sand, oil, acid, water by level. Quota is 8 cells on
  level 1, two more per level, capped at 22; the deadline is 600 ticks
  (60 s on the host clock) on level 1, 40 fewer per level, floored at 240.
- Each delivered cell scores 25 points live. Meeting the quota wins at
  once (even on the final tick) and adds a bonus of `ticks_left / 5`
  minus the cells painted that level (`clear` counts as 20), so using
  the material already in the scene scores best. Running out of ticks
  loses the level.
- A won or lost level is frozen (no ticking, painting, clearing or
  blueprint loading). `next` after a win starts the next level on the
  next seed/scene with the score carried over; `restart` retries the
  current level with the score rolled back to the level start. Tools and
  blueprints are kept across both (and across `new <seed>`).
- Collector credit cannot be banked: painting/erasing inside the
  collector, `clear`, or loading a blueprint clamps progress to the
  target cells still in the collector and rolls back 25 points per cell
  lost (never below the level-start score), so the same cells cannot be
  delivered twice. Cells that flow out on their own during ticks keep
  their credit, and blueprint loading never rewinds `ticks_left`.

## Elements

| Glyph | Element | Behaviour                                                                                          |
| ----- | ------- | -------------------------------------------------------------------------------------------------- |
| `:`   | sand    | Falls, or slides down a diagonal. Sinks through water, acid and oil.                               |
| `~`   | water   | Falls, slides down diagonals and spreads sideways. Sinks below oil. Puts out fire.                 |
| `o`   | oil     | Flows like water but floats on it. Catches fire at once.                                           |
| `^`   | fire    | Stays put and burns down over 10 ticks, then turns to smoke. Lights oil, and wood one time in two. |
| `#`   | wood    | Solid. Burns for 12 ticks when lit.                                                                |
| `%`   | acid    | Flows like water. Next to sand or wood it dissolves one cell and itself, one tick in four.         |
| `X`   | wall    | Solid and inert.                                                                                   |
| `'`   | smoke   | Rises and fades after a few ticks. Left by fire; it cannot be painted.                             |

Each tick scans the grid once from the bottom row up. Within a row the scan
runs left to right on even ticks and right to left on odd ones, and a cell
that already moved this tick is skipped. Every random choice comes from the
seed, the tick and the cell, so the same seed and the same inputs replay
exactly. The seed also picks one of three starting scenes (`seed % 3`).

## Commands and Host Events

Text commands are trimmed and matched case-insensitively on the command word:

- `tick` or `tick <n>` (`1` to `500`): advance the simulation and clear any active inspection view.
- `pick <sand|water|oil|fire|wood|acid|wall|erase>`: choose what to paint (`smoke` cannot be picked).
- `brush <1|2|3>`: paint a 1×1, 3×3 or 5×5 square; a bare `brush` cycles the size.
- `paint <x> <y>` (`0 <= x < 40`, `0 <= y < 20`), `rect <x0> <y0> <x1> <y1>` (`x0 <= x1 < 40`, `y0 <= y1 < 20`): paint cells.
- `clear`, `restart`/`reset` (retry the current level: same seed, scene
  and level, score rolled back, tools and blueprints kept), `next`
  (next level, only after a win), `new <seed>` (`0 <= seed < 1000000`,
  fresh level 1, blueprints kept).
- `hint`: toggle a contextual hint view (exact next drop command for the
  current target/progress/deadline, plus a target-element tip; `DANGER`
  wording inside 30 ticks, win/lose guidance when finished). `help`:
  toggle the full goal/command/button list. While hint, help, blueprints
  or graph is open the host clock is held (`PAUSED`), so reading never
  burns the deadline; typing the same word again closes it, and a typed
  `tick`/`play` closes it and advances.
- Plain-word aliases canonicalise to the commands above, so button taps,
  typed words and old tapes agree: `step`/`play`/`go`/`wait` → `tick`,
  `retry`/`again` → `restart`, `continue` → `next`, an element name on
  its own (`sand`, `water`, …, `eraser`) → `pick <element>`, plus
  `blueprints` for `blueprint list`. The view declares the button row the host deck drives:
  `Buttons: [Tick] [Sand] [Water] [Oil] [Fire] [Wood] [Acid] [Wall] [Erase] [Brush] [Clear] [Restart] [Next] [Hint] [Help]` (the hint/help views declare the same row).
- `blueprint save <name>`, `blueprint load <name>`, `blueprint list`,
  `blueprint export [name]`, `blueprint delete <name>`: manage up to 16
  named contraptions/recipes (`max_blueprints = 16`). Saving an existing name
  replaces it; saving past 16 evicts the oldest entry. Loading restores the
  saved `grid` and `tick` while preserving the current `seed`, `element`, and
  `brush`.
- `graph`: toggle ID-graph triple export (`{"operations":[...]}` from
  `Graph.plan`) for saved blueprints, or the current canvas as `current`
  when none are saved.

Host JSON events accepted by `update`:

- Clock tick (`{"cap":"time.tick"}`): advances one tick, except while an
  inspection view (hint/help/blueprints/graph) is open, when the clock is
  held and the view stays up. `wants` unconditionally returns
  `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` (100 ms cadence).
- Pointer event (`{"type":"pointer","event":"press"|"drag"|"release","button":"primary"|"secondary","x":<0..39>,"y":<0..19>}`):
  a primary press, drag, or release paints with the current element and brush;
  a secondary one erases.

## Records, Snapshots, and ID-Graph Export

`records` returns a JSON object with `app_id` (`"falling-sand-lab"`), `seed`,
`tick`, `width` (`40`), `height` (`20`), `element`, `brush`, `level`,
`score`, `progress`, `quota`, `target`, `ticks_left`, `status`
(`"playing"`/`"won"`/`"lost"`), `paints`, `counts` (per element), `hash`
(32-bit FNV-1a over all 800 cells), `rows` (20 glyph strings),
`blueprints`, `graph_records`, and `app_result`
(`app_id: "falling-sand-lab"`, `result_kind: "sandbox"`,
`players: ["player"]`, `outcome: "in_progress"`/`"won"`/`"lost"`,
`summary: "tick <t>, <n> sand, <n> water, level <l> score <s> progress <p>/<q>"`).

Additive ID-graph fields:

- `blueprints`: array of `id.sand-blueprint/v1` saved recipes (`schema`,
  `name`, `seed`, `tick`, `width`, `height`, `hash`, `counts`, `rows`, `grid`).
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan`
  containing a `document` op (`falling-sand-lab:blueprint:<name>`),
  `schema`/`app_id`/`name`/`seed`/`tick`/`hash` properties, a `created_by`
  link to `falling-sand-lab`, and a `uses_element` link for each element
  present.

`snapshot` encodes a JSON object with `version` (`1`), `seed`, `tick`,
`element` (`0..7`), `brush` (`1..3`), `grid` (20 rows of 80 lowercase hex
characters), and `hash`, appending the arcade fields (`level`, `score`,
`progress`, `ticks_left`, `status`, `paints`, `start_score`) only when
non-default and `blueprints` only when non-empty, so legacy snapshots keep
their exact encoding. `restore` validates the schema, bounds, hex rows,
FNV-1a hash, and arcade ranges, falling back to `init(0)` on any mismatch;
malformed individual entries inside `blueprints` are skipped. A legacy
snapshot without arcade fields restores as a level-1 contract whose clock
is derived from the saved tick (already lost at tick 600 or beyond).

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `falling-sand-lab` (`version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/falling-sand-lab`, `wasm_bundle = "web/falling-sand-lab-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio"]` (`default_surface = "text"`, `line_mode = true`, `layout` delegates directly to `view`).
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["time.tick", "graph", "graph.read"]` (`game/Game.roc` emits `wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"` and exports ID-graph JSON via `records`).
- **Stdio wrapper**: `stdio/main.roc` binds `Game.stdio_program` (routes each line to `update(m, 0, line)` and renders `view(m)` directly).

Build and verification commands (from `pkgs/id/`):

- `roc test apps/falling-sand-lab/game/main.roc` — runs the 36 inline `expect` tests in `game/Game.roc` covering element physics, starting scenes, replay hashes, commands, painting, blueprints, ID-graph export, snapshots, and the arcade contracts (play-to-win/next, lose/restart, aliases/buttons, snapshot round-trip, hint/help with the held host clock, DANGER escalation, and collector-credit clamping on clear/blueprint-load).
- `apps/falling-sand-lab/program/build.sh` — builds the `roc-world` target.
- `apps/falling-sand-lab/web/build.sh` — builds `web/falling-sand-lab-web.wasm`.
- `apps/falling-sand-lab/stdio/build.sh` — builds the `roc-stdio` binary.
- `node apps/falling-sand-lab/test-web.mjs` — runs the browser WASM against an independent simulator for 60 ticks over six seeds, comparing every cell after every tick, with edits, host ticks, and mid-run snapshot restores.
