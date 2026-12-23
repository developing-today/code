# Roc Bricks world

A one-player brick-breaker world program for `id`, sharing the pure package in
`game/Game.roc` across `roc-world`, `roc-web-wasm`, and `roc-stdio`. Four rows
of ten bricks fill rows 2-5 of a 40 by 20 court, and a six-column paddle runs
along row 19. On every host tick the ball moves one column and one row on the
diagonal, bouncing off the side walls and the top. A brick the ball runs into
breaks for 10 points and turns the ball back. The paddle sends the ball back up:
off its two left columns to the left, off its two right columns to the right,
and off its middle straight on. A ball that gets past the paddle costs one of
three lives and is served again from the paddle's centre in a direction drawn
from the seeded generator. Clearing all forty bricks wins.

## Architecture & platforms

- Pure game logic: `game/Game.roc` (exported via `game/main.roc`)
- `roc-world` target: `program/main.roc` (`program/bricks.wasm`)
- `roc-web-wasm` target: `web/main.roc` (bundle: `web/bricks-web.wasm`, web adapter route: `/bricks`)
- `roc-stdio` line target: `stdio/main.roc`
- Supported platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`
- Surface & manifest metadata: `default_surface = "text"`, `line_mode = false`, `purity = "impure"`, `permissions = ["time.tick"]`

## Controls & commands

- **Core inputs** (`game/Game.roc`): `a` and `d` move the paddle two columns, and `reset` or `RESET` restarts the game with the current seed. A pointer `move` event (or a click-classified primary `release`) centres the paddle on the pointer's column, so a mouse or a finger steers it to the exact column.
- **Ticks**: The ball moves on `time.tick` JSON events (`{"cap":"time.tick",...}`), subscribed at 100 ms via `wants`; a bare `tick` input advances the same step without a host clock.
- **Stdio session commands** (`stdio/main.roc`): `records` or `state` switches `view` to return the JSON `records` string, and `reset` re-initializes with seed `0`.

It is the starter library's Breakout-style witness for pointer precision on
the host tick clock (#21553): the paddle follows the pointer column for
column, the court advances only on ticks, and the serve direction comes from a
xorshift generator kept in the snapshot, so every peer replays the same game.

## Protocol surface (`wants`, `records`, `snapshot`)

- `wants`: `{"v":1,"subscribe":["time.tick:100"],"requests":[]}`
- `records`: JSON object with `score`, `lives`, `bricks_left`, `ticks`, and `app_result` (`app_id: "bricks"`, `result_kind: "score"`, `players: ["player"]`, `outcome`: `"in_progress"` or `"finished"`, `score`, `summary`).
- `snapshot` / `restore`: Fixed-width 102-character string encoding the paddle column (2 digits), ball column and row (2 digits each), directions (`1`/`0` for right and down), lives (1 digit), score (3 digits), ticks (10 digits, capped at `9999999999`), forty bricks (`1` standing, `0` broken), then the generator state and seed (20 digits each). Any snapshot that play could not leave (a paddle off the court, a score that does not match the broken bricks, or a ball off the court) restores a new game.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/bricks/program/main.roc
bash apps/bricks/program/build.sh
bash apps/bricks/web/build.sh
```

`program/build.sh` and `web/build.sh` source `examples/roc-toolchain.sh` and
use `ROC`, `WASM_TOOLS`, and `WASM_OPT` to compile, optimize, strip, and
validate the Wasm modules.

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's `board-games` job.
