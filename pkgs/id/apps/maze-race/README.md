# Maze Race

Race a solver ghost (`G`) through a seeded perfect maze. Collect every key (`k`), then stand on the door in the bottom-right corner before the ghost gets there. The door shows `D` while keys are missing and `E` once it is open.

WASD moves you (`@`) one cell. The ghost starts with you in the top-left cell and walks the shortest route to each key in turn and then to the door, one cell every few beats; it never takes a wrong turn. Your first move starts the clock, one beat every 300 ms; in the terminal, enter `tick` for one beat.

V before play picks the level: Easy is 7 by 5 cells with one key and a ghost step every 3 beats, Normal 9 by 7 with two keys and a step every 2 beats, and Hard 11 by 9 with three keys and a step every beat. The maze is carved by a depth-first backtracker from the seed, so there is exactly one route between any two cells, and the same seed always gives the same maze, keys and ghost.

A win scores 1000 plus 10 for every step the ghost still had to go; otherwise each key found is worth 100. Saves hold the seed, the level and every accepted input, beats included, at most 1200, and restore replays them.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `maze-race` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/maze-race"`; 16 inline `expect` checks in `game/Game.roc`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/maze-race-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 300)`, subscribing to `time.tick:300` after the first input while `m.phase == "in_progress"`.

Build each target from `pkgs/id` using `bash apps/maze-race/program/build.sh`, `bash apps/maze-race/web/build.sh`, and `bash apps/maze-race/stdio/build.sh`.
