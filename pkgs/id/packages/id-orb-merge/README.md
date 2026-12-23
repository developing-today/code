# Orb Merge contact phase

`Contact.check(orbs)` validates the canonical input guard (at most 64 orbs;
`Failure` is `TooMany`, `BadOrb(U64)`, or `NonCanonicalOrder(U64)`),
`Contact.radius(tier)` maps tiers 1–10 to integer radii (returning `BadTier`
otherwise), and `Contact.resolve(orbs)` handles one contact after a host has
moved orbs.
Orbs have strictly increasing nonzero IDs, integer centers from 0 to 65,535,
and tiers 1–10. A pair at the exact radius sum counts as touching. A tier-10
orb never merges beyond the cap. Ties choose the lowest lexicographic ID
pair, retain the smaller ID, and use the floor of each midpoint coordinate.
Later chain merges are separate ticks. The resulting score delta is the
new tier squared. This module does not integrate velocity or gravity,
resolve unequal-body collisions, move walls, or render the game.

`Drop.land(arena, orbs, piece)` (returning `BadArena`, `BadPiece`, `BadStack(Contact.Failure)`, `Outside(U64)`, `Full`, or `TopOut` on failure) computes the first vertical landing against the floor or any
existing circle. Side-wall clipping, highest support, stable support ties
and top-out are explicit. Integer vertical contact rounds down by less than
one unit when necessary so the contact resolver sees the settled overlap.
It does not simulate sideways bouncing, settling the stack, or real time.

`Game` (`Game.new(seed)`, `Game.preview(state)`, `Game.play(state, x)` returning
`Outcome` `Placed` / `Joined(U64)` / `Blocked` or `Failure` `Ended` / `TurnLimit`
/ `BadState` / `BadColumn`, and `Game.arena`) composes a seeded three-orb preview,
an 800×900 arena, a vertical drop,
and at most one same-tier merge per turn. The preview never advances the seed.
A blocked drop tops out without consuming a turn or orb. Clamp a newly merged
larger orb inside the arena; other settled orbs are unchanged. A run permits
256 accepted drops. This is a discrete puzzle core, not a rigid-body simulator.
