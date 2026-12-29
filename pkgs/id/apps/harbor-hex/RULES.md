# Harbor Hex: first playable rules slice

This file fixes the board rules for the first game in code#23601. The game is a two-seat connection game on a radius-two hex board (19 cells). X owns the west and east docks; O owns the north and south docks. Each cell is a neutral hex with a fork channel joining two adjacent edge faces: `q` joins the q and r faces, `r` joins r and s, and `s` joins s and q, so routes can turn and detour instead of only running straight.

On a turn, the active player chooses one neutral hex and turns its channel to one of the three forks. That move claims the hex for the player. A claimed hex cannot be turned again. Two neighboring hexes connect only when both channel ends meet across their shared edge. A player's route must stay on that player's claimed hexes and connect both of that player's docks. The first route wins; if every hex is claimed without a route, the game is a draw.

The first implementation slice should make the board geometry and route oracle a pure function of the saved model. Inputs name an axial coordinate and a fork (`q`, `r`, or `s`); invalid coordinates, occupied cells, invalid forks, and moves after a result leave the model unchanged. A successful move increments the ply count exactly once. Replaying the same move sequence from the initial state must produce the same model and result.

## Test oracle

The oracle is the graph implied by the rules above: a hex contributes its two fork faces; adjacent cells are joined iff both open the shared face, and a dock connects only through a face opening on its shore; a win exists iff a graph component contains a matching pair of owned docks. Tests should compare the game result with an independent breadth-first search over that graph, including a path that touches only one dock, a path that touches both, a mismatched shared edge, an opponent-owned interruption, an invalid move, and a full-board draw.

The Roc core remains pure and shared by the ID world and browser WASM hosts. Seat assignment, stale-turn rejection, versioned snapshots, records, manual step controls, touch layout, and compiled-host checks are required before the Harbor Hex box in code#23601 is checked.
