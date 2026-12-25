# Cave Copter

Fly the copter (`H`) through a cave that narrows the further you go. Hold the Thrust button in the browser to climb and release it to fall. For keyboard or terminal play, X still toggles the engine. While the engine runs the copter climbs a little faster every beat; while it is off it falls a little faster, up to three quarter rows a beat either way. Touching the ceiling or the floor (`#`) ends the flight (`*`). Reach column 240 to win.

The gap between ceiling and floor starts at 8 rows and closes by one every 50 columns, down to 5 rows on Easy, 4 on Normal and 3 on Hard. V before play picks the level. The ceiling drifts up or down by at most one row every second column, from a stream seeded by the run, so the cave is a pure function of the seed, the level and the distance, and the same inputs always replay the same flight.

Each column flown earns 10 points, and getting out of the cave adds 500. The first X starts the beat, one column every 250 ms; in the terminal, enter `tick` for one beat. Saves replay at most 600 inputs, beats included.

## Replay overlay and ID-graph export

`app.toml` declares `["time.tick", "graph", "graph.read"]`.

| Command | Action                                                                                                 |
| ------- | ------------------------------------------------------------------------------------------------------ |
| `retry` | Archive the current flight into the overlay timeline and restart the same seed and difficulty          |
| `trace` | Toggle `id.replay-overlay/v1` JSON export compatible with `pkgs/id-explorer/player/replay-overlay.mjs` |
| `graph` | Toggle ID-graph `{"operations":[...]}` export produced by `Graph.plan`                                 |

`reset` continues to perform a full clean reset to `init(seed)`.
`records` preserves all existing fields (including `app_result`) and adds:

- `replay_trace`: `id.replay-overlay/v1` timeline with `(tick, x=dist, y=quarter_row, state)` frames and crash markers (`cause: "rock_collision" | "move_cap" | "in_progress"`).
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan`.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/cave-copter/app.toml` (`id = "cave-copter"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/cave-copter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/cave-copter-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick", "graph", "graph.read"]` (`game/Game.roc` `wants` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 250)` for a 250 ms beat while active and unpaused, and `records` emits `graph_records` produced by `Graph.plan`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (23 `expect` checks via `roc test pkgs/id/apps/cave-copter/game/main.roc`)
