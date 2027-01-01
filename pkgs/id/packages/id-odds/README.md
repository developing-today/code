# ID odds helpers

Zero-dependency pure Roc probability helpers (`package [DiceSum, WeightedTable]
{}`) for nonmonetary game balancing and deterministic fixtures. Neither module
rolls dice, samples randomness, or mutates existing games.

## `DiceSum`

`DiceSum.distribution(dice, sides)` counts the possible sums of up to
`DiceSum.max_dice` (`16`) independent fair dice with `1..=DiceSum.max_sides`
(`12`) faces. Counts are indexed by `sum - minimum` in `Distribution := {
minimum : U64, counts : List(U64), total : U64 }`; invalid arguments return
`Failure := [TooManyDice, InvalidSides]`. Divide a count by `total` if you need
a probability. For two six-sided dice there are 36 equally likely outcomes, and
six yield a sum of seven.

Zero dice produce one outcome at zero. The maximum distribution has 177 bins,
and all counts and totals fit `U64`.

- `DiceSum.max_dice` (`16`) and `DiceSum.max_sides` (`12`) expose the validated
  input ceilings.
- `DiceSum.maximum(dist)` returns the largest achievable sum in a generated
  distribution.
- `DiceSum.count_at(dist, target)` returns the outcome count for `target`, or
  zero outside `[minimum, maximum]`.
- `DiceSum.count_between(dist, lower, upper)` sums the counts in an inclusive
  score range from a generated distribution. It accepts bounds outside the
  support, including the maximum `U64`, without extending the stored histogram.
  Reversed or wholly disjoint intervals count zero; the denominator for a
  probability remains the distribution's original `total`.
- `DiceSum.count_at_least(dist, target)` and `DiceSum.count_at_most(dist,
target)` query inclusive upper and lower tail counts via `count_between`.
- `DiceSum.mode_count(dist)` returns the highest outcome multiplicity (mode
  frequency) in the distribution.
- `DiceSum.modal_sums(dist)` returns `ModalSums := { ways_per_sum : U64, sums :
List(U64) }` with all equally likely most-common sums in ascending order.
  `ways_per_sum` counts each returned sum separately: 2d6 has mode 7 with six
  outcomes; 1d6 ties across all six sums with one outcome each.
- `DiceSum.sum_at_rank(dist, rank)` maps a zero-based rank in the sorted
  outcomes back to its sum without expanding the histogram, returning
  `RankFailure := [OutsideDistribution]` for ranks at or above `total`. For
  2d6, rank 0 is sum 2, ranks 15–20 are sum 7, and rank 35 is sum 12.

## `WeightedTable`

`WeightedTable.layout(weights)` converts 1–128 reward weights into half-open
ticket intervals (`Bucket := { index : U64, start : U64, end : U64 }` inside
`Table := { buckets : List(Bucket), total : U64 }`) in original order. Zero
weights preserve the entry index with an empty interval and cannot be selected.
Invalid weight lists return `Failure := [InvalidCount, WeightOverflow,
NoWeight, Outside]` (`InvalidCount` for empty or >128 weights, `WeightOverflow`
on `U64` overflow, `NoWeight` when total is zero).

- `WeightedTable.lookup_ticket(table, ticket)` resolves a single ticket in `[0,
table.total)` directly against a pre-validated `Table`, returning
  `Failure.Outside` for out-of-range values instead of wrapping.
- `WeightedTable.select(weights, ticket)` validates `weights` with `layout` and
  resolves a single ticket via `lookup_ticket`.
- `WeightedTable.select_many(weights, tickets)` resolves up to 128 tickets
  against one validated layout, retaining order and repeated tickets, returning
  `Try(List(Try(U64, Failure)), BatchFailure)` with `BatchFailure :=
[TooManyTickets, InvalidWeights(Failure)]`. A ticket outside the range fails
  only its own inner result (`Failure.Outside`); invalid weights or >128
  tickets fail the outer request. An empty ticket list still validates
  `weights`.

### Disabled rewards keep their original indices

For a nonmonetary reward list containing a coin, a disabled key, and a badge,
weights `[3, 0, 2]` produce five tickets. Tickets 0, 1, and 2 select the coin
(index 0); tickets 3 and 4 select the badge (index 2). The disabled key still
occupies index 1 but its ticket interval is empty. Ticket 5 is out of range.

For a deterministic replay, interpret a stored ticket against the same ordered
reward table used to record it. If rewards or weights change, retain the
original table or its version so old tickets can still be interpreted. The
ticket alone does not identify the original reward.

## Testing

From `pkgs/id` with the pinned Roc toolchain:

```sh
roc test packages/id-odds/tests/package.roc
```

The [consumer suite](tests/package.roc) exposes `Consumer` and `WeightedConsumer`.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
