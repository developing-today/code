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
