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
