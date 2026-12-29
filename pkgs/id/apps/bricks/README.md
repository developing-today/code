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
the next, faster level with score and lives kept and the mode escalated
(extra ball steps sooner, from level 1 in a fresh escalated game), and
`[Reset]` starts an escalated new game. Losing the last life ends the
game, and `[Next]`/`[Reset]` starts an eased new game (four lives, a
slower ball, grade capped at C) on an advanced seed, so no replay is
identical. `[Quit]` forfeits at any point (grade F, then the same eased
restart), and a mid-game `[Reset]` counts as a forfeit; resetting a
fresh, untouched game is free. Hint debt (below) is carried through
every restart.

The view always shows `SCORE:`/`GRADE:` (score, grade, lives, level,
bricks, hint debt, mode), a `GOAL:` line (bricks left, ball speed,
championship walls), `DANGER:` feedback when the ball falls low or one
life remains (without leaking the exact landing column), a last-event
notice, and a state-aware declared button row - `Buttons: [Left] [Right]
[Pause] [Hint] [Quit] [Reset] [Help]` in play, `Buttons: [Resume] [Quit]
[Reset] [Help]` while paused, and `Buttons: [Next] [Reset] [Help]` when
finished, with no dead buttons - so the default-controls deck, text box
and Quake terminal can drive it. Button labels work exactly as declared.

Inputs are `a`/`d` (either case, or `left`/`right`) to move the paddle two
columns, `p`/`pause`/`resume` for pause, `h`/`hint` to buy a one-look hint
naming the column the ball will reach the paddle row at if no brick deflects
it, `help`/`?` to toggle controls help, `next` after a win or loss, `quit`/
`q` to forfeit, and `reset`. The hint costs 25 points, paid from score or
as debt that future gains repay before reaching the score; it expires on
the next tick or move, cannot be bought while paused or finished, and the
debt survives reset, quit and snapshot restore. Junk and mistimed commands
(including empty input, strings merely containing `time.tick`, unknown JSON
events, and pointer events missing a court column) answer `ERROR: ...` with
zero state change; the host tick token itself is a silent no-op while paused
or finished. A pointer `move` event (or a click-classified primary
`release`) with an in-court column centres the paddle on it, so a mouse or a
finger steers it to the exact column. The ball moves on `time.tick` events,
which the program subscribes to at 100 ms while active and unpaused; a bare
`tick` input advances the same step without a host clock.

It is the starter library's Breakout-style witness for pointer precision on
the host tick clock (#21553): the paddle follows the pointer column for
column, the court advances only on ticks, and the serve direction comes from a
xorshift generator kept in the snapshot, so every peer replays the same game.

Records are published as JSON: the score, the lives, the bricks left, the
level, the best combo, the tick count, `paused`, `won`, `grade`,
`hint_debt`, `mode` (`normal`/`eased`/`escalated`), `forfeited`, and an
`app_result` block of kind `score` (`finished` after a championship win,
the last life, or a forfeit, with a summary naming which). A snapshot is
fixed width (`B2`, `B3` with a trailing pause flag when paused, or `B4`
with a trailing win flag and a clear wall when won): the paddle, the ball
and its directions, the lives, the level, combo and best combo, the score,
the ticks, the forty bricks, then the generator state and the seed. A
state with hint debt, an eased/escalated mode or a forfeit uses the
additive `B5` form (the same body plus pause/win/forfeit flags, the mode
digit and four debt digits), so plain states - a fresh game included -
keep their old byte-identical form. Score, level, combo and debt are
capped in play so the fixed widths always hold; help, the bought hint
itself and the notice line are transient and not snapshotted. Legacy
102-digit snapshots from before levels and combos still restore as level

1. One that play could not leave (a non-digit field, a paddle off the
   court, a clear wall without a win, forged flags, score/level/lives beyond
   what the tick count and level could have earned, hint debt beside a
   positive score, or a field that would overflow) restores a new game.

## Platforms, build, and test

`app.toml` declares `id = "bricks"`, `name = "Bricks"` (`version = "0.1.0"`,
`primary_genre = "arcade"`, `genres = ["arcade", "action"]`,
`[program] kind = "roc-world"`, `source = "program/"`,
`[interfaces.web] mode = "adapter"`, `route = "/bricks"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`
(`default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/bricks-web.wasm"`,
`purity = "impure"`, `permissions = ["time.tick"]`). `game/Game.roc:574` (`wants`)
subscribes to `time.tick:100` while active and unpaused (`{}` when paused, won, or
out of lives) and contains 66 inline `expect` tests (`program/build.sh` and
`web/build.sh` are standalone Wasm build scripts, while `stdio/build.sh` delegates
to `pkgs/id/scripts/build-midway.sh`).

```sh
# Unit tests (game/Game.roc via game/main.roc)
roc test game/main.roc

# roc-world module (program/bricks.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/bricks-web.wasm)
bash web/build.sh

# roc-stdio binary
bash stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Host ABI & Platform Contracts

Follows the [`roc-world` Host ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` Browser ABI](../../examples/roc-web-wasm/ABI.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md):

- **`program/main.roc` (`roc-world`):** Binds `../../../examples/roc-world/platform.roc` with `program = Game.program` (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`; `game/Game.roc:83`).
- **`web/main.roc` (`roc-web-wasm`):** Binds `../../../examples/roc-web-wasm/platform.roc` (import-free `web_*` contract) with `program = Game.program`; built by `web/build.sh` to `web/bricks-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`):** Binds `../../../examples/roc-stdio/platform.roc` and `../../../packages/id-midway-kit/package.roc` with `program = Inspect.stdio_resettable(Game.program)`.
- **ABI Callbacks & Capabilities:** `wants` (`game/Game.roc:574-579`) returns `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` while active and unpaused (and `"{}"` when paused or over), matching `app.toml` `purity = "impure"` and `permissions = ["time.tick"]`; `layout` (`game/Game.roc:583`) delegates to `view(model)`; `records` (`game/Game.roc:586`), `snapshot` (`game/Game.roc:642`), and `restore` (`game/Game.roc:671`) implement the JSON record and fixed-width snapshot hooks.
