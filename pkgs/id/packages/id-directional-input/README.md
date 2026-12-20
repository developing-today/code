# Directional input

Pure arbitration for a keyboard, controller D-pad, and on-screen controls.
One source releasing a direction does not cancel another source holding it.
Opposite directions cancel; orthogonal directions produce diagonals.
Coordinates are signed unit steps, east and south positive. Games decide
how to normalize diagonal speed.

The host normalizes one aggregate state per source, including multiple
fingers on the touch surface, before calling set. Call cancel for
controller disconnect or touch cancellation and start on focus loss.
This package does not connect to native input APIs or deploy a host.
