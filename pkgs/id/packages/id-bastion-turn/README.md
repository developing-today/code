# Bastion Turn rules

Pure zero-dependency Roc package (`package [Bastion]`) implementing a
turn-based flood rescue puzzle on three 4-by-4 maps (cells `0..15` in
row-major order). Forecasts show which spaces will flood on the next turn.
Move, wait out a pulse, or stand on an unsealed valve and seal it. Seal both
valves and reach the marked exit before the turn limit. Walls and flooded
destinations refuse the command without changing your position or consuming a
turn. Completing a rescue on the final allowed turn still counts.

The rules use only a turn counter and explicit orders. This package is the pure
zero-dependency rules core and consumer tests; the companion `roc-stdio`
terminal host lives in
[`../../examples/bastion-turn-stdio/README.md`](../../examples/bastion-turn-stdio/README.md).

## Missions

| Mission    | Entrance | Exit | Valves    | Walls         | Turn limit | 3-turn flood cycle (`turn % 3`: `0`, `1`, `2`) |
| ---------- | -------- | ---- | --------- | ------------- | ---------- | ---------------------------------------------- |
| `Canal`    | `0`      | `0`  | `4`, `6`  | `5, 9, 13`    | `14`       | `[2]`, `[1]`, `[]`                             |
| `Relay`    | `12`     | `15` | `8`, `10` | `5, 9, 11`    | `13`       | `[14]`, `[13]`, `[]`                           |
| `Tidegate` | `3`      | `12` | `7`, `10` | `2, 5, 8, 11` | `12`       | `[6, 13]`, `[9, 14]`, `[13]`                   |

## Public API (`Bastion`)

Exported by [`package.roc`](package.roc) (`package [Bastion] {}`) from [`Bastion.roc`](Bastion.roc):

- **Types**:
  - `Mission` — `[Canal, Relay, Tidegate]`.
  - `Direction` — `[North, East, South, West]`.
  - `Order` — `[Step(Direction), Wait, Seal]`.
  - `Phase` — `[Active, Evacuated, OutOfTime]`.
  - `Failure` — `[Outside, Obstructed, Flooded, NoValve, Finished]`.
  - `State` — `{ mission, cell, turn, first, second }`.
  - `Layout` — `{ entrance, exit, firstValve, secondValve, walls, limit }`.
  - `RouteFailure` — `[InvalidState, NoRoute]`.
  - `ReplayFailure` — `[TooLong, Rejected({ ordinal, reason })]`.
- `Bastion.layout : Mission -> Layout` — returns the static map configuration
  and turn limit for a mission.
- `Bastion.start : Mission -> State` — starts a mission at `layout.entrance`
  with `turn: 0` and both valves unsealed (`first: False`, `second: False`).
- `Bastion.phase : State -> Phase` — returns `Evacuated` when both valves are
  sealed at `layout.exit`, else `OutOfTime` when `turn >= layout.limit`, else
  `Active`.
- `Bastion.flood : Mission, U64 -> List(U64)` — returns the flooded cell
  indices for `mission` at `turn % 3`.
- `Bastion.next_flood : State -> List(U64)` — forecasts the cells that will
  flood on the upcoming turn (`(state.turn % 3) + 1`).
- `Bastion.play : State, Order -> Try(State, Failure)` — validates and applies
  one order on an `Active` state, checking bounds (`Outside`), walls
  (`Obstructed`), unsealed valve presence (`NoValve`), next-turn flooding
  (`Flooded`), and completion (`Finished`).
- `Bastion.legal : State -> List(Order)` — returns all currently accepted
  orders in stable display order (`North`, `East`, `South`, `West`, `Wait`,
  `Seal`) without modifying the supplied state or consuming a turn.
- `Bastion.route : State -> Try(List(Order), RouteFailure)` — returns one
  shortest accepted plan to evacuate within the remaining turns, or
  `InvalidState` / `NoRoute`. It explores orders in `legal` order, deduplicates
  by cell and valve mask within each turn layer (up to 64 active states per
  turn), returns an empty plan after evacuation, and never modifies the input
  state. This helper does not surface hints or submit scores on its own.
- `Bastion.replay : Mission, List(Order) -> Try(State, ReplayFailure)` —
  reconstructs a mission from its accepted order list. Refuses lists longer
  than the mission limit (`TooLong`) or reports the first illegal order by its
  1-based `ordinal` (`Rejected`), with no partial result on refusal. Both a
  completed evacuation and an accepted run ending at the deadline are
  replayable. This does not write a saved game or publish a score.

## Testing

Run with the repository-pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-bastion-turn/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-bastion-turn/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-bastion-turn/tests/package.roc
```

The [package manifest](package.roc) has 0 inline `expect` checks, and the [consumer test manifest](tests/package.roc) (`game: "../package.roc"`) exposes [`tests/Consumer.roc`](tests/Consumer.roc) (17 `expect`s).

## Host ABI & Platform Contract

`id-bastion-turn` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Bastion]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [`id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
