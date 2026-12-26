# Pinball Table

One pinball table in fixed-point physics (#26006): two flippers, three
bumpers, three rollover lanes, a ramp and a lock hole that starts multiball.

## The table

| Glyph       | Meaning                                         |
| ----------- | ----------------------------------------------- |
| `#`         | walls, guides and the plunger lane on the right |
| `^` / `*`   | a rollover lane, unlit or lit                   |
| `O`         | a bumper                                        |
| `R`         | the ramp mouth                                  |
| `U`         | the lock hole                                   |
| `\` `-` `/` | the flippers, at rest, level or raised          |
| `o`         | a ball                                          |

The table is 2000 by 3200 units, shown in cells of 100. Physics runs in
sixteenths of a unit, so every position and speed is an integer, and the same
seed and inputs always replay the same game. The seed only sets the small
sideways spin each ball leaves the plunger with.

## Physics

A tick is four substeps. In each, a held flipper rises a fifth of its swing
(a released one falls), and then every ball in play, in order:

1. gains 3 of downward speed and moves; speeds are capped at 608 per axis;
2. bounces off the walls, the left flipper, the right flipper and the bumpers,
   keeping half its speed into the surface. Contact is a circle (the ball,
   radius 640) against the nearest point of a segment; the normal comes from
   an integer square root. A flipper that rose this substep with the ball on
   top adds 120 to 420 of speed, more toward its tip. A bumper adds 200;
3. lights the rollover lane it is over;
4. takes the ramp if it is moving up faster than 160 through the ramp mouth,
   coming out at the top left;
5. falls into the lock hole, or drains past the flippers.

Balls pass through each other.

## Scoring

Bumpers score 100, a lane 50, all three lanes 1000 (and the multiplier goes
up by one, to at most 5), the ramp 500, each times the multiplier. The first
ball to lock is held and the next ball is served free; the second lock sends
both locked balls back out at once. When the last ball in play drains you
lose a ball and the multiplier. Three balls make a game.

## Commands

- `launch <1-9>` (or just `launch` for 9): plunge the waiting ball.
- `l`, `r`, `b` (or `left`, `right`, `both`): hold flippers for one tick.
- `.` or `wait`: a tick with no flippers held. The host clock ticks every
  50 ms while a ball is in play.
- `restart`, `new <seed>`: start again.

While a ball waits, a click launches it at full power. In play, a click on
the left half of the table holds the left flipper and on the right half the
right one; a secondary click holds both.

## Records and snapshots

`records` reports every ball (`[id, x, y, vx, vy]` in sixteenths), the
flippers' positions (0 at rest to 4 raised), lanes, multiplier, locks, balls
left, score, phase and the table row by row, with an `app_result` score. A
snapshot holds the seed and the actions so far; restoring replays them and
checks the tick and score, so an edited snapshot restores a fresh game.

## Platforms & Manifest

Declared in `app.toml` (`id = "pinball-table"`, `name = "Pinball Table"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/pinball-table`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/pinball-table-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` subscribes to `time.tick:50` while `m.phase == "play"` and emits `{}` otherwise)
- **Build scripts & tests**: `program/build.sh`, `web/build.sh`, `stdio/build.sh`, `test-web.mjs`, and 27 `expect` checks in `game/Game.roc`

## Tests

`roc test game/main.roc` checks the arithmetic, the table, a launch, the
ramp, a lane bonus, a bumper, the flippers, multiball, two whole bot games,
snapshots and input. `test-web.mjs` runs the web build against an
independent fixed-point model, renderer and bot.

Nudge with N (or the [Nudge] button): it shoves the ball sideways, but the third nudge on one ball tilts the table and kills the flippers until it drains. Extra ball at 5000. Buttons under the table: [Launch] [Left] [Both] [Right] [Nudge].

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
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
