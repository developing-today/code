# Bastion Turn: Terminal rescue puzzles

Guide the rover through three 4-by-4 flood rescue maps. Seal both valves,
then reach the exit before the deadline. The grid shows next turn's
flooding as `~`; wait on a safe tile for a route to reopen. Moving through
a wall, outside the board, or into a flooded tile is refused without
spending a turn. A move that reaches the exit with both valves closed
wins, including on the last turn.

- `n`, `e`, `s`, `w`: move.
- `seal`: close the valve under the rover.
- `wait`: pass one turn safely.
- `canal`, `relay`, `tidegate`: choose a map. `restart` resets the current map.
- `help`, `look`, `quit`: inspect the controls, refresh, or leave.

Use the pinned ID Explorer starter toolchain on a Fleet runner:
`bash build.sh` then `python3 -B smoke.py ./bastion-turn`.
This terminal example has no hosted catalog, online scores, or save files.

Type `checkpoint` to copy a local BT1 practice token. In a fresh session,
paste `load|` followed by the token, for example
`load|BT1|canal|s,seal`. The rescue is reconstructed from accepted orders,
including its tide timing. Invalid checkpoints leave the current mission
unchanged. These tokens are not public scores or evidence of who played.

Tidegate has paired flood cells and a 12-turn limit. After sealing the
second valve, use the forecast to find an open route to the opposite exit.

Type `orders` to see safe choices for the next turn, including whether
you can wait or seal a valve. It changes neither the board nor the
clock. It doesn't choose a route or reveal a hidden objective.

In terminal practice, `undo` reverts the latest accepted order, including
sealing a valve, evacuation, or the last turn before timeout. Refusals do
not enter history. You can undo after loading a checkpoint; the next
checkpoint reflects the shortened history. Undo does not submit a score.

Ask for `hint` in practice to see only the first order in one shortest
remaining rescue plan. It does not advance the flood or change a checkpoint.
If no route fits before the deadline, use `undo` or `restart` to try again.
`orders` still lists all immediately legal choices without solving the map.
