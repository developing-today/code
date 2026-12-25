# Ant Colony

A deterministic ant colony for `id`. Twelve ants start at the nest on a 24 by 12 grid and forage from three food sources of 40 each, placed from the seed. A searching ant marks the way home as it walks; an ant carrying food marks the way to the food. Searching ants lean toward food trails and carrying ants toward home trails, so busy routes strengthen while unused ones fade. The score is the food stored at the nest, and the run ends when all 120 are stored.

The ants move on `time.tick` events, which the program subscribes to every 200 ms until the run ends. `tick` advances one step without a host clock, `step 50` advances up to 1000 at once, and `reset` starts again from the same seed.

The rules, each tick:

- Every trail loses 4 percent, rounded up, so a trail nobody renews fades to zero.
- Ants move in a fixed order. Each adds one deposit (1000, capped at 50000 per cell) of its own trail where it stands, then looks straight ahead, half right and half left.
- A searching ant next to food steps onto it, takes one unit and turns around. Otherwise it picks a move with chance in proportion to the food trail there plus 50.
- A carrying ant weighs the home trail plus 50, plus 600 if the move brings it closer to the nest. Reaching the nest stores the food and turns it around.
- An ant facing the edge with no move turns around.

Every value is a whole number and every random choice comes from a seeded Park-Miller generator, so the same seed always gives the same colony. A snapshot is just the seed and the tick count, and restore replays the ticks; runs stop at tick 20000 so a restore stays quick.

Records are JSON: the tick, food stored, food left, ants carrying, each food source and ant, and an `app_result` block of kind `completion` with the food stored as the score. `test-web.mjs` checks every tick of three full runs against an independent JavaScript model of the same rules.

## Platforms and manifest

Declared in `app.toml` (`id = "ant-colony-sim"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/ant-colony-sim`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/ant-colony-sim-web.wasm`), and `roc-stdio` (`stdio/main.roc`).
- **Surface & capabilities:** `default_surface = "text"`, `line_mode = false`, `purity = "impure"`, `permissions = ["time.tick"]` (`wants` subscribes to `time.tick:200` while active and clears once the run ends).
## Platforms & Capabilities

`app.toml` declares the runtime contract for `ant-colony-sim` (web adapter route `/ant-colony-sim`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = false`
- **WebAssembly bundle:** `web/ant-colony-sim-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:200"],"requests":[]}` until `over(model)` is true, then `{"v":1,"subscribe":[],"requests":[]}`.

Build each target from `pkgs/id` using `bash apps/ant-colony-sim/program/build.sh`, `bash apps/ant-colony-sim/web/build.sh`, and `bash apps/ant-colony-sim/stdio/build.sh`.
