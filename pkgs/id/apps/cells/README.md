# Cells (Conway's Game of Life)

A platform-agnostic Roc Conway's Game of Life cellular automaton starting on a 5x5 grid with B3/S23 Moore-8 dead-exterior rules and a Gen 0 glider `[[1,0],[2,1],[0,2],[1,2],[2,2]]` that translates `(+1, +1)` after 4 generations. Supports resizing (`5..38` x `5..16`, plus `24x16` lab mode), toroidal boundary toggling, rule switching, pattern stamping, and seeded random soup generation.

## Architecture & platforms

- Pure game logic: `game/Game.roc` (exported via `game/main.roc`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (bundle: `web/cells-web.wasm`, web adapter route: `/cells`)
- `roc-stdio` line target: `stdio/main.roc`
- Supported platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & manifest metadata: `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []`

## Controls & commands

Events with `pid == 0` are ignored. All other events are decoded as JSON first and otherwise parsed as text/key commands:

- **JSON commands** (`game/Game.roc`):
  - `{"kind":"Step","count":N}` (`count` clamped to `1..100`, default `1`)
  - `{"kind":"Clear"}` / `{"kind":"Reset"}`
  - `{"kind":"SetLive","x":X,"y":Y}` / `{"kind":"SetDead","x":X,"y":Y}` / `{"kind":"Toggle","x":X,"y":Y}`
  - `{"kind":"Resize","width":W,"height":H}` (clamped to `5..38` x `5..16`, defaults to `24x16`)
  - `{"kind":"SetBoundary","toroidal":true|false}` (omitting `toroidal` toggles wrap mode)
  - `{"kind":"SetRule","rule":"..."}`
  - `{"kind":"Stamp","pattern":"...","x":X,"y":Y}` (default `x=1, y=1`)
  - `{"kind":"Soup","density":D,"seed":S}` (`density` clamped to `5..90`, default `35`)
- **Text & cursor commands** (`game/Game.roc`): `step`, `step <N>`, `clear`, `reset`, `lab` (`24x16`), `resize <w> <h>`, `wrap on`, `wrap off`, `rule <rule>`, `stamp <pattern>`, `soup`, `soup <density>`, `h`/`j`/`k`/`l` or arrow keys to move the cursor, and `Space` to toggle the cell at the cursor.
- **Stdio session commands** (`stdio/main.roc`): `records` / `state` (returns `Game.program.records` JSON), `snapshot` (returns `Game.program.snapshot` JSON), and `quit` / `exit`.

## Protocol surface (`wants`, `records`, `snapshot`)

- `wants`: `"{}"` (pure; no host subscriptions or capability requests)
- `records`: JSON object containing `generation`, `live`, `width`, `height`, `outcome`, `run_schema` (`"id.run/v1"`), `seed`, `toroidal`, `rule`, `population`, `peak_population`, `births`, `deaths`, `dynamics`, `persistence_hint` (`"auto_saved"`), `autosave_milestone`, `state_hash`, `graph_proposal`, and `app_result` (`app_id: "cells"`, `result_kind: "completion"`, `players: ["observer"]`, `score`: generation, `outcome`: `"gen_<N>"`, `leaderboard_eligible: true`, `summary`).
- `snapshot` / `restore`: Version-2 lossless JSON (`"v": 2`, legacy v1 5x5 also accepted on restore; payloads over 65,536 bytes fall back to initial state) storing dimensions, generation, seed, boundary/rule settings, cursor, population/birth/death stats, recent hashes, dynamics, cell string, and outcome.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/cells/program/main.roc
bash apps/cells/program/build.sh
bash apps/cells/web/build.sh
bash apps/cells/stdio/build.sh
```
