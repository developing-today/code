# Pipe Puzzle

Turn pipe tiles on a 7 by 5 grid so water from the source (the `>` on the left edge) reaches the drain (the `>` on the right edge). Each seed first lays a route of straights and corners from source to drain, then fills the other squares and turns every tile at random, so every grid can be solved by rotation alone.

WASD moves the cursor `[ ]`. X turns the tile under it a quarter turn clockwise. Crosses never need turning, and a square the water has filled is locked. The water front is shown as `( )`.

Your first move starts the clock. The water waits eight beats, then enters one square every four beats on Easy, three on Normal or two on Hard. V before play picks the level. F pours one square at once. Water that meets a closed side, a filled square, or the grid edge anywhere but the drain ends the run.

Each filled square earns 10 points. Reaching the drain adds 200 plus 5 for every square you poured early. Saves replay at most 600 inputs, beats included. Reset returns to Normal with the same seed. In the terminal, enter `tick` for one beat.

## Platforms and build

`app.toml` (`id = "pipe-puzzle"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, web route `/pipe-puzzle`) declares `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/pipe-puzzle-web.wasm"`. In `game/Game.roc`, `wants` delegates to `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 500)` (`time.tick:500` while a run is active) and defines 18 `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Click/tap a tile to rotate it (the cursor walks there), U undoes a rotation, and [Pour] [Level] [Reset] buttons sit under the board. WASD/X/F/V keyboard and text input still work.
