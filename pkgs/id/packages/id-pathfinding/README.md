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
