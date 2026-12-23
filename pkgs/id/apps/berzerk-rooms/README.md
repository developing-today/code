# Berzerk Rooms

Get yourself (`@`) out of three robot rooms in a row. Each room is ringed by a live wall (`#`) with a door in the middle of each side; the door you came in by is sealed. W, A, S and D choose a step and X a shot the way you last faced, for the next beat, and the last key before a beat counts. Touching a wall, a robot (`R`) or Otto (`O`) ends the run. Leave by any open door; out of the third room you win.

On each beat you act first, then the robots, then every shot in flight, then Otto. Your shot (`*`) flies two cells a beat and you can have one in the air; robot shots (`!`) fly one. A shot that meets a wall turns back once and is gone at the second wall, so a careless shot can come back at you. Any shot kills the first robot or player it meets. A robot in line with you and with a clear view fires if fewer robot shots than the level number are in flight; otherwise it walks straight at you, along the longer gap first, and dies if that walks it into a wall or another robot.

Robots act every third beat on Easy, every second on Normal and two beats in three on Hard. After 60, 45 or 30 beats in a room Otto comes in through your door and walks straight at you, through walls; he cannot be shot. V before play picks the level (default Normal). Rooms, their wall arms and where the robots stand come from a stream seeded by the run, so the same inputs always replay the same run.

Every robot you get rid of earns 50 points, leaving a room with no robots left adds 100, and getting out of the third room adds 500. The first key starts the beat, one every 250 ms; in the terminal, enter `tick` for one beat. Runs also end as a loss at 600 beats (`max_beats`) or 1000 recorded inputs (`max_path`, beats included).

## Manifest and hosts

Declared in [`app.toml`](app.toml):

- **App ID / version**: `berzerk-rooms` (`0.1.0`)
- **Web route**: `/berzerk-rooms` (`mode = "adapter"`, `wasm_bundle = "web/berzerk-rooms-web.wasm"`)
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`)
- **Purity and permissions**: `purity = "impure"`, `permissions = ["time.tick"]`

## Commands and host contract

- **Gameplay**: `w`, `a`, `s`, `d` (queue step), `x` (queue shot in current facing), `v` (cycle Easy / Normal / Hard before the first input), `tick` (or host `time.tick` beat event via `RocCap.is_beat`), `reset` (reinitialize the current seed at Normal difficulty).
- **Stdio inspection**: `records` in `stdio/main.roc` switches the view to `Game.program.records` JSON until the next input line.
- **Capabilities (`wants`)**: Calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 250)` — subscribes to `time.tick:250` only after the first input while `phase == "in_progress"`.
- **Records (`records`)**: Emits JSON with `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `kills`, `rooms`, `beats`, and `app_result` (`app_id: "berzerk-rooms"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, and `summary`).
- **Snapshots (`snapshot` / `restore`)**: Encodes `BR1<seed+10><difficulty><path>` (6 to 1006 bytes, `seed` in `0..89`, `.` marks each beat in `path`). `restore` replays the tape and requires exact round-trip equality with `snapshot`, falling back to `init(0)` on invalid input.

## Build and test

Run from `pkgs/id/apps/berzerk-rooms` in the pinned ID build environment (21 `expect` tests in `game/Game.roc`):

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
