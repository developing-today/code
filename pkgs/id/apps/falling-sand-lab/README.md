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
exactly. The seed also picks one of three starting scenes.

## Commands

- `tick` or `tick <n>` (1 to 500): advance the simulation.
- `pick <sand|water|oil|fire|wood|acid|wall|erase>`: choose what to paint.
- `brush <1|2|3>`: paint a 1×1, 3×3 or 5×5 square.
- `paint <x> <y>`, `rect <x0> <y0> <x1> <y1>`: paint cells.
- `clear`, `reset`, `new <seed>`.
- `blueprint save <name>`, `blueprint load <name>`, `blueprint list`,
  `blueprint export [name]`, `blueprint delete <name>`: manage up to 16
  named contraptions/recipes.
- `graph`: toggle ID-graph triple export (`{"operations":[...]}` from
  `Graph.plan`) for saved blueprints, or the current canvas as `current`
  when none are saved.

In the browser the host clock advances one tick every 100 ms. A primary
press, drag or click paints with the current element and brush; a
secondary one erases.

## Records and ID-graph export

`app.toml` declares `["time.tick", "graph", "graph.read"]`.
`records` gives the tick, the element and brush, a count of each element,
the rows as glyphs and a 32-bit FNV-1a `hash` of every cell, which is what
the replay checks compare. Additive fields:

- `blueprints`: array of `id.sand-blueprint/v1` saved recipes (`name`,
  `seed`, `tick`, `width`, `height`, `hash`, `counts`, `rows`, `grid`).
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan`
  containing a `document` op, `schema`/`app_id`/`name`/`seed`/`tick`/`hash`
  properties, a `created_by` link to `falling-sand-lab`, and a
  `uses_element` link for each element present.

Snapshots hold the grid as hex rows with the hash, and `restore` refuses a
snapshot whose hash does not match. Saved blueprints are appended to
`snapshot` only when non-empty so legacy snapshots keep their exact encoding.

## Tests

- `roc test apps/falling-sand-lab/game/main.roc` checks the physics of each
  element, the scenes, replay hashes, commands, painting, blueprints,
  ID-graph export, and snapshots.
- `node test-web.mjs` runs the browser WASM against an independent
  simulator for 60 ticks over six seeds, comparing every cell after every
  tick, with edits, host ticks and mid-run snapshot restores.

