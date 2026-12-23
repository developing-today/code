# Seven-piece local geometry

`PieceCells.cells` returns the four occupied cells of one piece in
top-left-origin local coordinates, with y increasing downward. Spawn,
right, reverse and left correspond to successive clockwise orientations.
The I piece uses a 4×4 frame; the centered five J/L/S/T/Z pieces use a
3×3 frame; O retains its footprint. Orientation is deterministic and
preserves four distinct cells. This package does not apply wall kicks
or test board collision, spawning, gravity, bags or line clearing.

`Well` stores exactly 20 row masks with 10 valid bits per row. Column
zero is the low bit. Construct boards with `Well.empty` or
`Well.from_rows(rows)` (rejecting non-20-row inputs or masks above `1023`
with `Err(InvalidRows)`), and read masks back with `Well.row_masks`.
`can_place` tests one visible placement, and `hard_drop` locks four new
cells on a copy of the board after falling straight down from a valid
placement (`Err(CannotPlace)` on refusal). Invalid initial placements are
refused without changing the input. There are no hidden spawn rows or wall kicks.

`Well.clear_full` removes every full visible row in one step and returns
the original zero-based row indices, top to bottom. Surviving rows keep
their order and empty rows are inserted above them. This operation is
separate from locking and does not score a clear.

Bag.draw returns a seeded permutation of all seven pieces and the next generator seed. Pass next_seed to continue with another bag. Intended for reproducible gameplay, not security.

`Game.new(seed)` starts a deterministic turn-based run on `Well.empty`,
while `Game.start_on(seed, board)` starts a seeded run on a supplied
validated `Well.Board`. Call `Game.drop(state, facing, column)` to drop
the current piece (`Err(GameOver)` or `Err(InvalidDrop)` on refusal),
clear completed lines, and expose the next piece. Center spawn is checked
after compaction for a top-out. There is no real-time clock, input host,
kick table, or scoring system.

Replay.play recomputes a run from seed and up to 256 facing/column choices. It returns the final board and exact turn receipts, or the first refused index, without trusting saved state. No host or score system is changed.

`Game.next_three` previews the next three pieces without altering state. It can
cross a bag boundary, using the existing seed, and returns none after top-out.

`Score.audit(seed, moves)` explains a replay-derived score. It separates
hard-drop points from line-clear points, counts one-through-four line
clears, and reports the longest streak of consecutive clearing drops.
Invalid or oversized replays are rejected before scoring. Existing
`Score.evaluate` still returns the same points, lines and turns. This is
local-only verification, not a hosted score or leaderboard.
