# ID odds helpers

`DiceSum.distribution(dice, sides)` counts the possible sums of up to
16 independent fair dice with 1–12 faces. Counts are indexed by
`sum - minimum`; `count_at` returns zero outside that range. Divide a
count by `total` if you need a probability. For two six-sided dice there
are 36 equally likely outcomes, and six yield a sum of seven.

Zero dice produce one outcome at zero. The maximum distribution has 177
bins, and all counts and totals fit `U64`. This package counts outcomes
for game balancing or fixtures; it does not roll dice, model dependent
dice, or change existing games.

`DiceSum.count_between` sums the counts in an inclusive score range
from a generated distribution. It accepts bounds outside the support,
including the maximum U64, without extending the stored histogram.
Reversed or wholly disjoint intervals count zero; the denominator
for a probability remains the distribution's original total.

WeightedTable.layout converts 1–128 reward weights into half-open ticket
intervals, in original order. Zero weights preserve the entry index but
cannot be selected. A zero total or overflowing sum is refused. Pass an
already bounded ticket in [0, total) to WeightedTable.select. It rejects
out-of-range values instead of wrapping. The library takes no random
input by itself and does not change or integrate with any game.

`DiceSum.sum_at_rank` maps a zero-based rank in the sorted outcomes back
to its sum without expanding the histogram. For 2d6, rank 0 is sum 2,
ranks 15–20 are sum 7, and rank 35 is sum 12. It rejects ranks at or above
the total. This is an exact, deterministic lookup for nonmonetary game
balancing and fixtures; it does not generate a rank or roll dice.

`DiceSum.modal_sums` returns all equally likely most-common sums from
a generated distribution, in ascending order. Its `ways_per_sum`
counts each returned sum separately: 2d6 has mode 7 with six outcomes;
1d6 ties across all six sums with one outcome each. Use the generated
distribution's total as the denominator for the probability of one mode.

### Disabled rewards keep their original indices

For a nonmonetary reward list containing a coin, a disabled key, and a
badge, weights `[3, 0, 2]` produce five tickets. Tickets 0, 1, and 2
select the coin (index 0); tickets 3 and 4 select the badge (index 2).
The disabled key still occupies index 1 but its ticket interval is
empty. Ticket 5 is out of range.

For a deterministic replay, interpret a stored ticket against the same
ordered reward table used to record it. If rewards or weights change,
retain the original table or its version so old tickets can still be
interpreted. The ticket alone does not identify the original reward.

`WeightedTable.select_many(weights, tickets)` resolves up to 128 tickets
against one validated layout, retaining order and repeated tickets. A
ticket outside the range fails only its own result; invalid weights or
an oversized batch fail the outer request. An empty ticket list still
validates the weights. The helper does not generate tickets.
