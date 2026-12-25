# Asteroids

A platform-agnostic Roc Asteroids arcade game built on deterministic fixed-point integer physics (zero floating-point state).
Features 16-heading integer thrust/rotation, toroidal arena wraparound (`4000x2000`), hyperspace jump (`h`), and large -> medium -> small asteroid splitting.

- Deterministic fixed-point simulation logic: `game/Game.roc` (`app.toml` declares `id = "asteroids"`, `version = "0.1.0"`, `purity = "impure"`, `permissions = ["time.tick"]`, `default_surface = "screen"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/asteroids"`; `wants` emits `{"v":1,"subscribe":["time.tick:33"],"requests":[]}`)
- `roc-world` target: `program/main.roc` (`program/build.sh`)
- `roc-web-wasm` target: `web/main.roc` (`web/build.sh` -> `web/asteroids-web.wasm`)
- `roc-stdio` target: `stdio/main.roc` (`stdio/build.sh`)
- Additional declared gateway targets in `app.toml`: `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

## Flight controls

Use A and D to turn, W to accelerate, Space to fire and H to jump.
Use R to restart. A host timer drives the game at a 33 ms interval.
Hosts without timers can send `tick` for one step. The angle increases
clockwise from east. Shots inherit the ship’s momentum, last 22 ticks and
can wrap across the edge. Large rocks yield two medium rocks. Each medium
rock yields two small ones. Clear the field to start another wave.

See the [collision and replay design](docs/2026-12-13T01-27-32Z_feature_asteroids_flight/2026-12-13T01-27-32Z_feature_asteroids_flight.md).

## Build and test

From `pkgs/id/apps/asteroids/` inside the pinned Roc dev shell:

```sh
roc test game/main.roc      # 15 inline expect tests in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
