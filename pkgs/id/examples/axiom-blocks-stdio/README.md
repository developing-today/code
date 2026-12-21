# Axiom Blocks terminal example

Build with `bash build.sh` in ID's Roc tooling environment and run
`./axiom-blocks`. Shift word tiles with word <from> <to> on the displayed indices. Move the avatar with n/e/s/w and push the crate to reach the gate after making it a goal.

Type `help`, `restart`, or `quit` at the prompt. Run the transcript with
`python3 -B smoke.py ./axiom-blocks` after building. This example is not registered
in the Launchpad catalog and does not deploy anything.

After solving the first puzzle, type next for a second one. The second
puzzle adds a solid wall rule that must be broken to leave the enclosure.
Restart resets the current level rather than sending you back to level one.

Type undo to reverse the last accepted word shift or object move. This
restores the rules and win state together. Refused commands are never
added to history. Each level keeps up to 64 prior moves; restarting or
advancing resets that level's history.

Puzzle 3 teaches moving the `YOU` rule to an object other than the avatar.
The terminal moves the first object with an active `YOU` rule and refuses a direction
if none exists. Undo restores the rule layout, objects and completion together.

`save` prints an `AX1` practice token. Paste it after `load` to restore the selected
puzzle, word rules, object positions, win state and recent undo steps by replaying
legal turns. Malformed or impossible tokens leave the existing session intact.
A local run records up to 256 accepted actions and retains 64 undo steps. Tokens
can open any of the three puzzles directly; they are not public score proofs.

Use `preview n` (or `e`, `s`, `w`) and `preview word <from> <to>` to
see what would happen before committing a move. The result can show a
blocked action, resulting positions and rule count, or a winning move.
The board, undo history, and AX1 checkpoint stay unchanged until you
submit the action itself.
