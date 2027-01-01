# Chomper Maze rules

A pure 7×7 turn-based maze chase. Load a flat ASCII map with a closed wall
border, (P) and (G) spawns, pellets and power pellets. The ghost takes a
deterministic shortest path via north/east/south/west ties and flees along
the largest reachable neighboring distance while powered. A waiting turn
still lets the ghost move. Blocked commands leave the state untouched.

Pellets award 10, power pellets award 50 and power lasts four turns including
pickup. A powered contact awards 200 and respawns the ghost. Unpowered
contact loses; the final pellet otherwise wins without another ghost move.
This package is the pure zero-dependency rules core (no clock, terminal, or sprites); the companion `roc-stdio` terminal host lives in [`../../examples/chomper-maze-stdio/README.md`](../../examples/chomper-maze-stdio/README.md).

Ghost decisions use one flood of the player's connected area, adding each
reachable cell to the frontier once. Ghost selection preserves the existing
north/east/south/west tie order for chase and flee. An isolated ghost stays
put. The rules and checkpoint replay format do not change.

`Maze.legal_moves(state)` lists accepted controls in north, east, south,
west, wait order, without consuming a turn. A won or lost maze has no
accepted controls. A blocked direction is omitted, but a move that
would put the player in danger can still be legal.

## Public API (`Maze`)

Exported by [`package.roc`](package.roc) (`package [Maze] {}`) from [`Maze.roc`](Maze.roc):

- **Types**: `Direction` (`North`, `East`, `South`, `West`, `Wait`), `Status`
  (`Playing`, `Won`, `Lost`), `State` (`tiles`, `player`, `ghost`, `spawn`,
  `power`, `points`, `status`), and `Failure` (`BadLayout`, `BadState`,
  `Blocked`, `Finished`).
- `Maze.from_map(raw)` parses a 49-byte row-major ASCII layout (`#`, `.`, `o`,
  space, one `P`, one `G`, closed border, at least one pellet) or returns
  `Err(Failure.BadLayout)`.
- `Maze.remaining(state)` counts remaining pellets and power pellets.
- `Maze.legal_moves(state) -> Try(List(Direction), Failure)` validates the state (returning `Err(Failure.BadState)` if malformed) and returns accepted directions without advancing a turn.
- `Maze.play(state, direction)` validates state/openness and evaluates one turn,
  returning `Err(Finished)`, `Err(BadState)`, or `Err(Blocked)` on refusal.

## Testing

Run with the repository-pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-chomper-maze/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-chomper-maze/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-chomper-maze/tests/package.roc
```

The [package manifest](package.roc) has 0 inline `expect` checks, and the [consumer test manifest](tests/package.roc) (`chomper: "../package.roc"`) exposes [`tests/Consumer.roc`](tests/Consumer.roc) (14 `expect`s).

## Host ABI & Platform Contract

`id-chomper-maze` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Maze]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [`id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
