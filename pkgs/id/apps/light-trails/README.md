# Roc Light Trails world

A two- to four-player light-trails race for `id`, sharing the platform in
`../../examples/roc-world`. Riders race on a 40 by 20 grid, each leaving a
solid trail behind them. On every host tick every rider still in the race
moves one cell in their heading, all at once, in lockstep. A rider who runs
into a wall, any trail (their own included) or the same cell as another rider
that tick is out. The last rider left wins; if the last riders go out together
the race is a draw.

The clock does not run until `[Start]` (or a first `tick`), so there is time
to set up. Rider A steers with `w`/`a`/`s`/`d`, B with `i`/`j`/`k`/`l`, C with
`t`/`f`/`g`/`h` and D with `up`/`left`/`down`/`right` (either case for the
letter keys). A turn takes effect on the next tick, and a rider cannot turn
straight back on themselves. Before the first tick, `players 3` / `[3P]` or
`players 4` / `[4P]` adds riders (two race by default); steering a rider joins
them as human and turns their CPU dodge off. The view's state-aware
`Buttons: [...]` row only lists labels that work in the current state, and
every label is exactly a typed command, so button-only play works: steer A,
`[Start]`, `[Tick]`/`[Pause]`/`[Resume]`, then `[Rematch]` or `[Reset]`.
`reset` reruns the same round with the same riders and humans. After the race
(or once A is out) `rematch`/`next` starts the next one: an A win adds a rider
up to four, speeds the clock up a step and makes the CPU react earlier, while
a loss or draw retries the round. Changing the rider count after an escalated
round is a new setup back at round 1. CPU riders dodge a crash they are about
to ride into (the seed breaks an exact tie); human-steered riders do not.
Invalid input explains itself in the view instead of being silently dropped,
and the status line always shows the goal, the danger, or the result.

Scoring is A's: 10 points per survived tick (capped at 40 ticks), 150 per
rider outlasted, and a win bonus only when A wins, scaled by rider count and
round. Once A's race is decided the score is graded S-F. Spectating after A
is out earns nothing more.

It is the starter library's Lightcycles-style witness for two- to four-player
real-time lockstep (#21553): every rider's turn lands on the same tick on
every peer, all riders move together, and host timestamps never enter the
state.

Records are published as JSON: the riders, how many are left, the tick count,
the round, A's score, grade and survival, and an `app_result` block of kind
`match`. A snapshot is fixed width (868 bytes): the rider count, the ticks,
each rider's cell, heading and next heading, the 800 grid cells, the seed,
which riders are human, the round, the notice code and the paused flag. The
older 859-, 863- and 866-byte forms still restore. A snapshot play could not
leave (banked ticks beyond the trails on the grid, a CPU-driven A, a queued
reversal, disconnected trails, an off-ladder round/rider count, a seed that
does not fit a U64, and similar) restores a new game.

## Build and test

```sh
cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

CI builds and tests it with the pinned Roc toolchain in the
[`id roc game`](../../../../.github/workflows/id-roc-game.yml) workflow's
`board-games` job (scheduled daily at `17 7 * * *` UTC plus
`workflow_dispatch`, `timeout-minutes: 60`, running
`roc test` on [`program/main.roc`](program/main.roc) and
`bash` on [`program/build.sh`](program/build.sh); tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)).

## Platforms and build

Declared in `app.toml` (`id = "light-trails"`, `name = "Light Trails"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`):

- **Program & web interface**: `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/light-trails"` (WASM bundle `web/light-trails-web.wasm`)
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface**: `default_surface = "text"`, `line_mode = false`
- **Capabilities & wants**: `purity = "impure"`, `permissions = ["time.tick"]`; `game/Game.roc:57` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) and `game/Game.roc:730-732` returns `"{}"` from `wants` when `over(model) or model.ticks == 0 or model.paused`, otherwise subscribing to `{"v":1,"subscribe":["time.tick:<interval>"],"requests":[]}` (100 ms at first, faster as ticks and rounds advance, down to 20 ms)
- **Living specifications & stdio**: conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), and [`roc-stdio` platform](../../examples/roc-stdio/README.md); `stdio/main.roc` wraps `Game.program` with `Inspect.stdio_resettable(Game.program)`, and `stdio/build.sh` delegates to `pkgs/id/scripts/build-midway.sh`

- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (`purity = "impure"`, `permissions = ["time.tick"]`, matching `wants` at `game/Game.roc:730-732` and 75 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

Build and test commands (all 75 inline `expect` tests live in `game/Game.roc` and run via `roc test game/main.roc`):

```sh
nix develop ./pkgs/id --command bash -c '
  roc test pkgs/id/apps/light-trails/game/main.roc &&
  bash pkgs/id/apps/light-trails/program/build.sh &&
  bash pkgs/id/apps/light-trails/web/build.sh &&
  bash pkgs/id/apps/light-trails/stdio/build.sh &&
  roc check pkgs/id/apps/light-trails/stdio/main.roc
'
```

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and build scripts (audited `2026-12-31T23:02:25Z`; zero drift):

| `app.toml` key                     | Declared value                                                                               | Verified source / script evidence                                                                                                                                                                                          | Status |
| ---------------------------------- | -------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                         | `"light-trails"`                                                                             | `"light-trails"` `app_id` in [`game/Game.roc`](game/Game.roc) (`L762`)                                                                                                                                                     | Match  |
| `[app].name`, `version`            | `"Light Trails"`, `"0.1.0"`                                                                  | Title and manifest metadata match [`app.toml`](app.toml)                                                                                                                                                                   | Match  |
| `[app].primary_genre`, `genres`    | `"arcade"`, `["arcade", "action"]`                                                           | Real-time lockstep arcade game in [`game/Game.roc`](game/Game.roc) (`75` inline `expect` checks)                                                                                                                           | Match  |
| `[program]`                        | `kind = "roc-world"`, `source = "program/"`                                                  | [`program/main.roc`](program/main.roc) (`L16`) binds `Game.program` (`game/Game.roc:57`)                                                                                                                                   | Match  |
| `[interfaces.web]`                 | `mode = "adapter"`, `route = "/light-trails"`                                                | [`web/main.roc`](web/main.roc) (`L13`) binds `Game.program`                                                                                                                                                                | Match  |
| `[platforms].supported`            | `roc-world`, `roc-web-wasm`, `roc-stdio`                                                     | [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc) (`L12`, `Inspect.stdio_resettable(Game.program)`), [`stdio/build.sh`](stdio/build.sh) (`L9`, `build-midway.sh`) | Match  |
| `[platforms]` surface & bundle     | `default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/light-trails-web.wasm"` | [`web/build.sh`](web/build.sh) (`L16`, `--output=light-trails-web.wasm`)                                                                                                                                                   | Match  |
| `[platforms]` purity & permissions | `purity = "impure"`, `permissions = ["time.tick"]`                                           | `wants` at [`game/Game.roc`](game/Game.roc) (`L730-732`) subscribes to `time.tick:<interval>` when active (per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))                                              | Match  |
