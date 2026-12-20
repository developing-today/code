# Chomper Maze terminal game

Eat every pellet and avoid the ghost. Pick up a power pellet to turn the
tables briefly. This is a turn-based chase: the ghost moves once for
each legal move or wait. A wall bump consumes no turn.

Run the native binary and enter north/east/south/west (or n/e/s/w).
Use tutorial for a one-pellet practice board, chase for the default maze,
wait to spend a turn without moving, restart to reset the current board,
and quit to leave. P is your character, G the ghost, X a collision,
a dot a pellet, and o a power pellet. This standalone example is not a
browser app and has no account or leaderboard.

The pinned native build and command transcript run through Fleet:
cd ../id/examples/chomper-maze-stdio && bash build.sh &&
python3 -B smoke.py ./chomper-maze inside pkgs/id-explorer/starter-tools.nix.
