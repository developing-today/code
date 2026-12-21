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

Use save to print a portable CM1 token and load <token> to restore the
board by replaying its accepted moves. Undo replays one fewer turn and
works after a win or loss. Blocked moves aren't recorded, and an invalid
token leaves the game in place. Practice stops at 512 accepted turns;
undo or restart to continue.

The pinned native build and command transcript run through Fleet:
cd ../id/examples/chomper-maze-stdio && bash build.sh &&
python3 -B smoke.py ./chomper-maze inside pkgs/id-explorer/starter-tools.nix.

Type moves for an optional one-turn preview. It labels each direction and
wait as blocked, safe for this turn, immediately caught, or round-clearing.
It uses the same rules as playing the move, but does not move the ghost,
use a turn, or add anything to the checkpoint.

Type boards to see the practice progression. After tutorial, try power
to learn when to close in while powered, then chase for the full maze.
The power drill is its own board and checkpoint mode. Switching boards
starts that board fresh; use save beforehand to keep the prior round.

Type records to compare personal bests per board in the current process.
Only cleared rounds qualify; higher score wins, and ties favor fewer
accepted turns. Board switches, restart, undo and load do not erase these
records. Save a cleared replay as CM1 if you want to carry it between
processes, and use record <CM1 token> to check and import that score
without changing your current round. These are local practice records,
not published scores or proof of live play.

Use `audit <CM1 token>` to replay and inspect a separate saved run without
loading it or updating personal records. Append a turn index (0 = starting
board) to inspect an intermediate score, remaining pellets, power and
positions. The entire token must be a valid replay even when inspecting
an early turn. This is local replay inspection, not a public score proof.

The terminal can replay held input from key, pad, and touch. Use
press or release with a source and n/e/s/w, then step to take one turn.
Opposites cancel and diagonals wait for one direction without spending
a turn. Use cancel SOURCE or blur to release holds. Restart, undo and
load clear transient input. CM1 continues to record only actual moves.
This is line-mode input for a standalone game, not device capture.

Use contact ID DIRECTION and lift ID for per-finger scripts. Drag with
the same ID to update that finger; lifting a finger leaves others held.
Raw touch press/release switches out of per-finger mode and clears the
previous touch holds. Keyboard and pad remain independent.
