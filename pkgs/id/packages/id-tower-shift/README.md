# Tower Shift rules

Pure zero-dependency Roc package (`package [Tower]`) implementing classic
disk-stacking puzzle rules for three, four, or five disks on pegs `A`, `B`,
and `C`. Disks are stored smallest-first (`1` is smallest; the first element
on a peg is on top). Use only states returned by `Tower.start`, `Tower.play`,
or `Tower.replay`. A move yields either a new board or a typed `Failure`. The
puzzle ends when all disks reach peg `C` or after `256` accepted moves. The
[terminal example](../../examples/tower-shift-stdio/README.md) is one host, not a rules dependency.

## Public API (`Tower`)

- **Types**:
  - `Peg` — `[A, B, C]`.
  - `Size` — `[Three, Four, Five]`.
  - `State` — `{ a : List(U64), b : List(U64), c : List(U64), size : Size, turns : U64 }`.
  - `Move` — `{ from : Peg, to : Peg }`.
  - `Failure` — `[SamePeg, EmptySource, Blocked, Finished, TurnLimit]`.
  - `ReplayFailure` — `[TooLong, Rejected({ ordinal : U64, reason : Failure })]`.
- `Tower.start : Size -> State` — places `[1..N]` on peg `A` with empty `B`
  and `C` and `turns: 0`.
- `Tower.disks : Size -> U64` — returns the disk count (`3`, `4`, or `5`).
- `Tower.target : Size -> U64` — returns the optimal move count (`7`, `15`,
  or `31`).
- `Tower.solved : State -> Bool` — returns `True` when peg `C` holds all
  `Tower.disks(state.size)` disks.
- `Tower.pile : State, Peg -> List(U64)` — returns the disk list currently on
  `peg` (top disk first).
- `Tower.legal : State -> List(Move)` — lists all valid next moves in stable
  `A`/`B`/`C` peg order using the same transition rules without mutating the
  supplied state.
- `Tower.play : State, Peg, Peg -> Try(State, Failure)` — moves the top disk
  from `from` to `to` and increments `turns`, returning `Finished`,
  `TurnLimit` (at `256` turns), `SamePeg`, `EmptySource`, or `Blocked` (if
  the destination top disk is smaller or equal).
- `Tower.hint : State -> Try(Move, Failure)` — returns a legal next move
  toward filling peg `C` via the recursive plan (supports detours, though not
  guaranteed shortest after a detour), or `Finished`/`TurnLimit`.
- `Tower.replay : Size, List(Move) -> Try(State, ReplayFailure)` —
  reconstructs a board from `size` and up to `256` ordered moves, returning
  `TooLong` above 256 moves or `Rejected` with the 1-based `ordinal` of the
  first refusal and no partial board.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-tower-shift/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-tower-shift/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-tower-shift/tests/package.roc
```

- [package.roc](package.roc) exports `[Tower]` with zero package dependencies (`0` inline `expect` assertions in [Tower.roc](Tower.roc)).
- The [test manifest](tests/package.roc) aliases `tower: "../package.roc"` and runs [Consumer](tests/Consumer.roc) (`14` `expect` assertions covering legal moves, hints, replay, and refusal paths).

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC), plus `workflow_dispatch`.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC), plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
