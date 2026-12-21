# Slitherlink

A deterministic single-player loop-drawing puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26150).

Draw one closed loop along the edges of the grid. A numbered cell must have
exactly that many of its four sides on the loop; cells without a number may
have any. The loop never branches or crosses itself. The game is won when
every clue is met and the loop edges form one closed cycle.

## Deals

The seed picks a puzzle from the bank (5×5, 7×7 and 10×10) and one of its
eight rotations and reflections. At deal time a propagation solver must
decide every edge from the clues alone, which proves the puzzle has exactly
one solution; a puzzle that fails the check is skipped. The same seed and
size always give the same deal. `init(seed)` deals from every size.

## Controls

An edge is unknown, on the loop, or crossed out. Horizontal edges are
`h <row> <col>`, with row 1 to n+1 (the line of points above cell row
`row`) and col 1 to n. Vertical edges are `v <row> <col>`, with row 1 to n
and col 1 to n+1 (the line of points left of cell column `col`).

| Surface     | Action                                                                                                                                 |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `line h 2 3` draws an edge, `cross v 1 4` crosses one out, `clear h 2 3` makes it unknown again                                        |
| stdio, text | `reset` repeats the deal; `new <seed> [5\|7\|10]` deals again                                                                          |
| web, world  | Primary click cycles an edge unknown, loop, crossed; secondary click crosses or clears it. Pointer `x` and `y` count lattice positions |

Pointer coordinates run from 0 to 2n each way: points sit at even `x` and
even `y`, a horizontal edge at odd `x` and even `y`, and a vertical edge at
even `x` and odd `y`. The view draws `+` for points, `---` and `|` for loop
edges and `x` for crossed edges. Illegal moves (out of range, malformed, an
edge already in that state, or any move after the win) leave the state
unchanged. Crossing edges is optional and only helps you keep track.

## State

`snapshot` holds the seed, the size choice, the move history and the edges;
`restore` re-deals and replays the history, and restores a fresh seed-zero
game if any move does not apply or the edges disagree. `records` shows the
clues and your edges, never the solution.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/slitherlink/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/slitherlink/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/slitherlink/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/slitherlink/stdio/build.sh
node pkgs/id/apps/slitherlink/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.
