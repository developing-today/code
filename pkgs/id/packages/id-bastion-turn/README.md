# Bastion Turn rules

A turn-based flood rescue puzzle on three 4-by-4 maps. Forecasts show which
spaces will flood on the next turn. Move, wait out a pulse, or stand on an
unsealed valve and seal it. Seal both valves then reach the marked exit
before the time limit. Walls and flooded destinations refuse the command
without changing your position or consuming a turn. Completing a rescue
on the final allowed turn still counts.

The rules use only a turn counter and explicit orders. The three layouts
have different entry/exit points and flood corridors. This slice is the
pure rules package and tests; no terminal, shared replay, or hosted game
is provided yet.

`Bastion.replay` reconstructs a mission from its accepted order list.
It refuses a list longer than the mission limit or reports the first
illegal order by its one-based position. There is no partial result
on refusal. A completed evacuation and an accepted run that ends at
the deadline are both replayable. This does not write a saved game or
publish a score.

Tidegate has paired flood cells and a 12-turn limit. After sealing the
second valve, use the forecast to find an open route to the opposite exit.

`Bastion.route(state)` returns one shortest accepted plan to evacuate,
or reports no route within the remaining turns. It considers legal orders
in their documented order and deduplicates by cell and sealed valves at
each turn; later turns still count as distinct search layers. It visits
at most 64 different active states per turn, returns an empty plan after
evacuation, and never modifies the supplied practice state. This helper
does not surface hints or submit scores on its own.
