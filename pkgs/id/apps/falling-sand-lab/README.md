# Falling Sand Lab

An element sandbox on a 40 by 20 grid (#26090). Paint elements in, let the
clock run, and watch them fall, flow, burn and dissolve.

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
- `brush <1|2|3>`: paint a 1×1, 3×3 or 5×5 square.
- `paint <x> <y>` (`0 <= x < 40`, `0 <= y < 20`), `rect <x0> <y0> <x1> <y1>` (`x0 <= x1 < 40`, `y0 <= y1 < 20`): paint cells.
- `clear`, `reset` (reinitializes the current seed), `new <seed>` (`0 <= seed < 1000000`).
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

- Clock tick (`{"cap":"time.tick"}`): advances one tick and clears the
  inspection view. `wants` unconditionally returns
  `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` (100 ms cadence).
- Pointer event (`{"type":"pointer","event":"press"|"drag"|"release","button":"primary"|"secondary","x":<0..39>,"y":<0..19>}`):
  a primary press, drag, or release paints with the current element and brush;
  a secondary one erases.

## Records, Snapshots, and ID-Graph Export

`records` returns a JSON object with `app_id` (`"falling-sand-lab"`), `seed`,
`tick`, `width` (`40`), `height` (`20`), `element`, `brush`, `counts` (per
element), `hash` (32-bit FNV-1a over all 800 cells), `rows` (20 glyph
strings), `blueprints`, `graph_records`, and `app_result`
(`app_id: "falling-sand-lab"`, `result_kind: "sandbox"`,
`players: ["player"]`, `outcome: "in_progress"`, `summary: "tick <t>, <n> sand, <n> water"`).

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
characters), and `hash`, appending `blueprints` only when non-empty so legacy
snapshots keep their exact encoding. `restore` validates the schema, bounds,
hex rows, and FNV-1a hash, falling back to `init(0)` on any mismatch;
malformed individual entries inside `blueprints` are skipped.

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `falling-sand-lab` (`version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/falling-sand-lab`, `wasm_bundle = "web/falling-sand-lab-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio"]` (`default_surface = "text"`, `line_mode = true`, `layout` delegates directly to `view`).
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["time.tick", "graph", "graph.read"]` (`game/Game.roc` emits `wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"` and exports ID-graph JSON via `records`).
- **Stdio wrapper**: `stdio/main.roc` binds `Game.stdio_program` (routes each line to `update(m, 0, line)` and renders `view(m)` directly).

Build and verification commands (from `pkgs/id/`):

- `roc test apps/falling-sand-lab/game/main.roc` — runs the 24 inline `expect` tests in `game/Game.roc` covering element physics, starting scenes, replay hashes, commands, painting, blueprints, ID-graph export, and snapshots.
- `apps/falling-sand-lab/program/build.sh` — builds the `roc-world` target.
- `apps/falling-sand-lab/web/build.sh` — builds `web/falling-sand-lab-web.wasm`.
- `apps/falling-sand-lab/stdio/build.sh` — builds the `roc-stdio` binary.
- `node apps/falling-sand-lab/test-web.mjs` — runs the browser WASM against an independent simulator for 60 ticks over six seeds, comparing every cell after every tick, with edits, host ticks, and mid-run snapshot restores.
