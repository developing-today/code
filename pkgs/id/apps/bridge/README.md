# Bridge (bridge)

This first slice adds a deterministic 52-card deal for four Bridge seats. The seed and hand number determine the same shuffled deck on every platform. A seat sees its own 13 cards and only counts for the other hands; the public records contain no card faces. The public deck commitment is published with the deal.

Commands: `as n|e|s|w|spectator`, `new <seed>`, `help`, and `quit`.

The acceptance test uses a permutation oracle: all 52 cards occur exactly once, each hand contains 13, and neighboring seat projections do not reveal one another's hand.

Auction, dummy play, trick play, scoring, and post-hand reveal remain the next slices.
