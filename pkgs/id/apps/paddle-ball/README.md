# Roc Paddle Ball world

A paddle-and-ball world program for `id`, sharing the platform in
`../../examples/roc-world`. Two paddles, four rows tall, guard the left and
right edges of a 40 by 20 court. On every host tick the ball moves one column
and one row on the diagonal and bounces off the top and bottom walls. A paddle
that meets the ball aims the return: its top half sends the ball up, its
bottom half down, so where you meet the ball is the skill. A ball that gets
past a paddle scores for the other side and is served again from the centre
toward the side that lost the point. The first side to five points wins.
Every point raises the level and quickens the tick clock from 100 ms toward a
60 ms floor; the view shows the goal, level, pace, ball direction and CPU
mode, and calls out match point and an exposed paddle in danger.

The declared button row is the command set, and the same words typed in the
text box or Quake terminal do the same thing: `[Up] [Down] [Right-Up]
[Right-Down] [CPU] [Pause] [Help] [Reset]` while playing, `[Resume]` while
paused, `[Rematch] [CPU] [Help]` when the match is over. Legacy keys also
work: `w`/`s` (or `up`/`down`, `^`/`v`, arrow keys, either case) for the left
paddle, `i`/`k` for the right one, `c` toggles a **CPU opponent** on the
right paddle for solo play (manual `i`/`k` still overrides), `p`/`pause`/
`resume` pause, `help`/`?` toggles controls help, and `reset`/`rematch`/
`next` starts a new match. `cpu on`/`solo` and `cpu off`/`versus`/`2p` pick
the mode outright, and `easy`/`normal`/`hard` set how often the CPU paddle
steps toward the ball (every 3rd tick, alternate ticks, every tick). Setup
commands work while paused and on the end screen, and a rematch **keeps**
the CPU mode and difficulty instead of silently dropping them. Unknown or
blocked commands (moving while paused or after the match, clicking off the
court) are answered with a note line saying why, never silence. A
click-classified primary pointer `release` on a court row (screen rows
1-20) moves the paddle on that half of the court to centre on it. The ball
moves on `time.tick` events, which the program subscribes to while active
and unpaused at the current pace; a bare `tick` input advances the same step
without a host clock.

It is the starter library's Pong-style witness for real-time play on the
host tick clock (#21553): the court advances only on ticks, host timestamps
never enter the state, the serve direction comes from a xorshift generator
kept in the snapshot, and the bounce direction is aimed by paddle position,
so every peer replays the same rally.

Records are published as JSON: both scores, the tick count, `paused`, `cpu`,
`difficulty`, `level`, the winner, and an `app_result` block of kind
`match`. A snapshot is fixed width: the paddles, the ball and its directions,
the scores, the ticks, then the generator state and the seed, CPU flag
(byte 62), and optional pause flag (byte 63 when paused). Legacy 62-64 byte
snapshots restore exactly as before (normal difficulty, no feedback note,
help closed); only a non-default difficulty, open help, or a pending note
grows the snapshot to 66 bytes with an explicit pause digit and a two-digit
tail packing those three, so default states snapshot byte-identically to
the legacy form. One that play could not leave (a paddle off the court, the
ball on an edge column while play goes on, both sides at five, a forged
pause flag on a finished match, or a non-canonical tail) restores a new
game.

## Manifest & Platforms

Declared in `app.toml`:

- **Identity:** `id = "paddle-ball"`, `name = "Paddle Ball"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/paddle-ball"`
- **Supported platforms (3):** `roc-world`, `roc-web-wasm`, and `roc-stdio` (`default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/paddle-ball-web.wasm"`)
- **Purity & wants:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc:447-452` `wants` emits `{"v":1,"subscribe":["time.tick:<pace_ms(model)>"],"requests":[]}` while active and unpaused, returning `{}` when `model.paused or over(model)`, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol); 49 inline `expect` checks in `game/Game.roc`)
- **Build & test:** `stdio/build.sh` delegates to `pkgs/id/scripts/build-midway.sh`, while `program/build.sh` and `web/build.sh` build `program/paddle-ball.wasm` and `web/paddle-ball-web.wasm`. From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/paddle-ball/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/paddle-ball/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paddle-ball/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paddle-ball/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio_resettable(Game.program)` via `id-midway-kit`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`wants`, `game/Game.roc:447-452`)**: emits
  `{"v":1,"subscribe":["time.tick:<pace_ms(model)>"],"requests":[]}` while
  active and unpaused (or `{}` when `model.paused or over(model)`), per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  matching `purity = "impure"` and `permissions = ["time.tick"]` in `app.toml`.

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T18:07:50Z` (`origin/main` `82fc60566434`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                               | Verified source / contract alignment                                                                                                                                                                                                                            |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "paddle-ball"`, `name = "Paddle Ball"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`                            | Matches `records` `app_id = "paddle-ball"` in [`game/Game.roc`](game/Game.roc) (`L488`) and directory `pkgs/id/apps/paddle-ball/`.                                                                                                                              |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                               | [`program/main.roc`](program/main.roc) (`L13`) binds `Game.program` (`game/Game.roc:74`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/paddle-ball.wasm`.                          |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/paddle-ball"`                                                                                                              | [`web/main.roc`](web/main.roc) (`L13`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/paddle-ball-web.wasm`.                                                         |
| `[platforms]` (targets)      | `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]` (3), `default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/paddle-ball-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L12`) binds `Inspect.stdio_resettable(Game.program)`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` contains 49 inline `expect` checks (`L604-806`). |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["time.tick"]`                                                                                                        | `wants` (`game/Game.roc:447-452`) subscribes to `time.tick:<pace_ms(model)>` while active/unpaused and returns `{}` when paused or finished, matching [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                            |
