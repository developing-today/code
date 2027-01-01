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

## Manifest Drift Audit (`app.toml`)

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, build scripts, and host ABI contracts at `origin/main` (`01a6afa194b9`):

| Manifest Field                              | Declared Value                                                                                                                           | Verified Source / Contract                                                                                                                                                                                                                                                                                                       |
| :------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `echo-bats` / `Echo Bats` / `0.1.0`                                                                                                      | [`app.toml`](app.toml) (`primary_genre = "arcade"`, `genres`: `arcade`, `action`)                                                                                                                                                                                                                                                |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                                 | [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`program/echo-bats.wasm (via `build-midway.sh`)`), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)                                                                                                                                         |
| `[interfaces.web].mode` / `route`           | `adapter` / `/echo-bats`                                                                                                                 | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (`web/echo-bats-web.wasm`), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)                                                                                                                                                                           |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`                                                                                                 | 3 supported platforms; standalone CLI via [`stdio/main.roc`](stdio/main.roc) and [`stdio/build.sh`](stdio/build.sh) (`stdio/echo-bats-stdio (via `build-midway.sh`)`), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)                                                                                               |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                                                          | Matches [`app.toml`](app.toml) and `roc-world` / `roc-stdio` adapters                                                                                                                                                                                                                                                            |
| `[platforms].purity` / `permissions`        | `impure` / `["time.tick"]`                                                                                                               | `game/Game.roc:343-346` subscribes to `"time.tick:${tempo(m)}"` (`440`/`380`/`320` ms per `tempo` at `L340-341`) while `in_progress` and active, else `"{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) |
| `[accessibility]`                           | `input_modalities = ["keypad", "pointer"]`, `timing_pressure = "adjustable"`, `colour_dependence = "none"`, `text_alternatives = "full"` | Matches [`app.toml`](app.toml) lines 25–29                                                                                                                                                                                                                                                                                       |
| Inline `expect` coverage                    | `30` inline `expect` checks in `game/Game.roc:401-457`                                                                                   | Verified statically against [`game/main.roc`](game/main.roc); **0 code-level drift**                                                                                                                                                                                                                                             |
