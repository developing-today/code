# Directional trace terminal tool

Send line commands to trace the combined arcade directional axes and
the directions held by each source. For example:

    press key e
    press touch e
    release key e
    press pad w
    cancel touch
    blur

The third command still has an east input from touch. The fourth
cancels east and west without throwing away the underlying holds.
Cancel clears one source; blur clears all. Use help to list commands.

The tool accepts deterministic text events, not raw operating-system
input. A transcript can reproduce a control issue without requiring
the same keyboard, controller, or touch device. This example does not
ship in the public arcade. Build and run the smoke transcript in Fleet.

To trace finger ownership, use contact ID DIRECTION and lift ID.
Repeating contact with the same ID simulates a drag. IDs are canonical
unsigned 32-bit decimals. Individual contact events replace aggregate
touch holds; a raw touch press/release switches back and clears tracked
contacts. Keyboard and pad holds survive either switch.
