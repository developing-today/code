# Sundial Sprint

Stay inside a rotating 3-sector wedge of shade on a 12-sector sundial ring. Hold an unbroken perfect arc until noon (`ticks % 12 == 0`) to score a Full Noon Combo (+150).

- **A / D (CCW / CW)** adjust angular momentum (`CCW`, `HOLD`, `CW`). **S (Hold)** brakes to match a sector.
- **X / Space (Dash)** adds an extra +1 sector step in your direction (1-beat cooldown).
- Stepping into sunlight adds `+1` Heat, resets combo, and breaks `perfect_arc` for the current 12-beat arc (forfeiting the noon full combo bonus). Reaching `Heat 3/3` ends the run (`scorched`).
- Survive 24 beats (two full sundial rotations) to finish. Odd seeds reverse the sun's rotation. Snapshots use versioned `SS1` replay tapes with forgery rejection.

## Platforms and build

`app.toml` registers `id = "sundial-sprint"` for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/sundial-sprint-web.wasm"`.

From this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
