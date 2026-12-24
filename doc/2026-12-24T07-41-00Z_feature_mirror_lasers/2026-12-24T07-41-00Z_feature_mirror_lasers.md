# Mirror Lasers progression

The original guest made every odd seed a solved puzzle and gave all other seeds the same opening move. Fresh runs need a first decision. Players should be able to ask for a nudge and move on without leaving the cabinet.

The guest will select a board from a deterministic sequence using the seed. Each entry starts with a known route through mirrors and forked rays. Rotating a specified subset makes the opening unsolved. The same rotations in reverse form a constructive solution. Keep the first puzzle as the single-move introduction, then vary the positions of the mirrors, splitters and targets. Preserve existing full-grid snapshots, including completed positions, and the familiar rotation command. The next-board command advances the seed without overflowing.

The browser will draw the active rays from the guest and offer one suggested rotation based only on the visible board. The existing player submits moves, saves and replay events. Keep the existing controls for a cached guest during rollout.

## Verified when

Every opening in the sequence is unsolved and can reach all its targets. Roc tests will check each construction and snapshot continuation. A separate board search against the compiled browser guest will check solvability, distinct layouts and interaction through touch and keyboard controls, including completing a stage, restarting and advancing to a different layout.
