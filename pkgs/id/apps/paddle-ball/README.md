# Roc Paddle Ball world

A two-player paddle-and-ball world program for `id`, sharing the platform in
`../../examples/roc-world`. Two paddles, four rows tall, guard the left and
right edges of a 40 by 20 court. On every host tick the ball moves one column
and one row on the diagonal and bounces off the top and bottom walls. A paddle
that meets the ball sends it back: off its top row the ball goes up, off its
bottom row down, and off its middle rows in a direction drawn from the seeded
generator. A ball that gets past a paddle scores for the other side and is
served again from the centre toward the side that lost the point. The first
side to five points wins.

Inputs are `w`/`s` (or `up`/`down`, arrow keys, buttons `[^][v]`) for
the left paddle, `i`/`k` for the right one, `c` toggles a **CPU
opponent** on the right paddle for solo play (tracks the ball on
alternate ticks while it travels right; manual `i`/`k` still
overrides), `p`/`pause`/`resume` toggles pause, `help`/`?` toggles
controls help, and `reset`. A click-classified primary pointer `release` on a
court row (screen rows 1-20) moves the paddle on that half of the court to
centre on it. The ball moves on `time.tick` events, which the program subscribes
to at 100 ms while active and unpaused (speeding up as points accrue); a bare
`tick` input advances the same step without a host clock.

It is the starter library's Pong-style witness for real-time play on the
host tick clock (#21553): the court advances only on ticks, host timestamps
never enter the state, and the serve and bounce directions come from a
xorshift generator kept in the snapshot, so every peer replays the same rally.

Records are published as JSON: both scores, the tick count, `paused`, the
winner, and an `app_result` block of kind `match`. A snapshot is fixed width:
the paddles, the ball and its directions, the scores, the ticks, then the
generator state and the seed, CPU flag (byte 62), and optional pause flag
(byte 63 when paused). One that play could not leave (a paddle off the court,
the ball on an edge column while play goes on, or both sides at five) restores
a new game.

## Platforms and targets

`app.toml` declares `id = "paddle-ball"` (`version = "0.1.0"`), `[interfaces.web]`
with `mode = "adapter"` and `route = "/paddle-ball"`,
`supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`,
`default_surface = "text"`, `line_mode = false`,
`wasm_bundle = "web/paddle-ball-web.wasm"`, `purity = "impure"`, and
`permissions = ["time.tick"]` (`wants` subscribes to `time.tick` while active
and unpaused, returning `{}` when paused or over):

- `roc-world` target: `program/main.roc` (`program/build.sh` -> `program/paddle-ball.wasm`)
- `roc-web-wasm` target: `web/main.roc` (`web/build.sh` -> `web/paddle-ball-web.wasm`)
- `roc-stdio` target: `stdio/main.roc` (note: standalone `stdio/build.sh` is not checked in yet)

## Build and test

```sh
# Run the 35 inline `expect` tests in game/Game.roc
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
