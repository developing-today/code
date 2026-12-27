# Asteroids

A platform-agnostic Roc Asteroids arcade game built on deterministic fixed-point integer physics (zero floating-point state).
Features 16-heading integer thrust/rotation, toroidal arena wraparound (`4000x2000`), hyperspace jump (`h`), and large -> medium -> small asteroid splitting.

- Deterministic fixed-point simulation logic: `game/Game.roc` (`app.toml` declares `id = "asteroids"`, `version = "0.1.0"`, `purity = "impure"`, `permissions = ["time.tick"]`, `default_surface = "screen"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/asteroids"`; `wants` emits `{"v":1,"subscribe":["time.tick:33"],"requests":[]}`)
- `roc-world` target: `program/main.roc` (`program/build.sh`)
- `roc-web-wasm` target: `web/main.roc` (`web/build.sh` -> `web/asteroids-web.wasm`)
- `roc-stdio` target: `stdio/main.roc` (`stdio/build.sh`)
- Additional declared gateway targets in `app.toml`: `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

## Goal and flight controls

**Clear wave 5 to win**; lose all ships and the run is lost. Waves grow
from 2 to 6 large rocks and each wave's rocks fly faster; UFO saucers
(200 pts, small hunter 1000 pts) arrive from tick 180, more often on late
waves, and leave after one crossing. Rocks pay 20/50/100 pts by size,
clearing a wave from wave 2 on pays a wave bonus, and every 10000 pts
earns an extra ship (max 9).

Use A/D or Left/Right to turn, W/Up to thrust, S/Down to brake, Space or
`fire` to shoot and H/`hyperspace` to jump — 3 jumps per wave, refilled
when a wave clears. P/`pause` freezes the clock, `resume` restarts it,
`next_tick` steps once while paused (assisted, off the leaderboard),
`hint` names the nearest rock and the turn that lines you up on it,
`help` restates the goal, R/`restart` replays the seed and `next` starts
a fresh run after a win or loss. Word commands are case-insensitive and
may be bracketed (`[Fire]` = `FIRE` = `fire`), and the screen declares
state-aware `Buttons: [...]` rows whose labels are exactly those
commands, so buttons, text box and terminal all drive the same game.
Unknown or blocked commands answer with a notice instead of silence.

A host timer drives the game at a 33 ms interval. Hosts without timers
can send `tick` (or `tick N`, 1–60) to step. The angle increases
clockwise from east. Shots inherit the ship's momentum, last 22 ticks and
can wrap across the edge. Large rocks yield two medium rocks. Each medium
rock yields two small ones. Clear the field to start another wave.

See the [collision and replay design](docs/2026-12-13T01-27-32Z_feature_asteroids_flight/2026-12-13T01-27-32Z_feature_asteroids_flight.md).

## Build and test

From `pkgs/id/apps/asteroids/` inside the pinned Roc dev shell:

```sh
roc test game/main.roc      # 24 inline expect tests in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
