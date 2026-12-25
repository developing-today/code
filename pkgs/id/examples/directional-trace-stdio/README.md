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
`cancel <key|pad|touch>` clears one source; `blur` clears all.
Valid sources are `key`, `pad`, and `touch`; valid directions are `n`,
`e`, `s`, and `w`. Also accepts `look` (or a blank line), `help`, and
`quit` (`BYE directional-trace`). Each command prints a 3-line frame:
`INPUT x=<x> y=<y>` (east and south are `+1`; west and north are `-1`),
`key=<NESW> pad=<NESW> touch=<NESW>` (held letter or `-`), and a reply.

The tool accepts deterministic text events, not raw operating-system
input. A transcript can reproduce a control issue without requiring
the same keyboard, controller, or touch device. This example does not
ship in the public arcade. Run the pinned native build and smoke transcript through Fleet:
`cd ../id/examples/directional-trace-stdio && bash build.sh &&
python3 -B smoke.py ./directional-trace` inside
`pkgs/id-explorer/starter-tools.nix` (prints
`ID_DIRECTIONAL_TRACE_NATIVE_OK` and `ID_DIRECTIONAL_TRACE_CONTACTS_OK`).

To trace finger ownership, use `contact <id> <n|e|s|w>` and `lift <id>`.
Repeating `contact` with the same ID simulates a drag and works even at
the 16-contact capacity limit (new IDs beyond 16 return
`ERROR too many contacts`). IDs are canonical unsigned 32-bit decimals
(`0`–`4294967295`, 1–10 ASCII digits with no leading zeros). Calling
`lift <id>` outside tracked-contact mode leaves state unchanged and
replies `No tracked contacts.`. Individual contact events replace
aggregate touch holds; a raw touch `press`/`release` switches back and
clears tracked contacts. Keyboard and pad holds survive either switch.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py).
