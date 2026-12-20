# Bastion Turn rules

A turn-based flood rescue puzzle on two 4-by-4 maps. Forecasts show which
spaces will flood on the next turn. Move, wait out a pulse, or stand on an
unsealed valve and seal it. Seal both valves then reach the marked exit
before the time limit. Walls and flooded destinations refuse the command
without changing your position or consuming a turn. Completing a rescue
on the final allowed turn still counts.

The rules use only a turn counter and explicit orders. The two layouts
have different entry/exit points and flood corridors. This slice is the
pure rules package and tests; no terminal, shared replay, or hosted game
is provided yet.

`Bastion.replay` reconstructs a mission from its accepted order list.
It refuses a list longer than the mission limit or reports the first
illegal order by its one-based position. There is no partial result
on refusal. A completed evacuation and an accepted run that ends at
the deadline are both replayable. This does not write a saved game or
publish a score.
