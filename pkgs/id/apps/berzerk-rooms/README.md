# Berzerk Rooms

Get yourself (`@`) out of three robot rooms in a row. Each room is ringed by a live wall (`#`) with a door in the middle of each side; the door you came in by is sealed. W, A, S and D choose a step and X a shot the way you last faced, for the next beat, and the last key before a beat counts. Touching a wall, a robot (`R`) or Otto (`O`) ends the run. Leave by any open door; out of the third room you win.

On each beat you act first, then the robots, then every shot in flight, then Otto. Your shot (`*`) flies two cells a beat and you can have one in the air; robot shots (`!`) fly one. A shot that meets a wall turns back once and is gone at the second wall, so a careless shot can come back at you. Any shot kills the first robot or player it meets. A robot in line with you and with a clear view fires if fewer robot shots than the level number are in flight; otherwise it walks straight at you, along the longer gap first, and dies if that walks it into a wall or another robot.

Robots act every third beat on Easy, every second on Normal and two beats in three on Hard. After 60, 45 or 30 beats in a room Otto comes in through your door and walks straight at you, through walls; he cannot be shot. V before play picks the level. Rooms, their wall arms and where the robots stand come from a stream seeded by the run, so the same inputs always replay the same run.

Every robot you get rid of earns 50 points, leaving a room with no robots left adds 100, and getting out of the third room adds 500. The first key starts the beat, one every 250 ms; in the terminal, enter `tick` for one beat. Saves replay at most 1000 inputs, beats included.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `berzerk-rooms` (`id = "berzerk-rooms"`, `name = "Berzerk Rooms"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "maze"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/berzerk-rooms"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `wasm_bundle = "web/berzerk-rooms-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 250)`, subscribing to `time.tick:250` after the first input while `m.phase == "in_progress"` and not paused (26 inline `expect` checks in `game/Game.roc`).

Build each target from `pkgs/id` using `bash apps/berzerk-rooms/program/build.sh`, `bash apps/berzerk-rooms/web/build.sh`, and `bash apps/berzerk-rooms/stdio/build.sh`.
