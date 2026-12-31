# Twin-Stick Arena

A horde room shooter for `id`. You move and fire in two independent directions inside an 18 by 10 room, against five fixed waves that come through four doors — and, if you clear them, generated endless waves that keep growing.

**Goal:** clear all five waves without spending all five lives. Rescue hostages to raise your score multiplier, kill everything in the room and in the door queue to clear a wave, and do not let a chaser, spinner or spawner touch you. The view always shows `GOAL:`, `DANGER:` and `SCORE:` lines, both stick directions, your shield, the last event, and a state-aware `Buttons:` row.

## Controls

Every button label is itself a command, verbatim — `Move Up`, `MOVE-UP`, `[Move Up]` and `move up` are the same thing, whether tapped, typed in the text box, or sent from the Quake terminal:

```
Buttons: Move NW | Move Up | Move NE | Move Left | Stop | Move Right | Move SW | Move Down | Move SE
Buttons: Fire NW | Fire Up | Fire NE | Fire Left | Hold Fire | Fire Right | Fire SW | Fire Down | Fire SE | Tick | Hint | Pause | Retry | Help
```

The row changes with the state: `Next` appears between waves, `Resume` replaces `Pause` (and `Tick` disappears) while paused, a win offers `Continue | Retry | Hint | Help`, game over offers `Retry | Hint | Help`, and `Hint` disappears once its cap is spent. Every label shown works in the state it is shown in.

- **Move:** the move buttons, bare words (`up`, `down`, `left`, `right`, `north`, `south-east`, …), `move`/`go`/`walk`/`run`/`step <dir>`, or `q w e` / `a s d` / `z x c` for all eight directions from the keyboard. Note `s` and `x` stop — south is `Move Down`, `down` or `move s`. `Stop`/`stop`/`halt` also stops.
- **Fire:** the fire buttons, `fire`/`shoot`/`aim <dir>`, or `7 8 9` / `4 5 6` / `1 2 3` the same way, with `i`, `j`, `k` and `l` for cardinals. `Hold Fire`, `hold fire`, `5` and `o` stop firing.
- **Pause/Resume:** `Pause` freezes the host clock (you can still set both sticks, then `Resume`). **Hint** gives advice for the current position but is capped at 12 per lineage and costs 250 points, paid from score on hand and then from future gains as debt — **Retry** neither refills hints nor forgives the debt, and restoring a snapshot preserves both. **Help** (or `?`) lists the rules and scoring, and an unknown command is a loud `ERROR:` that changes nothing.
- **Next:** between waves, `Next`/`skip` skips the ten-tick intermission. After a win, `Next` or `Continue` banks an extra life (max nine) and deals generated wave 6, escalating from there. `Continue` before a win explains that it is locked.
- **Retry:** `Retry`/`restart`/`reset`/`again` restarts the same seed at any time, including after a win or game over (hint count and hint debt carry over).
- **Clock:** the program subscribes to `time.tick` every 50 ms while playing. `tick`/`wait` and `step N` (up to 1000) move it without a host; while paused they report `paused` and advance nothing.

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
- **Spawners** (`S`, 250 points, three hits) stand still and release a chaser every 30 ticks, up to 20 enemies in the room and at most twelve chasers per spawner — farming one cannot stall a wave or inflate the score forever; eventually it must be killed to clear the wave.
- **Hostages** (`H`) wait on seeded cells. Reaching one scores 500 times the multiplier and raises the multiplier by one, up to five. A chaser or spinner that reaches a hostage first takes it.

Every fourth tick the next queued enemy enters through a door (`+`) picked from the seed. Kills and rescues score times the multiplier, and clearing a wave adds 1000 times its number, then ten quiet ticks before the next (the view previews the next wave's composition). The view warns when an enemy is beside or closing on you, when a hostage is threatened, when a spawner is breeding, and on your last life; a notice line names the last kill, rescue, hostage loss, death, wave clear, win or game over.

You have five lives. A touch costs one, resets the multiplier and sends you back to the centre with 20 ticks of shield, while the chasers and spinners in the room fall back into the door queue. Clearing wave 5 wins; continuing deals endless generated waves (more chasers/spinners, a third spawner from wave 8, growth capped at 30 chasers / 12 spinners / 4 spawners so placement always finishes). Final grades: **F** under 4000, **E** 4000, **D** 10000, **C** 20000, **B** 28000, **A** 36000, **S** 45000 — the five wave bonuses alone pay 15000, so a bare win is around a C and rescues kept at a high multiplier earn the S.

## Determinism

Everything follows the seed and the tick count in a fixed order: doors, hostage and spawner cells, the order enemies move and which bullet hits first. A snapshot (`twinstick-arena v1 <seed> <ticks> <log>`) holds the seed, the clock and each change of direction, pause/resume and continue with its tick, so restoring replays the game exactly — including restoring a paused game paused — and the same seed with the same commands always gives the same snapshot. Legacy v1 snapshots without pause entries restore exactly as before, and a game that never took a hint snapshots byte-identically; hint state is an additive suffix (`<hints> <debt> <paid>`) only. Forged snapshots are bounded (tick/log caps, hint suffix within the cap and cost, paid no more than the replayed gross score) and a forged hint outcome without a paid hint is dropped.

Records are JSON with the tick, wave, phase, score, multiplier, lives, enemy, queue and hostage counts, kills, hints used, hint debt, live projectiles and the player's cell, plus an `app_result` block of kind `score`. The inline `expect` checks include button-only play to a win and to a loss, every button label parsing in the state it is shown, hint cap/debt surviving retry and restore, loud junk-input errors, pause/resume, the spawner birth cap, and snapshot round-trips (including a full winning game and a paused game).

## Platforms and build

`app.toml` declares `[app]` (`id = "twinstick-arena"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/twinstick-arena"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio` with `default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/twinstick-arena-web.wasm"`, `purity = "impure"`, and `permissions = ["time.tick"]`). In `game/Game.roc`, `wants` returns `{"v":1,"subscribe":["time.tick:50"],"requests":[]}` while active and `{}` once the game is finished or paused, verified by 59 inline `expect` checks.

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test game/main.roc
roc check program/main.roc
roc check web/main.roc
roc check stdio/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
python3 -I ../../scripts/roc_app_census.py --check --app twinstick-arena
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio_status(Game.program, ...)` via `id-midway-kit`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:974-975` returns `"{}"` when
  `finished(model) or model.paused` and `"{\"v\":1,\"subscribe\":[\"time.tick:50\"],\"requests\":[]}"`
  while active (50 ms `time.tick` subscription per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  matching `app.toml` (`purity = "impure"`, `permissions = ["time.tick"]`;
  `Game.program` at `game/Game.roc:79`, 59 inline `expect` checks).

## Scheduled CI coverage

Automated CI verification and scheduled checks for `pkgs/id/` apps are cataloged in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) and enforced by [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml).
