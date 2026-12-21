# Eight Queens

Place 8 queens on an 8×8 board so that no queen attacks another — no two share a row, a column, or a diagonal. There are 92 solutions.

## Play

- Send two digits `rc` (row and column, each 0–7) to place a queen on that square; send the same square again to remove it.
- The board shows the queens, how many are placed, and how many attacking pairs (conflicts) remain.
- `undo` removes the last queen placed; `reset` clears the board.
- When all 8 queens stand with zero conflicts, the solution is recorded. The save keeps every distinct solution you have found, so the counter tracks how many of the 92 you have found across sessions.

## Portability

This solo puzzle has no timer or network seats. The save stores the placed queens in move order plus the found-solution keys (each key is the queen's column for rows 0–7). Loading replays the placements and checks the exact encoding; bad data restarts with an empty board.
