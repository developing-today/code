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
