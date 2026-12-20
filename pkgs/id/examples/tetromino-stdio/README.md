# Native tetromino player

Build using ID's usual Roc environment with `bash build.sh`, then run
`./tetromino-stdio`. Enter `drop 0 spawn` to drop the current piece, or
`help` for all facing names. The board advances one command at a time.
`restart` repeats the original seed. Use `quit` to exit.

This standalone terminal example isn't in the Launchpad catalog. It does
not implement a clock, scoring, or wall kicks. Run the native transcript
with `python3 -B smoke.py ./tetromino-stdio` after building.

Type save to print a copyable checkpoint and load followed by that TET1
token to reconstruct the board from its seed and accepted commands. A bad
or impossible checkpoint leaves the current board unchanged. The example
does not write files, and limits each portable run to 256 accepted turns.

Use preview with the same column and facing as drop to show the landing
outline (o) and prospective line clears. It does not consume a piece,
change the locked board, or enter the checkpoint. Hide clears the
outline; a successful drop, restart, or restore also clears it.

Type score to show the replay-derived total, cleared lines and accepted
turns. The rules award two points per hard-drop row and 100, 300, 500 or
800 for clearing one through four lines in the same turn. The checkpoint
does not contain a score; replay computes it again after load.

Use `next` to see the next three pieces without committing a drop. It does not
change the board, landing preview, score or portable checkpoint. Restoring a
checkpoint reconstructs the same preview; ended runs report it unavailable.

`undo` removes the last accepted drop in this local practice player. The board,
score, next pieces and save token all rewind together. It works after loading a
checkpoint and can be repeated until the initial board. A preview is cleared on
successful undo; there is no new save format or ranked undo.

Use `seed` to show the number for your current piece sequence. Give that
number to another player using the same version: `challenge 42` starts a
fresh board and reproduces the sequence, without importing any moves,
points, or preview. Starting a challenge replaces the current local run;
save a TET1 checkpoint first if you want to return to it.

Use `breakdown` to see points from hard drops and line clears, a clear
histogram, and the best clearing streak. `audit <TET1 checkpoint>` verifies
another local replay without loading it or touching the current game.
The original `score` output and TET1 format remain unchanged. This is a
local explanation, not a submitted or published score.
