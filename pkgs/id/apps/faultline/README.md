# Faultline

Reach three trapped miners (`M`) and guide them to the lift (`H`) on the 13 × 9 mine map. You start at the lift, marked `@`. Type one command per turn.

| Input | Effect |
| --- | --- |
| `w` `a` `s` `d` | Move north, west, south, east respectively |
| `x` | Wait one turn |
| `reset` | Rewind this mine |

The two fault lines are moving tunnels. Avoid both the boulder (`O`) and its next position (`+`). Wait for an opening before crossing. A wall (`#`) or map edge blocks a move without using a turn. The seed changes the timing.

Start with 74 air. Fresh ground (`:`), miners and air tanks take two air to excavate. A tank (`T`) restores 12 air once. Traversing an open tunnel (`.`) or waiting costs one. Earn 100 per miner and another 100 plus remaining air for returning all three. Reaching home on the last breath counts.

The same pure Roc package powers world, browser and line play. There is no host clock. The F1 save contains a fault offset and a legal move stream bounded by the 98 available units of air. The module tests include a full seed-zero evacuation, collisions, depleted air, repeated visits and invalid replays.
