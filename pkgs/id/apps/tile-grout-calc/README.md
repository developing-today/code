# Tile & Grout Coverage Estimator

[Open Tile & Grout Calculator](https://id-launchpad.developing-today.workers.dev/try/#tile-grout-calc) or enter `tile 3 4 30 10 3 10 12`. A 3 x 4 m floor with 30 x 30 cm tiles at 10% waste needs 147 tiles: 12 m2 / 0.09 m2 per tile = 133.33, x 1.1 for waste = 146.67, rounded up. At 12 tiles per box that is 13 boxes, and 3 mm joints 10 mm deep take 2.40 L of grout under the model below.

Enter floor length and width in metres (0.01-99.99), a square tile size in centimetres (1-200), a whole waste percentage (0-100), joint width (1-50 mm) and depth (1-100 mm), and tiles per box (1-999). Waste applies before rounding up to whole tiles. Grout volume model: the joints form a two-direction grid, so grout volume = floor area x 2 x joint width x joint depth / tile size, reported in litres - a planning estimate, not a substitute for the grout maker's coverage chart.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.
