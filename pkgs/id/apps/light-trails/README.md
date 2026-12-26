# Roc Light Trails world

A two- to four-player light-trails race for `id`, sharing the platform in
`../../examples/roc-world`. Riders race on a 40 by 20 grid, each leaving a
solid trail behind them. On every host tick every rider still in the race
moves one cell in their heading, all at once, in lockstep. A rider who runs
into a wall, any trail (their own included) or the same cell as another rider
that tick is out. The last rider left wins; if the last riders go out together
the race is a draw.

Rider A steers with `w`/`a`/`s`/`d`, B with `i`/`j`/`k`/`l`, C with
`t`/`f`/`g`/`h` and D with `up`/`left`/`down`/`right`. A turn takes effect on
the next tick, and a rider cannot turn straight back on themselves. Before the
first tick, `players 3` or `players 4` adds riders (two race by default).
`reset` starts a new race with the same riders. The riders move on
`time.tick` events, which the program subscribes to at 100 ms; a bare `tick`
input advances the same step without a host clock.

It is the starter library's Lightcycles-style witness for two- to four-player
real-time lockstep (#21553): every rider's turn lands on the same tick on
every peer, all riders move together, and host timestamps never enter the
state.

Records are published as JSON: the riders, how many are left, the tick count,
and an `app_result` block of kind `match`. A snapshot is fixed width: the
rider count, the ticks, each rider's cell, heading and next heading, the 800
grid cells, then the seed. One that play could not leave (a rider count
outside two to four, a riding rider off their own trail, or a trail of a
rider not in the race) restores a new game.

## Build and test

```sh
cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Platforms and build

Declared in `app.toml` (`id = "light-trails"`, `name = "Light Trails"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`):

- **Program & web interface**: `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/light-trails"` (WASM bundle `web/light-trails-web.wasm`)
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface**: `default_surface = "text"`, `line_mode = false`
- **Capabilities & wants**: `purity = "impure"`, `permissions = ["time.tick"]`; `game/Game.roc` returns `{"v":1,"subscribe":["time.tick:${interval(model)}"],"requests":[]}` while a race is active (100 ms on Round 1, faster on later rounds) and `{}` once finished

Build and test commands (all 47 inline `expect` tests live in `game/Game.roc` and run via `roc test game/main.roc`):

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
roc check stdio/main.roc
```
