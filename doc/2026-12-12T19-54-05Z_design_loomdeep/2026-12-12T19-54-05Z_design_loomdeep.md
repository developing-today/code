# Loomdeep

A colony game in which players write the working memory of two underground settlements. The same workers that feed the hall can follow a jump into another colony's code. Players can trace each tick, reroute execution, corrupt rival instructions and repair their own.

## Plan

Use ID's Roc world contract for all decisions. The browser draws a live memory inspector, while plain text shows the same instructions and counters on other hosts. A player can change code in the field, choose a preset or send a complete program. Do not run player text as host code.

The short arena ends on collapse or a score comparison. The expedition keeps the same colony across years of harvests, cave-ins, construction and winters. Both support one player against a machine and two participants who commit orders before the clock runs. Keep checkpoints independent of the number of ticks played. Save both the intended program and live memory, worker addresses, the clock, resources and pending orders.

The initial board has 24 cells and at most six instruction fetches per tick. A fixed maximum batch per input keeps client simulation bounded. Use ID world ordering and the same deterministic step on web and native hosts. Measure before adding a second engine or introducing a streaming service.

## Verification

**Verified when:** replaying identical input produces identical world and browser saves and native terminal results. A saved game must continue with the same outcome across a year boundary. Test instruction fetch before writes, program limits, participant separation, invalid saves, simultaneous collapse and arena timeout. Exercise touch controls, editing and restore at phone width and record timings for this workload.

