# Roc Bricks world

A one-player brick-breaker world program for `id`, sharing the platform in
`../../examples/roc-world`. Four rows of ten bricks fill rows 2-5 of a 40 by
20 court, and a six-column paddle runs along row 19. On every host tick the
ball moves one column and one row on the diagonal, bouncing off the side walls
and the top. A brick the ball runs into breaks and turns the ball back;
bricks broken without the paddle touching the ball build a combo, each worth
10 points plus 5 per combo step (capped), so long rallies in the wall pay.
The paddle sends the ball back up: off its two left columns to the left, off
its two right columns to the right, and off its middle straight on, and
resets the combo. A ball that gets past the paddle costs one of three lives
and is served again from the paddle's centre in a direction drawn from the
seeded generator.

Clearing the wall banks a level bonus (50 per level), deals a fresh wall and
raises the level; past level 1 the ball takes an extra step more and more
often (every fourth tick on level 2, up to a double step every tick from
level 5), and every third level grants an extra life (five at most).
Clearing every fifth wall (level 5, 10, ...) wins a championship: play
stops with a bonus of 100 per remaining life banked, `[Next]` continues to
the next, faster level with score and lives kept, and `[Reset]` starts a new
game. Losing the last life ends the game, and `[Next]`/`[Reset]` starts a
new game on the same seed.

The view always shows a goal line (bricks left, ball speed, championship
walls), danger feedback when the ball falls low or one life remains, a
last-event notice (wall cleared, ball lost, unknown or mistimed command),
and a declared button row - `[Left] [Right] [Pause] [Hint] [Next] [Reset]
[Help]`, narrowed to `[Resume] ...` while paused and `[Next] [Reset]
[Hint] [Help]` when finished - so the default-controls deck, text box and
Quake terminal can drive it. Button labels work exactly as declared.

Inputs are `a`/`d` (either case, or `left`/`right`) to move the paddle two
columns, `p`/`pause`/`resume` to toggle pause, `h`/`hint` to toggle a hint
naming the column the ball will reach the paddle row at if no brick deflects
it, `help`/`?` to toggle controls help, `next` after a win or loss (during
play it explains when it unlocks), and `reset`. Unknown commands answer with
a notice instead of staying silent. A pointer `move` event (or a
click-classified primary `release`) centres the paddle on the pointer's
column, so a mouse or a finger steers it to the exact column. The ball moves
on `time.tick` events, which the program subscribes to at 100 ms while active
and unpaused; a bare `tick` input advances the same step without a host
clock.

It is the starter library's Breakout-style witness for pointer precision on
the host tick clock (#21553): the paddle follows the pointer column for
column, the court advances only on ticks, and the serve direction comes from a
xorshift generator kept in the snapshot, so every peer replays the same game.

Records are published as JSON: the score, the lives, the bricks left, the
level, the best combo, the tick count, `paused`, `won`, and an `app_result`
block of kind `score` (`finished` after a championship win or the last life,
with a summary naming which). A snapshot is fixed width (`B2`, `B3` with a
trailing pause flag when paused, or `B4` with a trailing win flag and a clear
wall when won): the paddle, the ball and its directions, the lives, the
level, combo and best combo, the score, the ticks, the forty bricks, then
the generator state and the seed. Score, level and combo are capped in play
so the fixed widths always hold; help, hint and the notice line are
transient and not snapshotted. Legacy 102-digit snapshots from before levels
and combos still restore as level 1. One that play could not leave (a paddle
off the court, a clear wall without a win, a forged win flag, or a field
that would overflow) restores a new game.

## Platforms, build, and test

`app.toml` declares `id = "bricks"` (`version = "0.1.0"`, `primary_genre = "arcade"`,
`genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`,
`[interfaces.web] mode = "adapter"`, `route = "/bricks"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`
(`default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/bricks-web.wasm"`,
`purity = "impure"`, `permissions = ["time.tick"]`). `game/Game.roc` subscribes to
`time.tick:100` while active and unpaused (`{}` when paused, won, or out of lives) and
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
