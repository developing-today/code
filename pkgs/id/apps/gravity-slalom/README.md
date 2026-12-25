# Gravity Slalom

Slingshot a probe through a course of gates using planetary gravity and at
most three thrust pulses (#26102). The seed picks one of four courses, and
every course can be flown without a single pulse.

## Flying

The field is 48 by 24 cells. The probe starts on the pad `S` at (2, 12).
Before launch, pick one of 16 headings (22.5 degrees apart; 0 is east, 4
north, 8 west, 12 south) and a power from 1 to 9. A dotted line previews
the first 40 ticks of the coasting path.

Each tick, every well (`O`, with `o` around the larger ones) pulls the
probe toward its centre, in the course's fixed order. Then the velocity
moves the probe. Crossing a gate column (`|`) inside its opening clears the
gate (it turns to `:`); gates must be cleared in order. The flight ends when
the last gate is cleared, when the probe touches a well or leaves the field,
or after 600 ticks.

A pulse nudges the probe in one of 8 directions (0 east, 2 north, 4 west,
6 south). You have three per flight.

Score: 100 per gate, plus 100 and 50 per unused pulse when you clear the
last gate. The best possible score is 650.

## Physics

Positions are integers in thousandths of a cell; velocities in thousandths
of a cell per tick. Launch speed is 60 per power step and a pulse adds 120.
A well of mass `m` at distance `r` (at least one cell) accelerates the probe
by `m * 10^7 / r^2`, split along x and y with integer division rounding
toward zero. The square root is an exact integer square root.

## Commands

- `aim <0-15>`, `power <1-9>`, `launch`.
- `pulse <0-7>`, `tick` or `tick <n>` (the browser's clock ticks every
  50 ms during an unpaused flight).
- `p`/`pause`/`resume`: toggle pause while aiming or flying.
- `help`/`?`: toggle controls help.
- `reset`: fly the same course again with the same heading and power.
- `new <seed>`.

In the browser, before launch a primary click aims at the clicked cell and a
secondary click launches; in flight a primary click fires a pulse toward the
clicked cell.

## Records and snapshots

`records` gives the course (wells and gates), the probe's position and
velocity, the gate reached, the pulses left with the tick each was fired,
and the score. A snapshot holds the seed, heading, power, pulses and tick,
and `restore` replays the flight; it refuses one that does not replay to the
same tick and phase.

## Platforms & Manifest

Declared in `app.toml` (`id = "gravity-slalom"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, web route `/gravity-slalom`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/gravity-slalom-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` subscribes to `time.tick:50` while `m.phase == "flying"` and emits `{"v":1,"subscribe":[],"requests":[]}` otherwise)
- **Build scripts & tests**: `program/build.sh`, `web/build.sh`, `stdio/build.sh`, and 21 `expect` checks in `game/Game.roc`

## Tests

- `roc test pkgs/id/apps/gravity-slalom/game/main.roc` checks each course's flight
  and several failed and pulsed flights against a reference model, clicks,
  illegal input and snapshots.
- `node test-web.mjs` flies all 144 launches of every course in the browser
  WASM and in an independent model, requires one to three pulse-free winning
  launches per course, flies the winner by clicks, and compares seeded
  flights with pulses tick by tick.
