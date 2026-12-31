# Traffic Flow

A signal timing game (#26078). Cars cross a 15 by 15 grid city and
obey four traffic signals. You edit the signals' phase plans to beat
the city's target score in 400 ticks, then move on to the next city.

## The city

Four one-way roads cross at four signalled intersections:

- an eastbound avenue on row 4 and a westbound avenue on row 10;
- a southbound street on column 4 and a northbound street on column 10.

Cars arrive at each road's entry edge. Each road's demand, from 8 to 22
arrivals per 100 ticks, comes from the seed, and so does each car's route:
straight through, or a turn onto the crossing road at its first or second
intersection.

## Each tick

1. Cars move in arrival order, oldest first. A car moves one cell when the
   cell ahead is free, and may enter an intersection only on its green. It
   turns onto its new road as it leaves the turning intersection, and leaves
   the city at the far edge. A car that cannot move waits a tick.
2. Each entry edge, in road order, may get a new car. If the entry cell is
   still occupied, the arrival is turned away.

Every intersection runs a plan: green for the streets for `street` ticks,
then green for the avenues for `avenue` ticks, shifted by `offset`.

Score: 10 for each car through, minus 5 for each arrival turned away, minus
1 for every 10 ticks that the cars through spent waiting.

## Goal and grades

The four roads' demand sums to D arrivals per 100 ticks, so a 400-tick
run expects 4·D arrivals. The target is 8.5 points per expected
arrival — **34·D** in all (seed 0: D = 61, target 2074; the default
8/8 plans score 2085, a narrow win). The view shows the live score
against the goal with a tick progress bar. At tick 400 a banner grades
the run: **S** at 105% of target or more, **A** (a win) at 100%, **B**
at 90%, otherwise **C**. Finishing banks the score into a campaign
best/total across cities; a city banks at most once, however often it
is reset and rerun.

A `DANGER` warning appears when arrivals are being turned away at a
blocked entry, or when ten or more cars are blocked at once (a
gridlock forming).

## Commands

- `tick` or `tick <n>`, `run`: advance (the run stops at tick 400).
- `plan <0-3> <street 1-30> <avenue 1-30> <offset>`: set an intersection's
  plan. Intersections are numbered row by row: 0 at (4,4), 1 at (10,4),
  2 at (4,10), 3 at (10,10).
- `hint`: name the intersection whose green split worst matches the
  street/avenue demand crossing there, with a copyable `plan` command
  (a 16-tick cycle split in proportion to that demand, clamped to
  3–13 a side; ties go to the lowest intersection).
- `next`: the seed+1 city, anytime. Plans and the campaign best/total
  carry over; leaving mid-run banks nothing.
- `reset`: rerun the same seed with the current plans, to compare timings.
- `new <seed>`: a new city with default plans (8/8, no offset) and a
  fresh campaign.

The view carries a button row — `[Tick] [Run] [Hint] [Next] [Reset]` —
and aliases (`t`/`step`, `finish`, `h`, `n`/`next-city`,
`restart`/`retry`, `p` for `plan`, and the bracketed button labels)
canonicalise to the same commands. Records declare these as host
actions (buttons plus a text action for `plan`) for the
default-controls deck, text box and Quake terminal; typed input,
including the full `plan` command, always works.

In the browser the host clock advances one tick every 100 ms. Clicking an
intersection lengthens its street green (primary) or avenue green
(secondary) by one tick, wrapping from 20 back to 1.

## Map

`>` `<` `v` `^` are cars, `.` is road, and each intersection shows `|` while
the streets have the green and `-` while the avenues do.

## Records

`records` gives every car as `[id, x, y, heading, turn, wait]` (heading 0
east, 1 west, 2 south, 3 north; turn is the intersection where it turns, or
4), the plans, each signal's state, the demand, the counters, the score and
a 32-bit FNV-1a `hash` of the whole state. It also carries the goal
(`goal_target`, `expected_arrivals`, `progress_percent`, `grade`, `win`),
the campaign (`best_score`, `total_score`, `cities_finished`), the current
`hint`/`message`, congestion (`danger`, `blocked_cars`, `entries_blocked`)
and the declared `actions`. Snapshots (version 2) hold the full state
including campaign and message, with that hash, and `restore` refuses one
whose hash does not match; version 1 snapshots still restore with an
empty campaign (the hash is unchanged, so legacy hashes validate).

## Host ABI & Platform Contracts

Declared in `app.toml` (`id = "traffic-flow-sim"`, `name = "Traffic Flow"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/traffic-flow-sim`):

- **Supported platforms (3)**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/traffic-flow-sim-web.wasm"`
- **Source & WANTS contract**: `purity = "impure"`, `permissions = ["time.tick"]`; `game/Game.roc` (40 inline `expect` tests) exports `program = { init, update, view, layout, records, wants, snapshot, restore }` and defines `wants` at `game/Game.roc:590` returning `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` while `m.tick < horizon` (400) and `"{}"` once the horizon is reached, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters**:
  - `program/main.roc` (`roc-world`): binds `Game.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/traffic-flow-sim-web.wasm`): binds `Game.program`
  - `stdio/main.roc` (`roc-stdio`): binds `Game.stdio_program`

## Tests

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 40 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/traffic-flow-sim/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-flow-sim/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-flow-sim/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/traffic-flow-sim/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/traffic-flow-sim/test-web.mjs
```

- `roc test` runs the 40 inline `expect` tests in `game/Game.roc` checking the demand and
  replay hashes against a reference model, turning, the horizon, plan edits,
  clicks, illegal input, snapshots (including legacy version 1 restore),
  the demand-derived goal and grades, `next` dealing seed+1, the hint
  naming a copyable plan, alias/button canonicalisation and the
  congestion danger warning.
- `test-web.mjs` runs the browser WASM against an independent model
  for five seeds with plan edits, comparing every car after every tick, and
  checks that no car enters an intersection on red.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T08:08:00Z` / `2026-12-31T02:08:00-06:00` (base commit `8e0c3a05e225ea5a866f67e709eb91af882052bb`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "traffic-flow-sim"`, `name = "Traffic Flow"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/traffic-flow-sim"`, 3 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/traffic-flow-sim-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Source parity (`game/Game.roc`, 971 lines; 40 inline `expect` checks at `L779-951`):** `program` (`L75`), `wants` (`L589-590`, subscribing to `time.tick:100` while `m.tick < horizon`, verified at `L824`), `records` (`L623-624`), `web/build.sh` emits `traffic-flow-sim-web.wasm`, and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).
