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

Each attempt has a fuel budget of slides (par plus slack, tightened by
two on every loop past Gridlock, never below par + 2): spending the last
fuel without clearing loses the attempt (grade F), and `restart`/`next`
retries the same lot keeping loop, banked score and best scores. Clearing
scores 500 + 50/par + 250/loop, minus 25 per over-par move and 50 per
hint, graded S (par, no hints) through C; `next` after a clear banks the
score and advances, looping to a tighter, richer rematch after episode 8.
`next` is locked mid-attempt. Hints charge every time and the debt
survives `restart`; `undo` refunds neither fuel nor hint debt.

## Controls

| Surface     | Action                                                                                            |
| ----------- | ------------------------------------------------------------------------------------------------- |
| stdio, text | `<car><u                                                                                          | d   | l   | r>[cells]`, such as `Bl2`or`xr4`; also `b left 2`or`c up` (one cell) |
| stdio, text | `select <car>` marks a vehicle; `undo` takes back the last move; `restart` lays the lot out again |
| stdio, text | `episode <1-8>` switches lot; `new <seed>` starts over; `hint` (-50), `next`, `help`              |
| web, world  | Click a vehicle to select it, then click an empty cell in line with it to slide it there.         |

Pointer `x` is the column and `y` the row. Words work in any case, with
or without brackets (`[Hint]`, `HINT`, `hint` are one command; `Bleft`
and `b left 2` both slide), and the view declares a state-aware
`Buttons: [Hint] [Undo] [Restart] [Next] [Help]` row (only
`[Next] [Restart] [Help]` after a win or loss) for the default-controls
deck. A slide that crosses the vehicle's axis, runs into another vehicle
or leaves the lot, an unknown vehicle, nothing to undo, or a move after
the lot is cleared or lost spends no move or fuel and explains itself in
a notice. The view draws the lot with `.` for empty cells and a letter
per vehicle, marks the gate with `=> EXIT`, and shows a GOAL line, move
count, par, fuel (with a DANGER line at three or less), hints, score,
banked score, loop and the best for each episode.

## State

`snapshot` encodes a JSON object (`version: 1`) holding the seed and the
history of every slide, selection, undo, restart and episode change, each
in its canonical form (a slide is always recorded as `Bl2`), alongside
`episode`, `rows`, `moves` and `won` as replay checks, plus additive
arcade fields (`lost`, `fuel`, `hints`, `loop`, `banked`, `notice`).
`restore` replays it from the seed and restores a fresh seed-zero game
(`init(0)`) if any command does not apply, is not canonical, or a field
disagrees, so fuel and banked score cannot be forged. Legacy snapshots
without the arcade fields still restore: they replay without fuel
enforcement (a mid-play `next` or an over-budget wander included) and
are handed at least one fuel. `records` shows the whole lot, each
vehicle's position, length and axis, the selection, par, fuel, hints,
loop, banked score, grade letter, notice and the best scores; Traffic
Jam has no hidden information.

## Platforms and capabilities

Declared in `app.toml`:

- App ID / Metadata: `id = "traffic-jam"`, `name = "Traffic Jam"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- Program: `[program] kind = "roc-world"`, `source = "program/"`
- Route: `/traffic-jam` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/traffic-jam-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/traffic-jam/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/traffic-jam/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/traffic-jam/game/main.roc   # 40 expect checks in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-jam/program/build.sh   # builds program/traffic-jam.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-jam/web/build.sh       # builds web/traffic-jam-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-jam/stdio/build.sh     # builds stdio/traffic-jam-stdio
node pkgs/id/apps/traffic-jam/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.

## Host ABI & Platform Contracts

`traffic-jam` targets three Roc platform bindings ([`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc)) alongside adapter delivery declared in [`app.toml`](app.toml) (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/traffic-jam"`, `wasm_bundle = "web/traffic-jam-web.wasm"`):

- **`roc-world`** ([`program/main.roc`](program/main.roc) -> `Game.program` at [`game/Game.roc`](game/Game.roc) lines 59–69): Binds [`roc-world/platform.roc`](../../examples/roc-world/platform.roc) and implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for `wasm32` host execution (`program/traffic-jam.wasm` built with `--target=wasm32` via `program/build.sh`) and multi-protocol text adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** ([`web/main.roc`](web/main.roc) -> `Game.program` at [`game/Game.roc`](game/Game.roc) lines 59–69): Binds [`roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/traffic-jam`.
- **`roc-stdio`** ([`stdio/main.roc`](stdio/main.roc) -> `Game.stdio_program` at [`game/Game.roc`](game/Game.roc) lines 70–75): Binds [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) ([`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) to build the native `x64musl` CLI (`stdio/traffic-jam-stdio` via `stdio/build.sh`) directly from `Game.stdio_program`.

### Capabilities & Wants Contract

- **Manifest declaration ([`app.toml`](app.toml))**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` ([`game/Game.roc`](game/Game.roc) lines 710–711)**: `wants = |_model| "{}"` emits an empty capability request object on every state, conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `traffic-jam` Roc Plaza puzzle app (`pkgs/id/apps/traffic-jam`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (patch-series handoff follows the [Patch-Series Exchange Contract (`r3`)](../../../../doc/living/patch-series-exchange.md#r3)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (1,065 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`), and [`test-web.mjs`](test-web.mjs) at base commit `c2e4bce883b8` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "traffic-jam"`, `name = "Traffic Jam"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/traffic-jam"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/traffic-jam-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_model| "{}"` (`game/Game.roc:710-711`), with `Game.program` (`59-69`), `Game.stdio_program` (`70-75`), `layout` (`707-708`), `records` (`724-755`, emitting `"app_id": "traffic-jam"`), `snapshot` (`777`), `restore` (`805`), and `40` inline `expect` checks (`876-1061`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app traffic-jam` alongside the `roc check`, `roc test`, and `node pkgs/id/apps/traffic-jam/test-web.mjs` commands above.
