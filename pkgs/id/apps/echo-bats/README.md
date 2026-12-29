# Echo Bats

Reveal cave walls with short sonar pulses and steer by fading echoes. Clear all 24 rows of the cave without firing a second pulse to earn the Silent Clear bonus (+200, Grade S).

- **A / D (Left / Right)** adjust horizontal momentum (`0` left, `1` level, `2` right). **S (Hold)** levels your flight.
- **X / Space (Pulse)** emits a sonar ping (`echo = 6`), revealing cave walls (`#` -> `:` -> `.`) and glowing moths (`*`, +15 pts). Echo decays by 1 each beat until the cave goes dark (`echo == 0`).
- Firing a second pulse keeps you safe, but forfeits the single-pulse Silent Clear bonus. Hitting a cave wall ends the flight (`crashed`).
- This is a solo bounded-integer timing game. On line hosts send **tick** manually; **reset** replays the current cave and **next** (after a result) switches between even and odd cave layouts. Snapshots use versioned `EB1` replay tapes with forgery rejection.

## Platforms and build

`app.toml` registers `id = "echo-bats"` for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/echo-bats-web.wasm"`.

From this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
