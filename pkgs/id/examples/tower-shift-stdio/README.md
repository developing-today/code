Tower Shift
===========

A standalone terminal Tower of Hanoi puzzle. Choose three, four or five
disks with 3, 4 or 5. Move the top disk with ab, ac, ba, bc, ca or cb.
The first number is the peg’s top. No larger disk may cover a smaller
one; move the whole stack to C. Rejected moves do not consume turns.
Try to match the displayed target of 7, 15 or 31 moves.

Build and run on the development shell with bash build.sh and ./tower-shift.
The native smoke plays each size from start to solved.

Type moves for valid moves on the current board without taking a turn.

### Portable practice checkpoints

Type `checkpoint` to print a `TS1|size|moves` token. Copy it and paste
`load|` followed by the token into a fresh or existing terminal session.
For example, `load|TS1|4|ab,ac` restores a four-disk attempt after two
legal moves. A dash represents an empty move history. Illegal or malformed
transcripts leave the current game untouched. These are local practice
snapshots, not verified scores.

Type `undo` to undo the most recent accepted turn, including after loading
a checkpoint or solving the puzzle. Refused moves are not recorded, and
restarting or choosing a different disk count clears the undo history.

Type `hint` to see one legal move toward putting the stack on C without
moving anything. Suggestions still work after a detour, though they may
not be the shortest path from a nonstandard position.
