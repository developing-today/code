# Seven-piece local geometry

`PieceCells.cells` returns the four occupied cells of one piece in
top-left-origin local coordinates, with y increasing downward. Spawn,
right, reverse and left correspond to successive clockwise orientations.
The I piece uses a 4×4 frame; the centered five J/L/S/T/Z pieces use a
3×3 frame; O retains its footprint. Orientation is deterministic and
preserves four distinct cells. This package does not apply wall kicks
or test board collision, spawning, gravity, bags or line clearing.
