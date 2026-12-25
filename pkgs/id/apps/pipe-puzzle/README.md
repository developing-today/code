# Pipe Puzzle

Turn pipe tiles on a 7 by 5 grid so water from the source (the `>` on the left edge) reaches the drain (the `>` on the right edge). Each seed first lays a route of straights and corners from source to drain, then fills the other squares and turns every tile at random, so every grid can be solved by rotation alone.

WASD moves the cursor `[ ]`. X turns the tile under it a quarter turn clockwise. Crosses never need turning, and a square the water has filled is locked. The water front is shown as `( )`.

Your first move starts the clock. The water waits eight beats, then enters one square every four beats on Easy, three on Normal or two on Hard. V before play picks the level. F pours one square at once. Water that meets a closed side, a filled square, or the grid edge anywhere but the drain ends the run.

Each filled square earns 10 points. Reaching the drain adds 200 plus 5 for every square you poured early. Saves use `PP1` tapes (`Tape.write` / `Tape.replay` over 90 seeds, 3 levels, and a 600-input budget including beats and rejected-input/help markers; malformed saves fall back to `init(0)`). Reset and `R` (rematch) keep the same seed and chosen level; after a run ends, `N` advances the seed and raises the level after a win (capped at Hard) or keeps the level after a loss. In the terminal, enter `tick` (or `.`) for one beat.

## Platforms and build

`app.toml` (`id = "pipe-puzzle"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, web route `/pipe-puzzle`) declares `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/pipe-puzzle-web.wasm"`. In `game/Game.roc`, `Game.program` exports `init`, `update`, `view`, `layout`, `records` (`Record.completion` with `filled`, `pours`, and `beats` fields), `wants`, `snapshot`, and `restore`. `wants` delegates to `RocCap.beat_subscription(started(m) and m.phase == "in_progress", 500)` (`time.tick:500` once a real move starts the run, excluding rejected inputs and Help) and `game/Game.roc` defines 41 `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Click/tap a tile to rotate it (the cursor walks there), `U` undoes the last turned tile, and the button row under the board adapts to state: `[Rotate] [Undo] [Pour] [Level] [Reset]` before play starts, `[Rotate] [Undo] [Pour] [Reset] [Help]` during play, and `[Next] [Rematch] [Help]` after a win or loss. WASD/arrow keys, `X`/`U`/`F`/`V`/`R`/`N`/`H`, button labels, and case-insensitive word aliases (`rotate`, `undo`, `pour`, `level`, `rematch`, `next`, `help`, `reset`) also work as text input.
