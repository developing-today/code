# River Crossing

Hop your frog (`Y`) from the bottom bank across three lanes of traffic, rest on the middle bank, then ride logs (`=`) and turtles (`o`) over the river into one of the three bays (`_`) on the far bank. Fill all three bays to win; lose all three lives and the run is over. The view always shows the goal, a legend, your lives, homes, clock and score grade (S/A/B/C/D).

## Controls

The view declares a button row, and every label works verbatim as a typed command (brackets stripped, case-insensitive), in the text box and the terminal alike:

```
Buttons: [Up] [Down] [Left] [Right] [Wait] [Level] [Hint] [Retry] [Next] [Help]
```

- `[Up]`/`[Down]`/`[Left]`/`[Right]` hop one square. Aliases: `WASD` (either case), `north`/`south`/`east`/`west`, `n`/`j`/`h`/`l`/`k`.
- `[Wait]` (or `tick` in the terminal) lets the lanes slide one beat.
- `[Level]` cycles Easy (slower lanes), Normal and Hard (faster lanes) before your first hop; `easy`/`normal`/`hard` pick directly, `V` also cycles. Once hopping starts the level is locked.
- `[Hint]` suggests a move for the current board; `[Help]` lists the controls. Neither starts the clock.
- `[Retry]` (or `reset`/`restart`) restarts the same seed at the same level. `[Next]` after a win deals the next seed one level harder (Hard stays Hard).

## Mechanics

Every lane slides one column every few beats, cars (`C`) on the road and logs and turtles on the river. While you stand on a log or turtle you ride with it. Turtles dive for three beats in every twelve, and the view warns before and during a dive and when the clock runs low. Water (`~`), a diving turtle, a car, riding off the edge, a hedge (`#`), a filled bay (`@`) or letting the clock run out costs one of three lives.

Each crossing's clock shrinks as bays fill: 40 beats, then 35, then 30, so every home makes the next crossing tighter. Each new row reached on a crossing earns 10 points. A bay earns 50 plus 2 per beat left on the clock, and 150 more if the bonus fly (`!`) is in it. The fly moves to another bay every 20 beats. Winning adds 100 per life left and shows your grade; every 500 points earns an extra life (max five). Lane positions, dives and the fly are pure functions of the beat count and the seed, so the same inputs always replay the same way. Saves replay at most 600 inputs, beats included, in the unchanged `RC1` tape format (word commands are recorded as their canonical tape keys). Your first hop starts the clock.

## Platforms and manifest

Declared in `app.toml` (`id = "river-crossing"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, web route `/river-crossing`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/river-crossing-web.wasm`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`
- **Capabilities & checks:** `game/Game.roc` `wants` delegates to `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 500)` (`time.tick:500` while a crossing is active, `{"v":1,"subscribe":[],"requests":[]}` otherwise) and defines 45 `expect` checks

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/river-crossing/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/stdio/build.sh
```
