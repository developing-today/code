# Vector Tank

A first-person wireframe tank duel (#26066). You drive one tank against three
in a walled arena 4000 units square, with up to eight square blocks laid out
by the seed.

## The view

The top panel is what your tank sees, 41 columns wide with the horizon on the
middle row. Every mark ahead within 45 degrees either side is projected with
integer arithmetic: block corners stand as posts of `|`, wall posts every 500
units as `:`, enemy tanks as their number and shells as `*`. Nearer marks are
taller and hide farther ones.

The radar below shows the whole arena from above in cells of 250 units: `#`
blocks, `1` to `3` enemies, `*` shells and `@` you.

## A tick

Headings come in 32 steps; heading 0 points east and each step right turns
clockwise on the radar. Every action is one tick, in this order:

1. You act: turn a step, drive 50 units forward or back (if walls, blocks and
   tanks leave room), fire (eight ticks to reload) or wait.
2. Each enemy in turn. If you are within 2500 units and no block cuts the line
   between you, it attacks: it fires when within one step of aiming at you and
   loaded (14 ticks to reload), turns a step toward you, and on even ticks
   closes in while farther than 1200 units and nearly aimed. Otherwise it
   patrols: on ticks 8, 24, 40 and so on it turns to face you, and on other
   even ticks it drives forward, turning four steps right when blocked.
3. Shells, oldest first, fly 150 units in three hops of 50. A shell ends at a
   wall or block, or on the first tank other than its own that it comes
   within 90 units of. Shells last 16 ticks.
4. Reloads count down.

One shell destroys an enemy in round 1, for 100 points times the round; you can take three hits. Destroying all enemies wins the round — `c` continues into the next: fresh blocks, a repaired tank (max five hits), tougher enemy tanks (extra hit per round, capped at three), a fourth tank from round 3, and faster enemy reloads.

## Commands

- `w` (or `f`, `fwd`, `forward`), `s` (or `b`, `back`): drive.
- `a` (or `l`, `left`), `d` (or `r`, `right`): turn a step. `q`/`e`: snap-turn 45 degrees in one tick (a plain turn is 1/32 per 200 ms tick, so a full turn otherwise takes 6.4 s).
- `c` (or `continue`): after a win, start the next round.
- `x` (or `fire`): fire.
- `p` (or `P`, `pause`, `resume`): pause or resume the duel clock.
- `help` (or `?`): toggle controls help without advancing a tick.
- `.` or `wait`: let a tick pass. The host clock does this every 200 ms.
- `restart`, `new <seed>`: start again.

On the view, a click on the left third turns left and on the right third
turns right; in the middle a click above the horizon drives forward, below it
backs up and on it fires. A secondary click fires.

## Records and snapshots

`records` reports your tank and every enemy (`[id, x, y, heading, hits,
reload, attacking]`), every shell, the blocks, score, phase, the view and the
radar, with an `app_result` score. A snapshot holds the seed and the actions
so far; restoring replays them and checks the tick and score, so an edited
snapshot restores a fresh game instead.

## Platforms & Manifest

Declared in `app.toml` (`id = "vector-tank"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, web route `/vector-tank`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/vector-tank-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` subscribes to `time.tick:200` while `m.phase == "play"` and emits `{"v":1,"subscribe":[],"requests":[]}` otherwise)
- **Build scripts & tests**: `program/build.sh`, `web/build.sh`, `stdio/build.sh`, and 17 `expect` checks in `game/Game.roc`

## Tests

`roc test game/main.roc` checks the layouts, aiming helpers, the view, three
bot wins and a loss, snapshots and input. `test-web.mjs` runs the web build
against an independent model, renderer and bot.
