# Comet Rally

Race two computer pilots to the end of six sectors. The road scrolls toward you one turn at a time. Ghosts A and B share the course but never obstruct you. When they overlap a gate, debris or a charger, the track symbol takes precedence. The distance display always shows all three positions.

A and D change lanes and advance two rows. W advances two without steering. S brakes to one row. X spends a charge to boost four rows. Every intermediate cell counts. Pass through the star (*) in each wall and stay in its lane for two more rows to collect the recharge (+). Hold up to two charges. Debris (#) drains all power and damages your hull. Three impacts end the race. A tie at the line goes to the player.

Press V before the first move for Easy, Normal or Hard. On Easy the rivals sometimes brake. On Normal they boost on alternating sectors. On Hard they boost through five of the six sectors. Start on either of two mirrored tracks depending on the seed.

Earn five points per row and 50 per gate. A win adds 100 plus one point per unused turn out of 48 and 20 per remaining hull segment. Saves contain only a seed, difficulty and up to 48 accepted turns.

Your first move starts the race. The pilots keep moving and your craft cruises straight between inputs. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat.

## Replay overlay and ID-graph export

`app.toml` declares `["time.tick", "graph", "graph.read"]`.

| Command | Action                                                                                                 |
| ------- | ------------------------------------------------------------------------------------------------------ |
| `retry` | Archive the current driver attempt into the overlay timeline and restart the same seed and difficulty  |
| `trace` | Toggle `id.replay-overlay/v1` JSON export compatible with `pkgs/id-explorer/player/replay-overlay.mjs` |
| `graph` | Toggle ID-graph `{"operations":[...]}` export produced by `Graph.plan`                                 |

`reset` continues to perform a full clean reset to `init(seed)`.
`records` preserves all existing fields (including `app_result`) and adds:

- `replay_trace`: `id.replay-overlay/v1` multi-attempt timeline containing prior driver attempts plus current `p1`, `amber`, and `blue` racer trajectories with `(tick=turn, x=lane, y=row, state)` frames and failure markers (`cause: "hull_cracked" | "outpaced" | "in_progress"`).
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan`.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `comet-rally` (`version = "0.1.0"`, `[interfaces.web]` `mode = "adapter"`, `route = "/comet-rally"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/comet-rally-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick", "graph", "graph.read"]`
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)` with `ms = 720` on Easy (`difficulty == 1`), `540` on Normal (`difficulty == 2`), and `420` on Hard (`difficulty == 3`).

Test and build each target from `pkgs/id`:

```sh
# Run the 33 inline `expect` tests in game/Game.roc
roc test apps/comet-rally/game/main.roc
bash apps/comet-rally/program/build.sh
bash apps/comet-rally/web/build.sh
bash apps/comet-rally/stdio/build.sh
```

Second pass (lane UB): the declared `[Go] [Brake] [Boost] [Shift L/R]`
buttons and arrow words now drive (`go/brake/boost/shift l/shift r/
left/right/up/down` canonicalise to tape keys); `next` after a finish
starts the mirror track keeping skill and ghost attempts; `reset` keeps
the chosen skill; the hint line names the goal, next gate lane, and
DANGER states (hull critical, rival pulling away).
