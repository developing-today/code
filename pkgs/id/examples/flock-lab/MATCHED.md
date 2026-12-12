# Equal CPU budgets for flock traversal

Issue [#22796](https://github.com/developing-today/code/issues/22796) follows the four-path comparison in the [lab](README.md). The question is whether a difference survives giving all stores the same host CPU allowance, spatial field calculation and motion law. Keep that decision separate from the UI. Leave the four original backends selectable.

Use the existing packed serial implementation as a reference. Start each process with a packed snapshot. Construct the target world and bind the query cache to that world. Measure the build, each tick and the first tick after switching. Export each bird's x, y, vx and vy in stable order only after timing. One wrong tuple invalidates the run.

Use the seeded uniform population and a second start with all positions folded into one cell. Resolve the grid before writing positions. Only resolution and movement parallelize, so no unordered floating-point reduction or per-worker scratch grid is necessary.
