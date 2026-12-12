# Bridge (bridge)

This first slice adds a deterministic 52-card deal for four Bridge seats. The seed and hand number determine the same shuffled deck on every platform. A seat sees its own 13 cards and only counts for the other hands; the public records contain no card faces. The public deck commitment is published with the deal.

Commands: `as n|e|s|w|spectator`, `bid <1C..7NT|pass|double|redouble>`, `new <seed>`, `help`, and `quit`.

The acceptance test uses a permutation oracle: all 52 cards occur exactly once, each hand contains 13, and neighboring seat projections do not reveal one another's hand. The auction rotates from the dealer (north on the first hand), rejects out-of-turn and non-increasing bids, enforces opposing-partnership doubles and same-partnership redoubles, and closes after three passes following a contract or four opening passes. Auction calls are public in the view/record and survive snapshot restore.

Dummy play, trick play, scoring, and post-hand reveal remain the next slices.
