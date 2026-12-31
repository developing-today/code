# id-reversi

Zero-dependency pure Roc 8x8 Reversi board rules, move-suggestion heuristics,
and fixed-width ASCII renderer for `id`. Core coordinates are zero-based
`(column, row)` with `Black` moving first and passes derived automatically;
text commands use algebraic coordinates (`A1`..`H8`, case-insensitive) with
`A1` at the top left.

## Exports

- `Reversi`
  - Types: `Player := [Black, White]`, `Position := { x : I64, y : I64 }`,
    `Tile := [Empty, BlackDisc, WhiteDisc]`,
    `Score := { black : U64, white : U64 }`,
    `Status := [ToMove(Player), Won(Player), Draw]`,
    `State := { board : List(U64), status : Status, ply : U64 }`,
    `Move := { player : Player, position : Position }`,
    `Accepted := { state : State, flipped : U64, opponent_passed : Bool }`,
    `Failure := [WrongPlayer, OutOfBounds, Occupied, NoCapture, Finished]`,
    `Rejection := { ordinal : U64, reason : Failure }`,
    `Policy := [Greedy, CornerAware]`.
  - Values & functions: `start`, `score`, `tile`, `legal`, `play`, `suggest`,
    `suggest_mobility`, `suggest_endgame`, `replay`.
- `ReversiText`
  - Types: `Failure := [InvalidCoordinate, Refused(Reversi.Failure), Finished]`,
    `ComputerTurn := { command : Str, transition : Reversi.Accepted }`.
  - Functions: `parse`, `apply`, `computer`, `render`, `render_after`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-reversi/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-reversi/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-reversi/tests/package.roc
```

- [package.roc](package.roc) exports `[Reversi, ReversiText]` with zero package dependencies and `32` inline `expect` assertions (`19` in [Reversi.roc](Reversi.roc) and `13` in [ReversiText.roc](ReversiText.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `reversi` alias (`package [Consumer] { reversi: "../package.roc" }`).
- [tests/Consumer.roc](tests/Consumer.roc) covers the exported API with `7` `expect` assertions (`39` total across package and consumer tests).
- Companion consumer app: [reversi](../../apps/reversi/README.md).

## Host ABI & Platform Contract

- **Pure Roc library package:** [`package.roc`](./package.roc) declares `package [Reversi, ReversiText] {}` with zero package dependencies, no `app.toml` manifest, and no direct host effects.
- **Host ABI boundary:** Runtime host entrypoints and memory/ABI contracts are owned by embedding apps and platforms documented in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Capability & wants protocol:** Any runtime capability requests (`wants`) are negotiated by host applications under [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), never directly by this pure package.

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`), plus `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [doc/living/patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
