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
