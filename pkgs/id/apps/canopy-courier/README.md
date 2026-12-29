# Canopy Courier

Swing across three seed pods on fixed-length vines and release at the forward apex to reach the optional high depot (`D`, +200 bonus, Grade S) before landing at the main delivery station (`H`).

- **W / S (Pump / Brake)** adjust vine swing energy (`1..3`). Reaching energy `3` lets the pendulum reach the forward apex (`angle == 6`).
- **X / Space (Release / Grab)** detaches from the current vine or grabs the next seed pod when within range.
- **A / D (Left / Right)** micro-lean while airborne to line up a grab or landing.
- Releasing at the forward apex (`angle == 6`, `energy == 3`) launches on a high trajectory that reaches the optional high depot (`depot_reached == true`). Releasing early or off-apex follows a lower arc that misses the depot or drops to the canopy floor (`fell`).
- Odd seeds shift the high depot position. Snapshots use versioned `CCV1` replay tapes with forgery rejection.

## Platforms and build

`app.toml` registers `id = "canopy-courier"` for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/canopy-courier-web.wasm"`.

From this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
