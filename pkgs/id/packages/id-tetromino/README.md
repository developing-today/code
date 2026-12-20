# Seven-piece local geometry

`PieceCells.cells` returns the four occupied cells of one piece in
top-left-origin local coordinates, with y increasing downward. Spawn,
right, reverse and left correspond to successive clockwise orientations.
The I piece uses a 4×4 frame; the centered five J/L/S/T/Z pieces use a
3×3 frame; O retains its footprint. Orientation is deterministic and
preserves four distinct cells. This package does not apply wall kicks
or test board collision, spawning, gravity, bags or line clearing.

`Well` stores exactly 20 row masks with 10 valid bits per row. Column
zero is the low bit. `can_place` tests one visible placement, and
`hard_drop` locks four new cells on a copy of the board after falling
straight down from a valid placement. Invalid initial placements are
refused without changing the input. There are no hidden spawn rows,
wall kicks or line clears in this slice.
