# Knight's Tour

Move a knight in L-steps (two squares in one direction, one to the side) so it visits every square of the board exactly once. Boards are 8×8 by default, with 6×6 and 5×5 options.

## Play

- The knight starts on a seeded square (the seed modulo the square count); visited squares show their move number.
- Send two digits `rc` (row and column) to move the knight there. Moves that are not an L-step away, or that land on a visited square, are rejected without changing the state.
- `hint` toggles a Warnsdorff hint: the legal move with the fewest onward moves (ties go to the lowest square).
- If no legal move remains before the board is full, the position is a dead end — `undo` takes back the last move, `reset` restarts from the seeded start square.
- `size 5`, `size 6`, or `size 8` starts a fresh tour on that board. Visiting every square wins.

## Portability

This solo game has no timer or network seats. The save stores the board size, the seed, and the moves after the start square as digit pairs. Loading replays the moves and checks the exact encoding; bad data restarts at seed zero on an 8×8 board.
