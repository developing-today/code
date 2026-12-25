# Twin-Stick Arena

A horde room shooter for `id`. You move and fire in two independent directions inside an 18 by 10 room, against five fixed waves that come through four doors — and, if you clear them, generated endless waves that keep growing.

## Controls

- **Move:** `q w e` / `a s d` / `z x c` for all eight directions from the keyboard (`s`/`x` stops), or `move n` through `move nw`.
- **Fire:** `7 8 9` / `4 5 6` / `1 2 3` the same way (`5`/`o` holds fire), `i`, `j`, `k` and `l` for cardinals, or `fire n` through `fire nw`.
- **Continue:** after clearing wave 5, `c`/`continue` banks an extra life (max nine) and deals generated wave 6, escalating from there.
- **Clock:** the program subscribes to `time.tick` every 50 ms. `tick` and `step N` (up to 1000) move it without a host, and `reset` starts the seed again.

Both directions stay set until you change them. You move one cell a tick and fire every third tick while a slot is free in a pool of six projectiles, each flying two cells a tick.

## Waves

| Wave | Chasers | Spinners | Spawners | Hostages |
| ---- | ------- | -------- | -------- | -------- |
| 1    | 6       | 0        | 0        | 1        |
| 2    | 8       | 2        | 0        | 2        |
| 3    | 8       | 3        | 1        | 2        |
| 4    | 10      | 4        | 1        | 3        |
| 5    | 12      | 4        | 2        | 3        |

- **Chasers** (`c`, 50 points) step toward you every third tick.
- **Spinners** (`s`, 100 points, two hits) bounce diagonally off the walls every second tick.
- **Spawners** (`S`, 250 points, three hits) stand still and release a chaser every 30 ticks, up to 20 enemies in the room.
- **Hostages** (`H`) wait on seeded cells. Reaching one scores 500 times the multiplier and raises the multiplier by one, up to five. A chaser or spinner that reaches a hostage first takes it.

Every fourth tick the next queued enemy enters through a door picked from the seed. Kills score times the multiplier, and clearing a wave adds 1000 times its number, then ten quiet ticks before the next.

You have five lives. A touch costs one, resets the multiplier and sends you back to the centre with 20 ticks of shield, while the chasers and spinners in the room fall back into the door queue. Clearing wave 5 wins; continuing deals endless generated waves (more chasers/spinners, a third spawner from wave 8).

## Determinism

Everything follows the seed and the tick count in a fixed order: doors, hostage and spawner cells, the order enemies move and which bullet hits first. A snapshot holds the seed, the clock and each change of direction with its tick, so restoring replays the game exactly, and the same seed with the same commands always gives the same snapshot.

Records are JSON with the tick, wave, phase, score, multiplier, lives, enemy, queue and hostage counts, kills, live projectiles and the player's cell, plus an `app_result` block of kind `score`. `test-web.mjs` plays a scripted pilot, a dodging pilot and random input on five seeds and checks every tick, and every snapshot, against an independent JavaScript model.

## Platforms and build

`app.toml` declares `[app]` (`id = "twinstick-arena"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/twinstick-arena"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio` with `default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/twinstick-arena-web.wasm"`, `purity = "impure"`, and `permissions = ["time.tick"]`). In `game/Game.roc`, `wants` returns `{"v":1,"subscribe":["time.tick:50"],"requests":[]}` while active and `{"v":1,"subscribe":[],"requests":[]}` once `finished(model)` is true, verified by 40 inline `expect` checks.

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
