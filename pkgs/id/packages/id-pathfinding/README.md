# ID pathfinding

`GridPath.shortest(bounds, start, goal, max_visited, walkable)` returns a
shortest equal-cost, four-direction path including start and goal. It visits
neighbors north, east, south, then west, so ties are repeatable. Map bounds
must be nonzero and contain at most 4,096 cells. Keep the walkability
callback pure and stable for the same map snapshot.

The budget counts cells taken from the search queue, including the goal.
Budget refusal returns `SearchLimit`; an exhausted queue returns
`Unreachable`. An out-of-map or blocked endpoint gets a separate diagnostic.
No partial path is returned. There are no diagonal moves, cost weights, or
host calls; a weighted search is separate.

`GridPath.cheapest` searches up to 256 cells with a separate settlement
budget, including the goal. Supply exactly one row-major entry cost per
cell: zero is blocked, 1–65,535 means passable. The start costs nothing;
total cost includes all subsequent cells. For equal frontier costs,
row-major order wins; equal-cost rediscovery keeps the first predecessor.
It uses a bounded scan rather than a heap, so use `shortest` for larger
equal-cost maps. No application uses this helper automatically.

GridPath.reachable returns all cells within an inclusive entry-cost ceiling
from the start, with the same weighted grid and cost bounds as cheapest.
The free start is included, even at cost ceiling zero. Results are sorted
by increasing cost and then row-major index. The separate settlement
budget counts only cells within the ceiling and refuses rather than
returning an incomplete highlighted area.
