# ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
# Pure Roc `expect` test module for `spatial.GridLine` tracing, budget bounds,
# and symmetry invariants with zero FFI exports or Roc host ABI shims.
# Verified zero drift against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

import spatial.ChunkCoord
import spatial.RectBounds
import spatial.GridLine

Consumer := {}.{}

cell : U64, U64 -> GridLine.Cell
cell = |x, y| { x, y }

coords : List(GridLine.Cell) -> List((U64, U64))
coords = |cells| List.map(cells, |p| (p.x, p.y))

bounds = { columns: 5, rows: 5 }

expect match (
    GridLine.trace(bounds, cell(0, 0), cell(2, 1), 3),
    GridLine.trace(bounds, cell(2, 1), cell(0, 0), 3),
    GridLine.trace(bounds, cell(3, 4), cell(3, 4), 1),
) {
    (Ok(fwd), Ok(back), Ok(one)) =>
        coords(fwd) == [(0, 0), (1, 1), (2, 1)] and coords(back) == [(2, 1), (1, 1), (0, 0)] and coords(one) == [(3, 4)]
    _ => Bool.False
}

expect match (
    GridLine.trace(bounds, cell(0, 0), cell(2, 1), 2),
    GridLine.trace(bounds, cell(0, 0), cell(0, 0), 0),
    GridLine.trace(bounds, cell(5, 0), cell(0, 0), 99),
    GridLine.trace({ columns: 4097, rows: 1 }, cell(0, 0), cell(0, 0), 99),
    GridLine.trace({ columns: 4096, rows: 1 }, cell(0, 0), cell(4095, 0), 4096),
) {
    (Err(GridLine.Failure.OverCellBudget), Err(GridLine.Failure.OverCellBudget), Err(GridLine.Failure.Outside),
        Err(GridLine.Failure.InvalidBounds), Ok(full)) => List.len(full) == 4096
    _ => Bool.False
}

expect {
    tiles = List.map_with_index(List.repeat(0.U64, 25), |_, i| cell(i % 5, i / 5))
    List.all(tiles, |a| List.all(tiles, |b|
        match (GridLine.trace(bounds, a, b, 5), GridLine.trace(bounds, b, a, 5)) {
            (Ok(fwd), Ok(back)) => coords(fwd) == List.fold(coords(back), [], |reversed, point| List.concat([point], reversed))
            _ => Bool.False
        }
    ))
}

expect
    GridLine.contains(bounds, cell(0, 0))
    and GridLine.contains(bounds, cell(4, 4))
    and !GridLine.contains(bounds, cell(5, 4))
    and !GridLine.contains(bounds, cell(4, 5))
    and GridLine.chebyshev_distance(cell(0, 0), cell(2, 1)) == 2
    and GridLine.manhattan_distance(cell(0, 0), cell(2, 1)) == 3
    and GridLine.cell_count(cell(3, 4), cell(3, 4)) == 1
    and GridLine.cell_count(cell(0, 0), cell(4, 2)) == 5

expect {
    tiles = List.map_with_index(List.repeat(0.U64, 25), |_, i| cell(i % 5, i / 5))
    List.all(tiles, |a| List.all(tiles, |b|
        match GridLine.trace(bounds, a, b, GridLine.cell_count(a, b)) {
            Ok(line) => List.len(line) == GridLine.cell_count(a, b)
            Err(_) => Bool.False
        }
    ))
}

expect match (
    GridLine.trace_waypoints(bounds, [cell(0, 0), cell(2, 1), cell(2, 1), cell(2, 3)], 5),
    GridLine.trace_waypoints(bounds, [cell(2, 3), cell(2, 1), cell(2, 1), cell(0, 0)], 5),
    GridLine.trace_waypoints(bounds, [cell(0, 0), cell(2, 1), cell(2, 3)], 4),
    GridLine.trace_waypoints(bounds, [cell(1, 1)], 1),
) {
    (Ok(outward), Ok(inward), Err(GridLine.PolylineFailure.OverCellBudget), Ok(singleton)) =>
        coords(outward) == [(0, 0), (1, 1), (2, 1), (2, 2), (2, 3)]
        and coords(inward) == [(2, 3), (2, 2), (2, 1), (1, 1), (0, 0)]
        and coords(singleton) == [(1, 1)]
    _ => Bool.False
}

expect {
    long_waypoints = List.map_with_index(List.repeat(Bool.True, 18), |_, i| cell((i % 2) * 4095, 0))
    match (
        GridLine.trace_waypoints(bounds, [], 1),
        GridLine.trace_waypoints(bounds, List.repeat(cell(0, 0), 65), 1),
        GridLine.trace_waypoints(bounds, [cell(0, 0), cell(5, 1)], 0),
        GridLine.trace_waypoints({ columns: 4096, rows: 1 }, long_waypoints, 18446744073709551615),
        GridLine.trace_waypoints(bounds, [cell(0, 0), cell(1, 0), cell(0, 0)], 3),
    ) {
        (Err(GridLine.PolylineFailure.InvalidWaypointCount), Err(GridLine.PolylineFailure.InvalidWaypointCount),
            Err(GridLine.PolylineFailure.SegmentFailure(GridLine.Failure.Outside)), Err(GridLine.PolylineFailure.OverCellBudget),
            Ok(return_trip)) => coords(return_trip) == [(0, 0), (1, 0), (0, 0)]
        _ => Bool.False
    }
}

expect {
    preview_bounds = { columns: 5, rows: 4 }
    preview_points = [{ x: 0, y: 0 }, { x: 4, y: 0 }, { x: 4, y: 3 }, { x: 4, y: 3 }, { x: 0, y: 0 }]
    match (
        GridLine.waypoint_budget(preview_bounds, preview_points),
        GridLine.trace_waypoints(preview_bounds, preview_points, 12),
        GridLine.trace_waypoints(preview_bounds, preview_points, 11),
        GridLine.waypoint_budget(preview_bounds, []),
        GridLine.waypoint_budget(preview_bounds, [{ x: 5, y: 0 }]),
    ) {
        (Ok(12), Ok(sampled), Err(GridLine.PolylineFailure.OverCellBudget),
            Err(GridLine.PolylineFailure.InvalidWaypointCount),
            Err(GridLine.PolylineFailure.SegmentFailure(GridLine.Failure.Outside))) => List.len(sampled) == 12
        _ => Bool.False
    }
}

# The hard cap is inclusive, independent of the caller's preview limit.
# Sixteen 4,095-step zigzags plus the origin use 65,521 samples.
expect {
    bounds_at_limit = { columns: 4096, rows: 1 }
    zigzag = List.map_with_index(List.repeat(Bool.True, 17), |_, index|
        { x: if index % 2 == 0 { 0.U64 } else { 4095.U64 }, y: 0.U64 })
    exactly = List.append(zigzag, { x: 15, y: 0 })
    too_many = List.append(zigzag, { x: 16, y: 0 })
    match (
        GridLine.waypoint_budget(bounds_at_limit, exactly),
        GridLine.waypoint_budget(bounds_at_limit, too_many),
        GridLine.trace_waypoints(bounds_at_limit, exactly, 65_535),
    ) {
        (Ok(65_536), Err(GridLine.PolylineFailure.OverCellBudget),
            Err(GridLine.PolylineFailure.OverCellBudget)) => Bool.True
        _ => Bool.False
    }
}

# A negative tile belongs to the preceding chunk. The next chunk starts at zero.
expect ChunkCoord.tile_to_chunk(-1, -9, 8) == Ok({ cx: -1, cy: -2 })
expect RectBounds.contains_point(RectBounds.make(-8, -16, 8, 8), -1, -9)
    and !RectBounds.contains_point(RectBounds.make(-8, -16, 8, 8), 0, -9)
