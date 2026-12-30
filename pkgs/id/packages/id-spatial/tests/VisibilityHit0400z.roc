import spatial.GridLine
import spatial.Visibility

VisibilityHit0400z := {}.{}

at : U64, U64 -> GridLine.Cell
at = |x, y| { x, y }

bounds : GridLine.Bounds
bounds = { columns: 6, rows: 6 }

# Clear ray includes opaque endpoints and returns full visible prefix.
expect {
    opaque_ends = |cell| (cell.x == 0 and cell.y == 0) or (cell.x == 4 and cell.y == 0)
    match (
        Visibility.inspect(bounds, at(0, 0), at(4, 0), 5, opaque_ends),
        Visibility.visible_prefix(bounds, at(0, 0), at(4, 0), 5, opaque_ends),
    ) {
        (Ok(Visibility.Hit.Clear), Ok(prefix)) =>
            match prefix.hit {
                Visibility.Hit.Clear => List.len(prefix.cells) == 5
                _ => Bool.False
            }
        _ => Bool.False
    }
}

# Interior blocker reports BlockedAt(cell) and truncates visible_prefix before the blocker.
expect {
    wall = |cell| cell.x == 2 and cell.y == 0
    match (
        Visibility.inspect(bounds, at(0, 0), at(4, 0), 5, wall),
        Visibility.visible_prefix(bounds, at(0, 0), at(4, 0), 5, wall),
        Visibility.clear(bounds, at(0, 0), at(4, 0), 5, wall),
    ) {
        (Ok(Visibility.Hit.BlockedAt(hit_cell)), Ok(prefix), Ok(Bool.False)) =>
            match prefix.hit {
                Visibility.Hit.BlockedAt(blocker) =>
                    (hit_cell.x, hit_cell.y) == (2, 0) and (blocker.x, blocker.y) == (2, 0)
                        and List.len(prefix.cells) == 2
                _ => Bool.False
            }
        _ => Bool.False
    }
}

# Diagonal pinch between two opaque shoulders reports CornerBlocked and stops at origin.
expect {
    shoulders = |cell| (cell.x == 0 and cell.y == 1) or (cell.x == 1 and cell.y == 0)
    match (
        Visibility.inspect(bounds, at(0, 0), at(1, 1), 2, shoulders),
        Visibility.visible_prefix(bounds, at(0, 0), at(1, 1), 2, shoulders),
    ) {
        (Ok(Visibility.Hit.CornerBlocked(sa, sb)), Ok(prefix)) =>
            (sa.x, sa.y) == (0, 1)
                and (sb.x, sb.y) == (1, 0)
                and List.len(prefix.cells) == 1
        _ => Bool.False
    }
}

# Budget errors propagate uniformly across inspect, visible_prefix, and clear.
expect match (
    Visibility.inspect(bounds, at(0, 0), at(4, 0), 4, |_| Bool.False),
    Visibility.visible_prefix(bounds, at(0, 0), at(4, 0), 4, |_| Bool.False),
    Visibility.clear(bounds, at(0, 0), at(4, 0), 4, |_| Bool.False),
) {
    (
        Err(GridLine.Failure.OverCellBudget),
        Err(GridLine.Failure.OverCellBudget),
        Err(GridLine.Failure.OverCellBudget),
    ) => Bool.True
    _ => Bool.False
}
