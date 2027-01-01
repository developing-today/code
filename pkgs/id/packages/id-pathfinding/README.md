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

GridPath.flow_to returns a cost and next step toward a single goal for
each reachable cell. Reverse traversal charges the entry cost of the
next cell, even when costs are asymmetric across an edge. The goal is
free in its own entry and tagged AtGoal. Cells settle by cost then row
order, ties keep the first next step, and exhausting the settlement
budget refuses the entire field. Blocked and disconnected cells are omitted.

Use GridPath.flow_to_any for a shared field toward any of 1–256
destinations (including duplicate entries). Each destination is a zero-cost
seed; each other reachable cell points toward a cheapest destination by
entry cost. Reordering the inputs does not change ties or results. Any
out-of-grid or blocked goal fails the whole request, and the settlement
budget still counts all emitted positions, including goals.

GridPath.cheapest_astar uses an admissible Manhattan-distance lower bound
multiplied by the smallest passable entry cost. It returns the same optimum
cost as cheapest on the same accepted map when both budgets suffice.
Equal-cost paths can differ: the estimated total is compared first, then
estimated distance cost and row-major position. The same 256-cell input
limit applies and the goal consumes a settlement. Neither API returns a
partial path after exhaustion.

Use `GridPath.route_from_flow` to turn a cached flow field into one
route without running another search. It includes start and goal in its
explicit cell budget and reports the field's entry cost from the start.
Duplicate/outside field entries or a missing, non-cardinal, or
non-decreasing step on the chosen route are refused. This is not a
substitute for recomputing the field when map costs change.

`GridPath.routes_from_flow(bounds, starts, max_cells, field)` indexes one
field for up to 16 starts. It returns per-start results in input order,
with an independent cell budget for each route. An individual outside,
unreachable, malformed route chain or over-budget start does not discard
the others. Invalid shared bounds or field indexing fail the whole batch.

### Refresh a cached flow field

Reuse a field while bounds, entry costs and destination set are unchanged,
even when a unit's starting cell changes. On a three-cell corridor with
the goal at the far end, a unit starting at the near end needs a route
budget of three cells; a unit starting at the middle needs two.

If the middle cell becomes blocked, the old field can still describe
a structurally valid route through it. Recompute on that map change:
the near end is now unreachable. Route reconstruction only checks the
supplied field; it does not read fresh terrain costs. If you validate a
reconstructed walk against current costs instead, a passing validation
still does not prove that the walk remains cheapest.

`GridPath.route_cost(bounds, route, costs)` validates and prices a supplied
walk on the current weighted grid without searching. The starting cell
must be passable but costs nothing. Each later cardinal entry is charged,
including revisits; length is limited to 1–256 cells. Empty, oversized,
out-of-grid, blocked, and non-cardinal routes are refused.

`GridPath.route_prefix(bounds, walk, costs, budget)` returns the longest
affordable prefix of a supplied walk, including the free starting cell.
It validates the whole walk before returning a preview, including steps
beyond the budget. It never searches for a different or cheaper route.

### Preview a walk with a movement allowance

On a one-row grid with entry costs `[9, 2, 7, 1]`, the walk from the
first cell through the fourth costs 10: it charges 2, 7, and 1, but not
the starting cell's 9.

- With a movement allowance of 8, `route_prefix` returns the first two
  cells and cost 2. It stops before the third cell because entering
  it would bring the total to 9. It cannot skip the third cell to
  reach the cheap fourth cell.
- With allowance 9, the prefix includes the third cell. This is still
  a preview of the supplied route, not a new search.
- Use `GridPath.walk_budget` to explain why a prefix ended. On the same
  walk with allowance 8, it returns 6 unspent points and `NeedMore(1)`:
  the next entry costs 7. That one point is the shortfall for the next
  cell, not for the entire route. `Fits` means every step is affordable.
  The full walk is validated even when the budget would stop early.
- Use `reachable` to highlight every cell the unit could reach on a
  different walk, or `cheapest` to find a new route to one destination.
  Their separate settlement budget limits search work, not movement
  cost. A settlement refusal does not mean that the unit ran out of
  movement.

Keep the grid snapshot consistent between display and any later move.
If the map changes, validate the route again against current costs.

### Grid geometry, walk-budget helpers, and exported types

- **Geometry & walk helpers**:
  - `GridPath.in_bounds(bounds, cell)` — whether `cell` lies within `[0, bounds.columns) x [0, bounds.rows)`.
  - `GridPath.cell_count(bounds)` — total number of cells (`columns * rows`), or `0` when empty.
  - `GridPath.manhattan_distance(a, b)` — exact L1 cardinal distance between two cells.
  - `GridPath.is_cardinal_adjacent(a, b)` — whether `manhattan_distance(a, b) == 1`.
  - `GridPath.step_count(cells)` — number of cardinal transitions (`len - 1`, or `0` for `0..1` cells).
  - `GridPath.walk_fits_budget(summary)` — whether `summary.stop` is `WalkStop.Fits`.
  - `GridPath.budget_shortfall(summary)` — additional budget required for the first unaffordable entry, or `0` when the full walk fits.
- **Exported nominal types**: `Bounds`, `Cell`, `Failure`, `WeightedFailure`, `WeightedPath`, `Reach`, `Direction`, `Flow`, `MultiFailure`, `FlowRouteFailure`, `BatchRouteFailure`, `RouteCostFailure`, `WalkStop`, and `WalkBudget`.

## Verification

Run with the repository-pinned Roc compiler on Fleet:

```sh
roc test pkgs/id/packages/id-pathfinding/tests/package.roc
```

The package exports `GridPath` and `Heuristic`. The latter provides
Manhattan, Chebyshev, scaled octile and squared Euclidean distance helpers,
weighted Manhattan distance and four-way and eight-way adjacency predicates.

The consumer package runs `GridPathFlow0716z` and `Heuristic2320z`
alongside `Consumer`, `MultiFlowConsumer` and `AstarConsumer`.
`GridPathEdge1925z` covers additional grid and routing boundaries.

### Package manifest, ABI boundary & test inventory

- **Package manifest (`package.roc`)**: Declares `package [GridPath, Heuristic] {}` with zero external dependencies.
- **Direct package check & inline tests**: In addition to the consumer suite above, run:

  ```sh
  roc check pkgs/id/packages/id-pathfinding/package.roc
  roc test pkgs/id/packages/id-pathfinding/package.roc
  ```

- **Expect inventory (`92` total)**: `24` inline `expect` tests in the package modules (`GridPath.roc`: `12`, `Heuristic.roc`: `12`) plus `68` consumer `expect` tests under `tests/package.roc` (`Consumer.roc`: `34`, `MultiFlowConsumer.roc`: `14`, `AstarConsumer.roc`: `8`, `GridPathEdge1925z.roc`: `4`, `GridPathFlow0716z.roc`: `4`, `Heuristic2320z.roc`: `4`).
- **Host ABI & capability boundary**: Pure Roc library package with no `app.toml` manifest, no `plaza_*` or `web_*` Wasm exports, and no [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability requests; callers bind it inside their own pure guest modules (see [Plaza ABI v1](../../examples/roc-world/ABI.md)).

### Scheduled CI coverage

Tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md): covered by the daily `id` check workflow ([`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml), `08:41 UTC` / `workflow_dispatch`) and the daily Roc game check workflow ([`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml), `07:17 UTC` / `workflow_dispatch`).
