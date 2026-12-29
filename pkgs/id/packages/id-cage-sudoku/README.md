# Cage Sudoku rules

`Grid.check(side, cages, board)` accepts row-major 4×4 (2×2 boxes) or 9×9
(3×3 boxes) boards. A zero is empty. Cage cells are zero-based, every square
must belong to exactly one cage, and a cage cannot repeat a digit. It reports
the first malformed cage, duplicate unit cell, or conflicted cage by index.
A partial cage is checked against feasible lower and upper sums from its
unused digits; `Incomplete` is not a guarantee that the puzzle is solvable.
The rules do not generate puzzles, mutate a board, or perform a search.

`Grid.candidates(side, cages, board, cell)` lists plausible digits for
one blank cell, in ascending order. It validates the input board first,
then checks at most nine individual substitutions. It does not mutate
the board, look ahead, or guarantee that any candidate leads to a
solution. Use it for pencil marks or input hints.

## Exposed module & exported types

[`package.roc`](package.roc) exposes a single module, `Grid` ([`Grid.roc`](Grid.roc)):

- `Grid.check : U64, List(Cage), List(U8) -> Try(Progress, Failure)`
- `Grid.candidates : U64, List(Cage), List(U8), U64 -> Try(List(U8), CandidateFailure)`
- `Cage`: `{ target : U64, cells : List(U64) }`
- `Progress`: `Incomplete` | `Complete`
- `Failure` (from `Grid.check`): `UnsupportedSize`, `BadBoard`, `BadCage(U64)`, `BadPartition`, `Duplicate(U64)`, `CageConflict(U64)`
- `CandidateFailure` (from `Grid.candidates`): `InvalidInput(Failure)`, `Outside`, `Occupied`

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-cage-sudoku/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-cage-sudoku/tests/package.roc
```

- [`package.roc`](package.roc) exports `[Grid]` (`0` inline `expect` assertions in [`Grid.roc`](Grid.roc)).
- [`tests/package.roc`](tests/package.roc) (`package [Consumer] { sudoku: "../package.roc" }`) runs `13` `expect` cases in [`tests/Consumer.roc`](tests/Consumer.roc) covering `Grid.check` (4×4 completion, in-progress boards, row/column/box `Duplicate`, `CageConflict`, `BadPartition`, `BadCage`, `UnsupportedSize`, `BadBoard`) and `Grid.candidates` (candidate hints, `Occupied`, `Outside`, `InvalidInput`).

## Host ABI & Platform Contract

[`package.roc`](package.roc) declares `package [Grid] {}` with zero host dependencies and zero runtime capability requirements (`purity = "pure"`, `permissions = []`). Downstream apps that embed `id-cage-sudoku` inherit no extra host surface or capability grants under [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), or the [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governance contract.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
