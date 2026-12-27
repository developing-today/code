# Maze Race

Race a solver ghost (`G`) through a seeded perfect maze. Collect every key (`k`), then stand on the door in the bottom-right corner before the ghost gets there. The door shows `D` while keys are missing and `E` once it is open.

WASD, the arrow keys, or the on-screen `[Up] [Down] [Left] [Right]` buttons move you (`@`) one cell; word and capital aliases (`Up`, `ArrowUp`, `W`, `↑`, …) all work and record as the same tape tokens. The ghost starts with you in the top-left cell and walks the shortest route to each key in turn and then to the door, one cell every few beats; it never takes a wrong turn. Your first move (or wall-bump) starts the clock, one beat every 300 ms; in the terminal, enter `tick` for one beat. Every step and every bump costs a beat, so the ghost advances on your inputs as well as on the clock.

The status lines keep the race live: keys found, the ghost's steps from the door, your optimal steps to finish (best key order included), the beats until the ghost is home, and the slack between them — with warnings when the race is close or you fall behind pace, when you reach a still-locked door, and when a key is found. `H` (or `[Hint]`) toggles a hint naming the next step on an optimal route; toggling it before play neither starts the clock nor locks the level picker.

V (or `[Level]`) before play picks the level: Easy is 7 by 5 cells with one key and a ghost step every 3 beats, Normal 9 by 7 with two keys and a step every 2 beats, and Hard 11 by 9 with three keys and a step every beat. The maze is carved by a depth-first backtracker from the seed, so there is exactly one route between any two cells, and the same seed always gives the same maze, keys and ghost. `R` (or `[Restart]`) restarts the same seed at the same level, mid-race or after the finish; `N` (or `[Next]`) moves to the next seed (wrapping after 89) keeping the level, so a win or loss always leads somewhere.

A win scores 1000 plus 10 for every step the ghost still had to go (the live win bonus is shown while racing); otherwise each key found is worth 100, and every wall-bump costs 5 points, win or lose. Saves hold the seed, the level and every accepted input, beats and hint toggles included, at most 1200, and restore replays them; older saves without hint toggles restore with the hint off.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `maze-race` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/maze-race"`; 16 inline `expect` checks in `game/Game.roc`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/maze-race-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(m.beat > 0 and m.phase == "in_progress", 300)`, subscribing to `time.tick:300` after the first move or bump while `m.phase == "in_progress"` (a pre-play hint toggle does not start the clock).

Build each target from `pkgs/id` using `bash apps/maze-race/program/build.sh`, `bash apps/maze-race/web/build.sh`, and `bash apps/maze-race/stdio/build.sh`.
