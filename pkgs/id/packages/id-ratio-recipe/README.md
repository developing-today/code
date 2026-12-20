# ID ratio recipe

`Batch.allocate(weights, units)` apportions whole units using the largest
fractional remainders. For example, `[1, 1, 1]` and `2` yields
`[1, 1, 0]` because ties favor earlier entries. Outputs sum to the exact
requested total on success. Zero weights get zero; input order is retained.

Supply at most 64 weights and at least one positive weight. A zero-sized
batch with positive weights produces zeros. If adding the weights or
multiplying any weight by the requested units would exceed `U64`, the
function returns `Overflow`. A caller with large common factors can reduce
the weights first. The helper does not convert physical units or change
existing app behavior.

Use `Batch.allocate_reduced` to reduce large, proportional weights before
allocating. It divides all weights by their common divisor without
changing order, ties, zero weights or quotas. This can avoid intermediate
overflow for inputs such as two equal maximum weights. If the reduced
sum or a reduced product still exceeds `U64`, it returns `Overflow`.
The original `Batch.allocate` keeps its existing checked-input behavior.
