# id-snake

Zero-dependency Snake arcade rules, text renderer, and transcript codec for `id`.

`package.roc` exports three modules: `Snake`, `SnakeText`, and `Transcript`.

## Modules

### `Snake` (`Snake.roc`)

Pure deterministic Snake core where the caller supplies each tick and optional steering input, and seeded food spawning is independent of wall time, frame rate, and host RNG.

- **Nominal types**:
  - `Position := { x : I64, y : I64 }.{}`
  - `Direction := [North, East, South, West].{}`
  - `Turn := [Keep, Steer(Direction)].{}`
  - `Status := [Running, Wall, SelfCollision, Won].{}`
  - `Food := [At(Position), None].{}`
  - `Failure := [BoardOutOfRange, InvalidSeed, Finished].{}`
  - `ReplayFailure := [InvalidStart(Failure), RejectedTick(U64)].{}`
  - `State := { width : I64, height : I64, body : List(Position), facing : Direction, food : Food, rng : U64, ticks : U64, status : Status }.{}`
  - `Tick := { state : State, ate : Bool }.{}`
- **Functions**:
  - `start : I64, I64, U64 -> Try(State, Failure)` — `width` and `height` each in `4..32`; `seed` in `1..2147483646`.
  - `step : State, Turn -> Try(Tick, Failure)` — Advance one tick; terminal states return `Err(Failure.Finished)`.
  - `replay : I64, I64, U64, List(Turn) -> Try(State, ReplayFailure)`

### `SnakeText` (`SnakeText.roc`)

Deterministic exact lowercase ASCII command interface (`"north"`, `"east"`, `"south"`, `"west"`, `"keep"`) and ASCII board renderer (`H` = head, `o` = body, `*` = food, `.` = empty).

- **Nominal types**:
  - `InputFailure := [UnknownCommand].{}`
  - `Failure := [Input(InputFailure), Rejected(Snake.Failure)].{}`
  - `ReplayFailure := [InvalidStart(Snake.Failure), TooManyCommands, RejectedInput({ ordinal : U64, reason : Failure })].{}`
- **Functions**:
  - `parse : Str -> Try(Snake.Turn, InputFailure)`
  - `step : Snake.State, Str -> Try(Snake.Tick, Failure)`
  - `replay : I64, I64, U64, List(Str) -> Try(Snake.State, ReplayFailure)` — Up to 256 commands per batch; first bad command reports a 1-based ordinal.
  - `resume : Snake.State, List(Str) -> Try(Snake.State, ReplayFailure)` — Continue from a trusted state with the same 256-command cap.
  - `render : Snake.State -> Str`

### `Transcript` (`Transcript.roc`)

Canonical portable local replay codec: `snake-v1|WIDTH|HEIGHT|SEED|COMMANDS` (unsigned unpadded decimal fields, comma-separated lowercase `SnakeText` commands, `"-"` for an empty command list; max wire length 1600 UTF-8 bytes).

- **Nominal types**:
  - `Trace := { width : I64, height : I64, seed : U64, commands : List(Str) }.{}`
  - `Decoded := { trace : Trace, state : Snake.State }.{}`
  - `Failure := [TooLong, BadFrame, UnknownVersion, BadDecimal(U64), ReplayRefused(SnakeText.ReplayFailure)].{}`
- **Functions**:
  - `export : Trace -> Try(Str, Failure)`
  - `decode : Str -> Try(Decoded, Failure)`

## Verification

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-snake/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-snake/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-snake/tests/package.roc
```

- [package.roc](package.roc) exports `[Snake, SnakeText, Transcript]` with `36` inline `expect` assertions (`11` in [Snake.roc](Snake.roc), `9` in [SnakeText.roc](SnakeText.roc), and `16` in [Transcript.roc](Transcript.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `snake` alias (`package [Consumer] { snake: "../package.roc" }`) and runs [tests/Consumer.roc](tests/Consumer.roc) (`6` `expect` assertions; `42` total across package and consumer tests).
- Companion consumer app: [snake-arena](../../apps/snake-arena/README.md).

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` UTC, plus `workflow_dispatch`.
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` UTC, plus `workflow_dispatch`.
- [doc/living/patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
