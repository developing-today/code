# Bomber Arena

Duel the computer rival (`R`) in an 11 by 9 arena. Solid walls (`#`) stand on the border and on every second cell inside it; soft blocks (`+`) fill much of the rest. W, A, S and D choose a step and X a bomb for the next beat, and the last key before a beat counts. Both sides act on every beat at once: bombs are dropped first, then both step.

A bomb (`o`) bursts on the third beat after it lands, in a cross as far as its reach: each arm stops at a wall and at the first soft block, which it breaks. Broken blocks can leave an extra bomb (`b`), letting you have one more bomb down at a time, or an extra cell of reach (`r`). A burst sets off any other bomb it reaches on the same beat. Catch the rival in a blast (`*`) to win; get caught yourself, or last 300 beats without a win, and you lose.

The rival runs from any blast line it stands in, drops a bomb when you are in its line or it is next to a soft block, but only when a safe cell is close enough to reach in time, and otherwise walks towards you or the nearest soft block. It acts on every beat on Hard, two beats in three on Normal and every other beat on Easy. V before play picks the level. The arena and what each block hides come from a stream seeded by the run, so the same inputs always replay the same duel.

Each broken block earns 10 points and catching the rival adds 500. The first key starts the beat, one every 250 ms; in the terminal, enter `tick` for one beat. Saves replay at most 1000 inputs, beats included.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `bomber-arena` (`id = "bomber-arena"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/bomber-arena"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `wasm_bundle = "web/bomber-arena-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !(paused(m)), 250)`, subscribing to `time.tick:250` after the first input while `m.phase == "in_progress"` and not paused (22 inline `expect` checks in `game/Game.roc`).

Build each target from `pkgs/id` using `bash apps/bomber-arena/program/build.sh`, `bash apps/bomber-arena/web/build.sh`, and `bash apps/bomber-arena/stdio/build.sh`.
