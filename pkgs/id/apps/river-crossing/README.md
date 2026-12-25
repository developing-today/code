# River Crossing

Hop your frog (`Y`) from the bottom bank across three lanes of traffic, rest on the middle bank, then ride logs (`=`) and turtles (`o`) over the river into one of the three bays (`_`) on the far bank. Fill all three bays to win.

WASD hops one square. Every lane slides one column every few beats, cars (`C`) on the road and logs and turtles on the river. While you stand on a log or turtle you ride with it. Turtles dive for three beats in every twelve. Water, a diving turtle, a car, riding off the edge, a hedge (`#`), a filled bay (`@`) or letting a life's 40-beat clock run out costs one of three lives. V before play picks Easy (slower lanes), Normal or Hard (faster lanes).

Each new row reached on a crossing earns 10 points. A bay earns 50 plus 2 per beat left on the clock, and 150 more if the bonus fly (`!`) is in it. The fly moves to another bay every 20 beats. Winning adds 100 per life left. Every 500 points earns an extra life (max five), and the view warns when the clock runs low or the turtles are about to dive. Lane positions, dives and the fly are pure functions of the beat count and the seed, so the same inputs always replay the same way. Saves replay at most 600 inputs, beats included. Your first hop starts the clock; in the terminal, enter `tick` for one beat.

## Platforms and manifest

Declared in `app.toml` (`id = "river-crossing"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, web route `/river-crossing`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/river-crossing-web.wasm`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`
- **Capabilities & checks:** `game/Game.roc` `wants` delegates to `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 500)` (`time.tick:500` while a crossing is active, `{"v":1,"subscribe":[],"requests":[]}` otherwise) and defines 18 `expect` checks

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/river-crossing/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/stdio/build.sh
```
