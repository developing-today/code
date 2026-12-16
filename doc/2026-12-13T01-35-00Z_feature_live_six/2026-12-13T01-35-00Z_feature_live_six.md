# Live play for six ID games

The arcade must keep moving when the player releases a control. Use the existing Roc host clock and make time part of the game rules. Wait for the first accepted action before starting a subscription, so players can read the controls and select a level. On each host event advance exactly one beat, independent of the machine clock. Stop on a terminal result. Commands remain immediate and support the original replay routes. On a host without a scheduler, type "tick" to advance one idle beat. No wall-clock timestamp enters a save.

| Game        | Idle rule                                                                                                | Normal interval |
| ----------- | -------------------------------------------------------------------------------------------------------- | --------------- |
| Ribbon Rush | Keep the last heading, including after shedding. Hitting the edge ends the run.                          | 420 ms          |
| Orbit Sweep | Stay in the current lane as stars and debris descend.                                                    | 540 ms          |
| Burrow Bell | The shade keeps hunting while the player stands still. Freezing and the air budget keep counting down.   | 600 ms          |
| Comet Rally | Drive straight at cruising speed. Both opponents advance.                                                | 540 ms          |
| Volt Vault  | Stay put on the ground. Continue in the facing direction while airborne, resolving landings and patrols. | 420 ms          |
| Paper Comet | Glide one column. Folds and dives override the flight path as usual.                                     | 650 ms          |

Level selection also affects clock speed. Old saves retain their original meaning. Burrow Bell uses a dot for waiting and Ribbon Rush uses a dot for an impact at the rim. All other automatic advances serialize as equivalent controls. Pause and Step use the same clock as the rest of the player.

**Verified when** the Fleet run executes pkgs/id-explorer/test/live-six.mjs against the staged web modules. It checks idle and active states, automatic movement, ordinary command equivalence where applicable, canonical restore after every beat, rejection of unrelated events, and shutdown after the last beat. The existing Midway cross-host suite covers the original winning tapes.
