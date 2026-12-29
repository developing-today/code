# Gravity Slalom

Slingshot a probe through a course of gates using planetary gravity and a
handful of thrust pulses (#26102). The seed picks one of four courses, and
every course can be flown without a single pulse. Winning and taking NEXT
banks the course score into your total, raises the level and shrinks the
pulse allowance (3, then 2, then 1), and from level 4 the tick limit
shrinks too (540 down to a 120 floor); losing and taking NEXT skips to
the next course at the same level with nothing banked.

## Flying

The field is 48 by 24 cells. The probe starts on the pad `S` at (2, 12).
Before launch, pick one of 16 headings (22.5 degrees apart; 0 is east, 4
north, 8 west, 12 south) and a power from 1 to 9. A dotted line previews
the first 120 ticks of the coasting path.

Each tick, every well (`O`, with `o` around the larger ones) pulls the
probe toward its centre, in the course's fixed order. Then the velocity
moves the probe. Crossing a gate column (`|`) inside its opening clears the
gate (it turns to `:`); gates must be cleared in order. The flight ends when
the last gate is cleared, when the probe touches a well or leaves the field,
or after the tick limit (600, shrinking from level 4).

A pulse nudges the probe in one of 8 directions (0 east, 2 north, 4 west,
6 south; compass aliases like `ne` and `southwest` work too). A bare
`pulse` does not auto-aim — it refuses with a notice and fires nothing;
choose the direction. You have three per flight at level 1, two
at level 2 and one from level 3 on.

The view always names the next gate on a `GOAL:` line. In flight a
`DANGER:` line counts down a coasting crash or loss within 20 ticks, or
warns that the next gate is already behind you. Refused commands — invalid,
wrong-phase or while paused — set a `NOTICE:` line and leave the flight
untouched instead of failing silently.

Each cleared gate earns 100 points, plus up to 49 toward the next gate.
While a gate remains, progress is 49 times the probe’s current horizontal
position divided by the next gate’s horizontal position, rounded down and
clamped to 0–49. A crash or loss keeps that progress. Clearing the last
gate replaces progress with 100 points plus 50 per unused pulse. The best
possible score is 650 at level 1 (600 at level 2, 550 from level 3).
Terminal flights are graded S-F: S is a perfect score inside par
(60/80/85/100 ticks by course), each 50 below the maximum drops a band
to D, and a crash/loss earns D only with 3 gates cleared, else F.
`score`/`grade`/`status` reports score, grade and par without touching
the flight. A hint costs 50 once
per course attempt (floored at zero): while aiming it sets a known
pulse-free heading and power; in flight it names the pulse direction
toward the next gate without firing it.

## Physics

Positions are integers in thousandths of a cell; velocities in thousandths
of a cell per tick. Launch speed is 60 per power step and a pulse adds 120.
A well of mass `m` at distance `r` (at least one cell) accelerates the probe
by `m * 10^7 / r^2`, split along x and y with integer division rounding
toward zero. The square root is an exact integer square root.

## Commands

State-aware `Buttons:` rows change with the phase — aiming
`Buttons: [hint] [launch] [<] [>] [^] [v] [pause] [reset] [help] [score]`,
flying `Buttons: [hint] [tick] [pause] [reset] [help] [score]` plus
`Buttons: [pulse 0]` to `[pulse 7]`, arrived
`Buttons: [next] [retry] [help] [score]`, crashed/lost
`Buttons: [retry] [next] [help] [score]`, paused
`Buttons: [resume] [reset] [help] [score]` — and every bracketed label,
multi-word ones like `[pulse 7]` included, works verbatim as a typed
command (case-insensitively), so a whole flight can be played
button-only.

- `<`/`>` (or `a`/`d`, `left`/`right`) steer, `^`/`v` (or `w`/`s`,
  `up`/`down`, `+`/`-`) set power; also `aim <0-15>`, `power <1-9>`.
- `launch`/`l`/`space` flies. `hint`/`h` buys the hint described above.
- `pulse <0-7>` or `pulse <compass>` (a bare compass word like `se` also
  fires; a bare `pulse` refuses and fires nothing); `tick`/`[tick]` or
  `tick <n>` (the browser's clock ticks every 50 ms during an unpaused
  flight).
- `p`/`pause`/`resume`: pause or resume while aiming or flying.
- `help`/`?`: toggle controls help.
- `reset`/`retry`/`r`: refly the same course in any phase, keeping seed,
  heading, power, level and banked total.
- `next`/`n`: after arrival, bank the score and level up on the next
  course; after a crash or loss, skip ahead with nothing banked.
- `new` (next seed, wrapping at the U64 ceiling) or `new <seed>`: start
  over at level 1.

In the browser, before launch a primary click aims at the clicked cell and a
secondary click launches; in flight a primary click fires a pulse toward the
clicked cell. Taps that cannot do anything set a notice explaining why.

## Records and snapshots

`records` gives the course (wells and gates), the probe's position and
velocity, the gate reached, the pulses left with the tick each was fired,
the score, and additively the level, banked total, notice, hint and help
state, plus `max_score`, `grade`, `par` and `tick_limit`. A snapshot holds the seed, heading, power, pulses and tick plus
level, total, notice, hint and help state, and `restore` replays the
flight; it refuses one that does not replay to the same tick and phase or
whose newer fields are mistyped, or whose banked total is unreachable at
its level (more than perfect play could have banked: 0 at level 1, 650
at level 2, 1250 at level 3, 550 more per level after, always a multiple
of 50). Legacy snapshots without the newer fields restore at level 1
with total 0. The snapshot format itself is unchanged.

## Platforms & Manifest

Declared in `app.toml` (`id = "gravity-slalom"`, `name = "Gravity Slalom"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/gravity-slalom"`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/gravity-slalom-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` subscribes to `time.tick:50` while `m.phase == "flying" and !m.paused` and returns `"{}"` otherwise)
- **Build scripts & tests**: `program/build.sh`, `web/build.sh`, `stdio/build.sh`, and 37 `expect` checks in `game/Game.roc`

## Tests

- `roc test pkgs/id/apps/gravity-slalom/game/main.roc` checks each course's flight
  and several failed and pulsed flights against a reference model, clicks,
  illegal input, snapshots, and the hint/level/banking progression,
  crash retry/skip, danger warnings, pulse aliases, button-only win/lose
  flights, grade bands, tick-limit escalation and forged-total refusal.
- `node test-web.mjs` flies all 144 launches of every course in the browser
  WASM and in an independent model, requires one to three pulse-free winning
  launches per course, flies the winner by clicks, and compares seeded
  flights with pulses tick by tick.

## Host ABI & Platform Contracts

- **World host (`program/main.roc`):** binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program`, defined at `game/Game.roc:65-75`) targeting the Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web WASM adapter (`web/main.roc`):** binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, route `/gravity-slalom`, `mode = "adapter"`, bundle `web/gravity-slalom-web.wasm`) targeting the 8-callback Web Wasm ABI v1 (`web_*`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio host (`stdio/main.roc`):** binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`Game.stdio_program`, defined at `game/Game.roc:76-81`) targeting the native `x64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md) and [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Manifest & capability parity ([`app.toml`](app.toml) vs [`game/Game.roc`](game/Game.roc)):** `app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, and `permissions = ["time.tick"]`, matching `game/Game.roc:769-770` (`wants` emits `{"v":1,"subscribe":["time.tick:50"],"requests":[]}` while `m.phase == "flying" and !m.paused` and `"{}"` otherwise) under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) with zero runtime ABI drift.
- **Build scripts & outputs:** `program/build.sh` (`program/gravity-slalom.wasm`), `web/build.sh` (`web/gravity-slalom-web.wasm`, checked via `wasm_size_budget gravity-slalom gravity-slalom-web.wasm`), and `stdio/build.sh` (`stdio/gravity-slalom-stdio`) enforce a zero-argument interface and exit with status `2` on unexpected arguments.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `gravity-slalom` Roc Plaza arcade app (`pkgs/id/apps/gravity-slalom`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
