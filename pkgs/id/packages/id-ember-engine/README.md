# Ember Engine core

Gather ore and wood, then build the kiln for six ore and four wood.
Feed one wood to add four units of fuel. Each productive tick consumes
one fuel and one ore for one ingot. Spend four ingots on bellows to
produce two at a time when there is enough ore and storage. Reach
twenty lifetime ingots to finish the first workshop milestone.

Call advance with 1–60 ticks. A dry, blocked or unbuilt workshop still
counts elapsed game ticks but does not burn fuel. Ore, wood, fuel and
stored ingots cap at 999; lifetime ingots and elapsed game ticks saturate.
There are no wall-clock reads, I/O, offline accrual, hosts or deployment.

For local persistence, snapshot and restore use EE1 followed by decimal
ore, wood, fuel, stored ingots, lifetime ingots, ticks, and upgrade level
(0 none, 1 kiln, 2 bellows), separated by colons. The format is canonical.
Restore refuses unknown versions, overflow, invalid field widths, or
inconsistent upgrade and production counts. A snapshot is not proof of
how the player obtained that state.
