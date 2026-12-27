import spatial.Fog
import spatial.GridLine

SpatialGeometry2009z := {}.{}

# GridLine: bounds validation, row-major index round-trip, perimeter detection, neighbors4/8, and clamping.
expect {
    bounds : GridLine.Bounds
    bounds = { columns: 4, rows: 3 }
    GridLine.is_valid_bounds(bounds)
        and !GridLine.is_valid_bounds({ columns: 0, rows: 3 })
        and !GridLine.is_valid_bounds({ columns: 4097, rows: 1 })
        and GridLine.area(bounds) == 12
        and GridLine.contains(bounds, { x: 3, y: 2 })
        and !GridLine.contains(bounds, { x: 4, y: 0 })
        and GridLine.is_boundary(bounds, { x: 0, y: 1 })
        and !GridLine.is_boundary(bounds, { x: 1, y: 1 })
        and GridLine.is_adjacent({ x: 1, y: 1 }, { x: 2, y: 2 })
        and !GridLine.is_orthogonal_adjacent({ x: 1, y: 1 }, { x: 2, y: 2 })
        and GridLine.is_orthogonal_adjacent({ x: 1, y: 1 }, { x: 1, y: 2 })
        and GridLine.chebyshev_distance({ x: 0, y: 0 }, { x: 3, y: 1 }) == 3
        and GridLine.manhattan_distance({ x: 0, y: 0 }, { x: 3, y: 1 }) == 4
        and GridLine.cell_count({ x: 0, y: 0 }, { x: 3, y: 1 }) == 4
}

expect {
    bounds : GridLine.Bounds
    bounds = { columns: 4, rows: 3 }
    match (
        GridLine.to_index(bounds, { x: 2, y: 1 }),
        GridLine.from_index(bounds, 6),
        GridLine.from_index(bounds, 12),
        GridLine.clamp(bounds, { x: 9, y: 8 }),
        GridLine.neighbors4(bounds, { x: 0, y: 0 }),
        GridLine.neighbors8(bounds, { x: 1, y: 1 }),
    ) {
        (Ok(6), Ok(c), Err(GridLine.Failure.Outside), Ok(clamped), Ok(n4), Ok(n8)) =>
            c.x == 2
                and c.y == 1
                and clamped.x == 3
                and clamped.y == 2
                and List.len(n4) == 2
                and List.len(n8) == 8
        _ => Bool.False
    }
}

# Fog: Unseen -> Visible -> Explored transitions, region summary, view_offset/view_cell, and delta cap.
expect {
    bounds : GridLine.Bounds
    bounds = { columns: 4, rows: 4 }
    region : Fog.Region
    region = { x: 1, y: 1, width: 2, height: 2 }
    match Fog.empty(bounds) {
        Ok(f0) => match Fog.observe(f0, [{ x: 1, y: 1 }, { x: 2, y: 1 }]) {
            Ok(f1) => match Fog.observe(f1, [{ x: 2, y: 1 }, { x: 2, y: 2 }]) {
                Ok(f2) => match (
                    Fog.summarize(f2),
                    Fog.summarize_region(f2, region),
                    Fog.view_offset(bounds, region, { x: 2, y: 2 }),
                    Fog.view_cell(bounds, region, 3),
                    Fog.view_offset(bounds, region, { x: 0, y: 0 }),
                    Fog.changes(f1, f2, 2),
                    Fog.changes(f1, f2, 1),
                ) {
                    (
                        Ok(total),
                        Ok(sub),
                        Ok(3),
                        Ok(mapped),
                        Err(Fog.ViewAddressFailure.OutsideViewport),
                        Ok(deltas),
                        Err(Fog.DeltaFailure.ChangeLimit),
                    ) =>
                        total.visible == 2
                            and total.explored_only == 1
                            and total.unseen == 13
                            and sub.visible == 2
                            and sub.explored_only == 1
                            and sub.unseen == 1
                            and mapped.x == 2
                            and mapped.y == 2
                            and List.len(deltas) == 2
                    _ => Bool.False
                }
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
}
