# ID odds helpers

Zero-dependency probability helpers for game rules and fixtures. Exposes `DiceSum` and `WeightedTable` (`package.roc`).

This package computes deterministic outcome counts and ticket intervals for nonmonetary game balancing and fixtures; it takes no random input, does not roll dice or model dependent dice, and does not modify existing games.

## Public API

### `DiceSum` (`DiceSum.roc`)

- Types:
  - `Distribution := { minimum : U64, counts : List(U64), total : U64 }`
  - `Failure := [TooManyDice, InvalidSides]`
  - `RankFailure := [OutsideDistribution]`
- `DiceSum.distribution : U64, U64 -> Try(Distribution, Failure)`
  - Call as `DiceSum.distribution(dice, sides)`.
  - Counts exact sums for `0..=16` independent fair dice with `1..=12` faces (`TooManyDice` if `dice > 16`; `InvalidSides` if `sides == 0` or `sides > 12`).
  - `counts` is ordered by increasing sum and indexed by `sum - minimum`; `total` is `sides^dice`. Zero dice yield `{ minimum: 0, counts: [1], total: 1 }`. The maximum distribution (`16d12`) has 177 bins, and all counts and totals fit in `U64`.
  - Example: `DiceSum.distribution(2, 6)` has `total: 36` and `count_at(dist, 7) == 6`.
- `DiceSum.count_at : Distribution, U64 -> U64`
  - Call as `DiceSum.count_at(result, target)`.
  - Returns the outcome count for `target`, or `0` if `target` is outside the distribution's support. Divide by `result.total` for a probability.
- `DiceSum.count_between : Distribution, U64, U64 -> U64`
  - Call as `DiceSum.count_between(result, lower, upper)`.
  - Sums counts in the inclusive range `[lower, upper]` without expanding the stored histogram. Accepts bounds outside the support (including `U64` max); reversed (`lower > upper`) or disjoint intervals return `0`.
- `DiceSum.sum_at_rank : Distribution, U64 -> Try(U64, RankFailure)`
  - Call as `DiceSum.sum_at_rank(result, rank)`.
  - Maps a zero-based `rank` in the sorted outcomes back to its sum without expanding the histogram, returning `Err(RankFailure.OutsideDistribution)` when `rank >= result.total`.
  - Example for `2d6`: rank `0` is sum `2`, ranks `15..=20` are sum `7`, and rank `35` is sum `12`.

### `WeightedTable` (`WeightedTable.roc`)

- Types:
  - `Bucket := { index : U64, start : U64, end : U64 }`
  - `Table := { buckets : List(Bucket), total : U64 }`
  - `Failure := [InvalidCount, WeightOverflow, NoWeight, Outside]`
- `WeightedTable.layout : List(U64) -> Try(Table, Failure)`
  - Call as `WeightedTable.layout(weights)`.
  - Converts `1..=128` reward weights into half-open `[start, end)` `Bucket` intervals in input order. Zero weights preserve their entry `index` with an empty interval (`start == end`) and can never be selected.
  - Returns `Err(Failure.InvalidCount)` if `weights` is empty or has more than 128 entries, `Err(Failure.WeightOverflow)` if the cumulative weight sum exceeds `U64`, and `Err(Failure.NoWeight)` if all weights are zero.
- `WeightedTable.select : List(U64), U64 -> Try(U64, Failure)`
  - Call as `WeightedTable.select(weights, ticket)`.
  - Builds the table via `layout(weights)` (propagating `InvalidCount`, `WeightOverflow`, and `NoWeight`) and returns the `index` of the bucket containing `ticket` (`start <= ticket < end`).
  - Rejects `ticket >= table.total` with `Err(Failure.Outside)` rather than wrapping modulo `total`.

## Verification

Run the consumer test package with the repository-pinned Roc compiler:

```sh
cd pkgs/id && roc test packages/id-odds/tests/package.roc
```
