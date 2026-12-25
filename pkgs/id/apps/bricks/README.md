# Roc Bricks world

A one-player brick-breaker world program for `id`, sharing the platform in
`../../examples/roc-world`. Four rows of ten bricks fill rows 2-5 of a 40 by
20 court, and a six-column paddle runs along row 19. On every host tick the
ball moves one column and one row on the diagonal, bouncing off the side walls
and the top. A brick the ball runs into breaks for 10 points and turns the
ball back. The paddle sends the ball back up: off its two left columns to the
left, off its two right columns to the right, and off its middle straight on.
A ball that gets past the paddle costs one of three lives and is served again
from the paddle's centre in a direction drawn from the seeded generator.
Clearing all forty bricks wins.

Inputs are `a` and `d` to move the paddle two columns, `p`/`pause`/`resume`
to toggle pause, `help`/`?` to toggle controls help, and `reset`. A pointer
`move` event (or a click-classified primary `release`) centres the paddle on
the pointer's column, so a mouse or a finger steers it to the exact column.
The ball moves on `time.tick` events, which the program subscribes to at 100
ms while active and unpaused; a bare `tick` input advances the same step
without a host clock.

It is the starter library's Breakout-style witness for pointer precision on
the host tick clock (#21553): the paddle follows the pointer column for
column, the court advances only on ticks, and the serve direction comes from a
xorshift generator kept in the snapshot, so every peer replays the same game.

Records are published as JSON: the score, the lives, the bricks left, the
tick count, `paused`, and an `app_result` block of kind `score`. A snapshot is
fixed width (`B2`, or `B3` with a trailing pause flag when paused): the paddle,
the ball and its directions, the lives, the score, the ticks, the forty bricks,
then the generator state and the seed. One that play could not leave (a paddle
off the court, a score that does not match the broken bricks, or a ball off the
court) restores a new game.

## Platforms, build, and test

`app.toml` declares `id = "bricks"` (`version = "0.1.0"`, `primary_genre = "arcade"`,
`genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`,
`[interfaces.web] mode = "adapter"`, `route = "/bricks"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`
(`default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/bricks-web.wasm"`,
`purity = "impure"`, `permissions = ["time.tick"]`). `game/Game.roc` subscribes to
`time.tick:100` while active and unpaused (`{}` when paused or out of lives) and
contains inline `expect` tests (`stdio/main.roc` is present; a standalone
`stdio/build.sh` script is not checked in yet).

```sh
# Unit tests (game/Game.roc via game/main.roc)
roc test game/main.roc

# roc-world module (program/bricks.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/bricks-web.wasm)
bash web/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.
