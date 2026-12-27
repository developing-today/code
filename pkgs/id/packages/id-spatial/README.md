# ID spatial helpers

`GridLine.trace(bounds, start, finish, max_cells)` returns a discrete line
between two in-bounds cells, in caller order including both endpoints.
A point-to-itself trace needs one budgeted cell. The result contains
`max(dx, dy) + 1` cells, with each axis limited to a 4,096-cell extent.
Over-budget and out-of-grid requests return no partial path.

At a half-cell tie, the higher coordinate is selected; swapping endpoints
reverses the same cells rather than rounding differently. This selects
one sample per major-axis step, not every touched cell. Callers that
disallow seeing through diagonal corners must check those adjacent cells
separately. This package does not choose visibility policies, mutate maps,
or replace fog-of-war or pathfinding.

`Visibility.clear(bounds, start, finish, max_cells, opaque)` adds a simple
view policy over that trace. Interior opaque tiles stop the view; opaque
endpoints can be seen. A diagonal step stops the view if both side-adjacent
tiles are opaque. A single opaque side does not block the gap. Use a pure,
stable opacity callback over the same tile-map snapshot for both directions.
The budget limits trace cells, not callback invocations: a diagonal step can
look at two side tiles in addition to an interior tile. This checks one
line, not a full field-of-view map.

`FieldOfView.scan(bounds, origin, radius, max_trace_cells, opaque)` scans
a Manhattan-radius neighborhood (0–16), clipped to the map. It returns
visible tiles in row-major order and includes the origin. It uses
`Visibility.clear` separately per target, so it applies the same wall
and corner rules. The reported `trace_cells` sums geometric trace lengths
for all candidate tiles, including paths that stop early. An insufficient
aggregate budget fails before querying opacity. This small-area radial
scan does not use shadowcasting or track exploration history.

Fog.empty allocates a row-major exploration map of up to 4,096 tiles.
Pass fresh visible cells from one or more same-team views to Fog.observe
each tick. Newly observed tiles become visible; tiles that leave sight
become explored instead of unseen. Empty observations remove current
sight without deleting history. Input order and overlaps do not matter.
Invalid coordinates, state size, or more than 8,192 entries are rejected
without a partial state. The caller decides team membership, disclosure,
and persistence; the helper does not include any terrain contents.

Use `Fog.changes` for a row-major list of status replacements between two
same-size maps. The renderer can redraw just those cells. There is no
terrain data in the result. If more cells changed than the supplied
budget allows, it reports `ChangeLimit` without returning a partial
update. The caller must still use the correct prior map.

`Fog.apply_changes` rebuilds a map from a canonical redraw list and its
known prior state. It refuses outside, repeated, out-of-order, or unchanged
entries and returns no partially replaced state. Match the correct base
before calling it: a redraw list does not prove its identity or grant
access to any tile.

`FieldOfView.scan_many` combines up to 16 observers into one row-major
union. Each geometric ray contributes to the shared budget even when
observers overlap. All origins and radii are validated and the total
is checked before querying opacity. Empty groups return an empty sight
list. As with `Fog.observe`, callers choose which observers may share a
view; the helper grants no access or team membership.

`Fog.history` projects only explored/not-explored flags in row-major
order and `Fog.restore_history` opens the saved shape with no current
visibility. A previously visible tile reopens as explored until the host
observes it again. This is a pure bounded data shape, not a wire format
or persistent store. The caller must identify the map and ensure the
history belongs to the correct player or team.

Use `Fog.merge_history` to combine a known local map with exploration
already authorized for the same player or team and same map. Imported
knowledge can only change unseen cells to explored. Existing local sight
is preserved, and repeating the same history is idempotent. Equal
dimensions do not identify the map or authorize sharing.

`Fog.summarize(state)` counts unseen, explored-but-not-visible, and
currently visible cells as three disjoint buckets. Add the last two to
get total known cells. It validates the supplied shape and returns no
coordinates or terrain data.

`GridLine.trace_waypoints(bounds, waypoints, max_cells)` joins the
sampled lines between 1–64 in-bounds waypoints. Consecutive segments
share their join cell once, but revisiting a cell later is retained.
It checks the total before sampling, and accepts at most the supplied
budget or 65,536 cells, whichever is smaller. This supports previews
and brushes, not pathfinding or collision detection.

Call `GridLine.waypoint_budget(bounds, waypoints)` when you only need
the count, such as before allocating a preview buffer. It applies the
same path validation and 65,536-cell hard cap without sampling. For
three waypoints `(0,0) → (3,0) → (3,2)`, the result is 6: the two
segments share the join cell. Compare the count with your own display
budget and pass that budget to `trace_waypoints` if you need the cells.

Use `FieldOfView.trace_budget(bounds, origin, radius)` to get the exact
geometric budget required by `scan` without an opacity callback. It
validates the same bounds, origin, and radius; walls do not lower the
budget, even when they stop a visibility ray early.

`FieldOfView.trace_budget_many(bounds, observers)` returns the exact
group budget for `scan_many` with the same validation and 16-observer
limit. Each observer contributes its own cost even when their rays
overlap; a valid empty group costs zero.

`Fog.summarize_region(state, region)` tallies unseen, explored-only and
visible cells in a nonempty half-open viewport. The rectangle must be
wholly in bounds; it is not silently clipped. The supplied map is not
changed and no observations or live vision are inferred.

`Visibility.visible_prefix(bounds, start, finish, max_cells, opaque)`
reports the first blocker together with the unblocked ray prefix for
previews. It includes the origin but omits an obstructed interior tile
or a corner-blocked step. A clear ray includes its endpoint. The full
trace must fit the budget; it is not a partial or field-of-view scan.

Draw the blocker separately from the visible path. For `BlockedAt`,
mark the reported interior tile; for `CornerBlocked`, mark the two
shoulders beside the step. If both shoulders and the next interior
tile are opaque, the corner is reported first. Opening one shoulder
then reports the opaque interior tile, with the same visible prefix.
An opaque destination may still be visible; a clear preview is not
permission to move through that cell.

`Fog.changes_region(before, after, region, maximum)` reports only status
changes inside a nonempty in-bounds viewport, in global row-major
coordinates. Off-screen changes do not count against the budget.
This is a redraw helper, not a complete map synchronization delta.

`FieldOfView.scan_shape` and `trace_budget_shape` accept `Diamond` or
`Square`. A square includes targets up to the radius on each axis,
including diagonals, clipped to map edges. The radius, budget, wall,
and corner rules still apply. Existing scan and group APIs keep the
original diamond radius.

`FieldOfView.scan_many_shapes` and `trace_budget_many_shapes` use
up to 16 observers whose individual shape can be `Diamond` or
`Square`. Each observer's full ray budget counts separately, even for
overlapping targets. The result is a row-major unique union.
Existing group APIs remain diamond-only.

For example, on a clear 3 × 3 board, eight square and eight diamond
observers sharing the center at radius one emit nine unique visible
cells. Their trace budget is still 208: eight times 17 plus eight
times 9. Call `trace_budget_many_shapes` before scanning to size this
work. The budget covers the rays before blockers are applied, not the
size of the visible set.

For a team view, pass the shaped group's `visible` cells to
`Fog.observe` on the previous fog state. If an observer leaves, scan the
remaining authorized group and observe that new union. Tiles still seen
stay visible, while tiles no longer seen become explored. Never replace
the fog with a fresh map just because the observer list changed.

`Fog.apply_changes_region(base, update, region, maximum)` applies a
canonical redraw to one nonempty viewport. It rejects changes outside
that viewport and preserves all off-screen tiles. As with
`Fog.apply_changes`, the caller must match the original base state and
authorize disclosure independently; this is not a synchronization protocol.

`Fog.view_region(state, region)` returns the viewport's statuses in
local row-major order, suitable for an initial redraw before applying
region changes. It refuses empty or out-of-bounds rectangles and
contains no terrain data or access decision.

### Keep a viewport redraw tied to its base

1. Fill the viewport with `Fog.view_region(state, viewport)`. Keep its
   rectangle and the matching map revision with the display buffer.
2. When observations change but the rectangle stays the same, use
   `Fog.view_changes(previous, current, viewport, maximum)` for local
   row-major buffer indices. Each returned offset is paired with the new
   tile status. If your renderer instead uses map coordinates, keep
   `Fog.changes_region`. To convert a single cell, use
   `Fog.view_offset(bounds, viewport, cell)`: in a viewport starting at
   `(10, 4)` with width 3 and height at least 2, map cell `(11, 5)`
   maps to offset 4. `Fog.view_cell` reverses that conversion. The
   coordinate helpers provide no access to tile data.
3. If the patch exceeds its budget, the base revision is unavailable,
   or the camera moves, rebuild from `view_region` on the current
   rectangle. A patch for the old rectangle cannot include tiles the
   camera has just revealed, even if the two rectangles overlap.

The display buffer stores only visibility statuses. It does not imply
permission to fetch any corresponding terrain or entity data.

### Exported API and nominal types

- **`GridLine`**:
  - Nominal types: `Bounds` (`{ columns, rows }`), `Cell` (`{ x, y }`), `Failure` (`InvalidBounds`, `Outside`, `OverCellBudget`), `PolylineFailure` (`InvalidWaypointCount`, `SegmentFailure(Failure)`, `OverCellBudget`).
  - Geometry & indexing helpers: `is_valid_bounds`, `area`, `contains`, `to_index`, `from_index`, `is_boundary`, `neighbors4` (N, W, E, S), `neighbors8` (row-major NW..SE), `is_adjacent`, `is_orthogonal_adjacent`, `clamp`, `chebyshev_distance`, `manhattan_distance`, `cell_count`.
  - Line & polyline tracing: `trace`, `waypoint_budget`, `trace_waypoints`.
- **`Visibility`**:
  - Nominal types: `Hit` (`Clear`, `BlockedAt(GridLine.Cell)`, `CornerBlocked(GridLine.Cell, GridLine.Cell)`), `Prefix` (`{ cells, hit }`).
  - Line-of-sight queries: `clear`, `inspect` (returns `Hit`), `visible_prefix` (returns `Prefix`).
- **`FieldOfView`**:
  - Nominal types: `Result` (`{ visible, trace_cells }`), `Failure` (`RadiusTooLarge`, `OverTraceBudget`, `TraceFailure(GridLine.Failure)`), `Shape` (`Diamond`, `Square`), `Observer` (`{ cell, radius }`), `ShapedObserver` (`{ cell, radius, shape }`), `GroupFailure` (`TooManyObservers`, `Scan(Failure)`).
  - Constants & result/preflight helpers: `max_radius` (`16`), `max_observers` (`16`), `visible_count`, `contains`, `visible_ratio_bps` (0..10000 basis points), `within_budget`, `within_budget_shape`.
  - Scanning & budgets: `trace_budget`, `scan`, `trace_budget_shape`, `scan_shape`, `trace_budget_many`, `scan_many`, `trace_budget_many_shapes`, `scan_many_shapes`.
- **`Fog`**:
  - Nominal types: `Tile` (`Unseen`, `Explored`, `Visible`), `State`, `Failure`, `Summary` (`{ unseen, explored_only, visible }`), `Region` (`{ x, y, width, height }`), `RegionFailure`, `ViewAddressFailure`, `Change`, `DeltaFailure`, `RegionDeltaFailure`, `ViewChange`, `ApplyFailure`, `ApplyRegionFailure`, `History`, `HistoryFailure`.
  - State & observation: `empty`, `observe`, `clear_sight` (demote all currently visible cells to explored while preserving history), `at`, `is_visible`, `is_known`, `is_explored_only` (explored but not currently visible), `visible_cells` (currently visible cells in row-major order).
  - Summaries & viewport helpers: `summarize`, `summarize_region`, `total_tiles`, `known_tiles`, `is_fully_explored`, `is_unexplored`, `view_region`, `view_offset`, `view_cell`.
  - Redraw deltas & history: `changes`, `changes_region`, `view_changes`, `apply_changes`, `apply_changes_region`, `history`, `restore_history`, `merge_history`.

## Verification

Run with the repository-pinned Roc compiler on Fleet:

```sh
roc test pkgs/id/packages/id-spatial/tests/package.roc
```

- `package.roc` exports four zero-dependency modules: `GridLine`, `Visibility`, `FieldOfView`, and `Fog`.
- Two additional modules are present on disk in the package root but are not yet exported by `package.roc`:
  - `ChunkCoord.roc` (15 `expect` assertions) — 2D integer tile-to-chunk coordinate mapping (`Chunk`, `Local`, `Tile`; `floor_div`, `floor_mod`, `tile_to_chunk`, `tile_to_local`, `chunk_origin`, `local_index`).
  - `RectBounds.roc` (10 `expect` assertions) — 2D integer AABB helpers (`Rect`; `make`, `right`, `bottom`, `area`, `is_empty`, `contains_point`, `intersects`, `intersection`, `inset`).
- `tests/package.roc` currently exports five consumer test modules (`Consumer`, `VisibilityConsumer`, `FieldConsumer`, `FogConsumer`, `VisibilityBlockerConsumer`; 72 `expect` assertions total).
- Four additional test modules are present under `tests/` but are not yet wired into `tests/package.roc`, so `roc test` does not execute them until wired:
  - `tests/ChunkGrid0629z.roc` (5 `expect` assertions; imports `spatial.ChunkCoord` and `spatial.GridLine`, requiring `ChunkCoord` to be exported).
  - `tests/RectBounds0014z.roc` (4 `expect` assertions; imports `spatial.RectBounds`, requiring `RectBounds` to be exported).
  - `tests/SpatialGeometry2009z.roc` (3 `expect` assertions; imports `spatial.Fog` and `spatial.GridLine`).
  - `tests/VisibilityHit0400z.roc` (4 `expect` assertions; imports `spatial.GridLine` and `spatial.Visibility`).
