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
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 250)`, subscribing to `time.tick:250` after the first input while `m.phase == "in_progress"` and not paused (27 inline `expect` checks in `game/Game.roc`).

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/berzerk-rooms/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/berzerk-rooms/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/berzerk-rooms/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/berzerk-rooms/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:54`) targeting the Wasm32
  8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, bundle `web/berzerk-rooms-web.wasm`) targeting the Web Wasm
  ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via `id-midway-kit`) targeting the native
  `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`),
  driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:401` calls
  `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 250)`,
  subscribing to `time.tick:250` while active, matching `purity = "impure"` and
  `permissions = ["time.tick"]` in `app.toml` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (27 inline `expect` checks in `game/Game.roc`, including `wants` assertions
  at lines 543 and 559).

### Manifest (app.toml) Audit

- **Audit run:** `2027-01-02T03:56:22Z` / `2027-01-01T21:56:22-06:00` (`base_sha` `1d0b47d2e32e6f6cc71358217880fc37e88d284f`; model: `Gemini (executing runtime exposes only the generic model name Gemini)`)
- **Manifest (`app.toml`, parsed via `tomllib.loads`):** `id = "berzerk-rooms"`, `name = "Berzerk Rooms"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "maze"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/berzerk-rooms"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/berzerk-rooms-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Source & entrypoint parity (`game/Game.roc`, 572 lines):** `program` (`L54`), `wants` (`L400-401`, `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 250)`), `layout` (`L454-455`), `records` (`L457-462`, `"app_id":"berzerk-rooms"`), `snapshot` (`L478-479`, `BR1`), `restore` (`L481-482`), `27` inline `expect` checks (including `wants` assertions at `L543` and `L559`). Platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc` with `Inspect.stdio(Game.program)`) and zero-arg Midway build wrappers (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) all match.
- **Drift status:** Zero manifest/source drift; fixed stale README `expect` count (`26` -> `27`) and `wants` assertion line refs (`540`/`556` -> `543`/`559`).
