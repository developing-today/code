# Traffic Jam

A deterministic single-player sliding-vehicle puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26206).

Slide the red car `X` out of a gridlocked 6x6 lot through the gate on the
right edge of row 3. Every vehicle is two or three cells long and slides
only along its own axis: horizontal vehicles move left or right, vertical
ones up or down. One slide is one move, however many cells it covers, as
long as every cell it passes through is empty and it stays on the lot.

## Episodes and seeds

There are eight original lots, graded by par (the fewest moves that clear
them): two beginner (par 3 and 6), two intermediate (9 and 12), two
advanced (15 and 17) and two expert (21 and 23). `init(seed)` starts on
episode `seed mod 8 + 1`; `episode <k>` switches at any time and
`new <seed>` starts over with no best scores. The Roc tests replay a
par-length solution for every lot, and the browser test checks each par
with an independent breadth-first solver.

## Controls

| Surface     | Action                                                                                            |
| ----------- | ------------------------------------------------------------------------------------------------- |
| stdio, text | `<car><u                                                                                          | d   | l   | r>[cells]`, such as `Bl2`or`xr4`; also `b left 2`or`c up` (one cell) |
| stdio, text | `select <car>` marks a vehicle; `undo` takes back the last move; `restart` lays the lot out again |
| stdio, text | `episode <1-8>` switches lot; `new <seed>` starts over                                            |
| web, world  | Click a vehicle to select it, then click an empty cell in line with it to slide it there.         |

Pointer `x` is the column and `y` the row. A slide that crosses the
vehicle's axis, runs into another vehicle or leaves the lot, an unknown
vehicle, nothing to undo, or a move after the lot is cleared leaves the
state unchanged. The view draws the lot with `.` for empty cells and a
letter per vehicle, marks the gate with `=> EXIT`, and shows the move
count, par and the best for each episode.

## State

`snapshot` encodes a JSON object (`version: 1`) holding the seed and the
history of every slide, selection, undo, restart and episode change, each
in its canonical form (a slide is always recorded as `Bl2`), alongside
`episode`, `moves`, `cars`, and `won` as replay checks; `restore` replays
it from the seed and restores a fresh seed-zero game (`init(0)`) if any
command does not apply, is not canonical, or the board disagrees. `records`
shows the whole lot, each vehicle's position, length and axis, the
selection, par, the counters and the best scores; Traffic Jam has no hidden
information.

## Platforms and capabilities

Declared in `app.toml`:

- Route: `/traffic-jam` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/traffic-jam-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/traffic-jam/game/main.roc   # 30 expect checks in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-jam/program/build.sh   # builds program/traffic-jam.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-jam/web/build.sh       # builds web/traffic-jam-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-jam/stdio/build.sh     # builds stdio/traffic-jam-stdio
node pkgs/id/apps/traffic-jam/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.
