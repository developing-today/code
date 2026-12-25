# Doubling Cube Drills

Backgammon doubling cube drills targeting all eight `app.toml` platforms
(`roc-world`, `roc-web-wasm`, line-oriented `roc-stdio`, `roc-html`,
`roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`; #26258). The existing backgammon app has no cube,
so this app trains the cube decision on its own, with no checker play.

Each drill shows ten positions. Both sides have a few checkers left on
their home boards, so no gammons are possible. You are on roll with the
cube centered at 1, playing for money, and you answer one of:

- `nd`: no double.
- `dt`: double, and the opponent should take.
- `dp`: double, and the opponent should pass.

After each answer the review shows whether you were right, the exact
equities and one sentence on why: ND (play on with the cube centered), D/T
(double and take, so the opponent owns the cube at 2) and D/P (always
+1.000). One point per right answer, a streak that resets on a wrong one,
and a best streak. The drill ends after ten answers; eight or more right is
a pass.

## Equities

The bank holds 30 positions, ten of each answer, and every decision is clear
by at least 0.030 between the right answer and the next best. The equities
are exact for money play: a full search over every roll, every legal move
and every cube state (centered, owned, or held by the opponent), with both
sides choosing their best move and cube action. The bank stores them in
thousandths of a point, and the right answer follows from them. The browser
test recomputes every equity it meets with its own search.

## Deals

The seed picks ten distinct positions from the bank and their order. The
same seed always deals the same drill. `restart` deals the same drill again
and `new <seed>` deals another.

## Controls

| Surface     | Action                                                                                               |
| ----------- | ---------------------------------------------------------------------------------------------------- |
| stdio, text | `nd`, `dt`, `dp`, or `no double`, `take`, `pass` (also `double take`, `double/take`, `double pass`)  |
| stdio, text | `restart` repeats the drill; `new <seed>` deals another                                              |
| web, world  | A primary click on the answer bar (row `y` 0) answers: `x` 0 no double, 1 double/take, 2 double/pass |

The board lists points 6 to 1 from left to right with the number of
checkers on each and both pip counts. Anything else (an unknown command, a
click off the answer bar, an answer after the drill ends) leaves the state
unchanged.

## State

`snapshot` holds the seed, the answers and the score and streaks; `restore`
re-deals and replays the answers, and restores a fresh seed-zero drill if
the score or streaks disagree. `records` shows the current position without
its equities or answer, and every answered position with its equities, the
right answer and your verdict.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cube-drills/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cube-drills/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cube-drills/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cube-drills/stdio/build.sh
node pkgs/id/apps/cube-drills/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.

## Manifest metadata

Declared in `app.toml` (`id = "cube-drills"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/cube-drills"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/cube-drills-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` defines `wants = |_model| "{}"`)
- **Tests:** 27 inline `expect` tests in `game/Game.roc` (`roc test game/main.roc`)

Lane SF: `undo` replays the drill without the last answer, `next` after a finished drill deals seed+1, live points (100/right + 25/best-streak) and S/A/B/C grade, pip-race feedback line that never reveals the answer, `[Undo] [Next] [Restart]` buttons beside the answer bar.
