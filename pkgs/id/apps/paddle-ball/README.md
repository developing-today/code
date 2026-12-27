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

## Platforms and targets

`app.toml` declares `id = "paddle-ball"` (`name = "Paddle Ball"`, `version = "0.1.0"`,
`primary_genre = "arcade"`, `genres = ["arcade", "action"]`),
`[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web]`
with `mode = "adapter"` and `route = "/paddle-ball"`,
`supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`,
`default_surface = "text"`, `line_mode = false`,
`wasm_bundle = "web/paddle-ball-web.wasm"`, `purity = "impure"`, and
`permissions = ["time.tick"]` (`game/Game.roc:448` `wants` subscribes to
`time.tick:<pace_ms(model)>` while active and unpaused, returning `{}` when
paused or over):

- `roc-world` target: `program/main.roc` (`program/build.sh` -> `program/paddle-ball.wasm`)
- `roc-web-wasm` target: `web/main.roc` (`web/build.sh` -> `web/paddle-ball-web.wasm`)
- `roc-stdio` target: `stdio/main.roc` (`stdio/build.sh` delegates to `pkgs/id/scripts/build-midway.sh`)

## Build and test

```sh
# Run the 49 inline `expect` tests in game/Game.roc
roc test game/main.roc

cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

For the web bundle (`web/paddle-ball-web.wasm`):

```sh
cd web
ROC=/path/to/roc ./build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.
