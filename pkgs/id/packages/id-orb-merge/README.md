# Orb Merge contact phase

`Contact.resolve(orbs)` handles one contact after a host has moved orbs.
Orbs have strictly increasing nonzero IDs, integer centers from 0 to 65,535,
and tiers 1–10. A pair at the exact radius sum counts as touching. A tier-10
orb never merges beyond the cap. Ties choose the lowest lexicographic ID
pair, retain the smaller ID, and use the floor of each midpoint coordinate.
Later chain merges are separate ticks. The resulting score delta is the
new tier squared. This module does not integrate velocity or gravity,
resolve unequal-body collisions, move walls, or render the game.
