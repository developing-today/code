# Chomper Maze rules

A pure 7×7 turn-based maze chase. Load a flat ASCII map with a closed wall
border, (P) and (G) spawns, pellets and power pellets. The ghost takes a
deterministic shortest path via north/east/south/west ties and flees along
the largest reachable neighboring distance while powered. A waiting turn
still lets the ghost move. Blocked commands leave the state untouched.

Pellets award 10, power pellets award 50 and power lasts four turns including
pickup. A powered contact awards 200 and respawns the ghost. Unpowered
contact loses; the final pellet otherwise wins without another ghost move.
This package has no clock, terminal, sprites, or hosted game.

Ghost decisions use one flood of the player's connected area, adding each
reachable cell to the frontier once. Ghost selection preserves the existing
north/east/south/west tie order for chase and flee. An isolated ghost stays
put. The rules and checkpoint replay format do not change.

`Maze.legal_moves(state)` lists accepted controls in north, east, south,
west, wait order, without consuming a turn. A won or lost maze has no
accepted controls. A blocked direction is omitted, but a move that
would put the player in danger can still be legal.

## Public API (`Maze`)

- **Types**: `Direction` (`North`, `East`, `South`, `West`, `Wait`), `Status`
  (`Playing`, `Won`, `Lost`), `State` (`tiles`, `player`, `ghost`, `spawn`,
  `power`, `points`, `status`), and `Failure` (`BadLayout`, `BadState`,
  `Blocked`, `Finished`).
- `Maze.from_map(raw)` parses a 49-byte row-major ASCII layout (`#`, `.`, `o`,
  space, one `P`, one `G`, closed border, at least one pellet) or returns
  `Err(Failure.BadLayout)`.
- `Maze.remaining(state)` counts remaining pellets and power pellets.
- `Maze.legal_moves(state)` returns accepted directions without advancing a turn.
- `Maze.play(state, direction)` validates state/openness and evaluates one turn,
  returning `Err(Finished)`, `Err(BadState)`, or `Err(Blocked)` on refusal.
