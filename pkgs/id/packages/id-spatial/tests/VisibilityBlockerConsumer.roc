import spatial.GridLine
import spatial.Visibility

VisibilityBlockerConsumer := {}.{}

at : U64, U64 -> GridLine.Cell
at = |x, y| { x, y }

bounds = { columns: 5, rows: 5 }

expect {
    same_ends = |cell| cell.y == 0 and (cell.x == 0 or cell.x == 4)
    two_walls = |cell| cell.y == 0 and (cell.x == 2 or cell.x == 3)
    match (
        Visibility.inspect(bounds, at(0, 0), at(4, 0), 5, same_ends),
        Visibility.inspect(bounds, at(0, 0), at(4, 0), 5, two_walls),
        Visibility.inspect(bounds, at(0, 0), at(0, 0), 1, |_| Bool.True),
        Visibility.inspect(bounds, at(0, 0), at(4, 0), 4, |_| Bool.False),
    ) {
        (Ok(Visibility.Hit.Clear), Ok(Visibility.Hit.BlockedAt(blocker)), Ok(Visibility.Hit.Clear), Err(GridLine.Failure.OverCellBudget)) =>
            blocker.x == 2 and blocker.y == 0
        _ => Bool.False
    }
}

expect {
    both = |cell| (cell.x == 0 and cell.y == 1) or (cell.x == 1 and cell.y == 0)
    match Visibility.inspect(bounds, at(0, 0), at(1, 1), 2, both) {
        Ok(Visibility.Hit.CornerBlocked(a, b)) => a.x == 0 and a.y == 1 and b.x == 1 and b.y == 0
        _ => Bool.False
    }
}

expect {
    fixture : GridLine.Cell -> Bool
    fixture = |p| (3 * p.x + 2 * p.y) % 5 == 1
    match (
        Visibility.inspect(bounds, at(0, 0), at(4, 4), 5, fixture),
        Visibility.clear(bounds, at(0, 0), at(4, 4), 5, fixture),
    ) {
        (Ok(Visibility.Hit.Clear), Ok(Bool.True)) => Bool.True
        (Ok(Visibility.Hit.BlockedAt(_)), Ok(Bool.False)) => Bool.True
        (Ok(Visibility.Hit.CornerBlocked(_, _)), Ok(Bool.False)) => Bool.True
        _ => Bool.False
    }
}

expect {
    ray_bounds = { columns: 4, rows: 4 }
    origin = { x: 0, y: 0 }
    end_cell = { x: 3, y: 0 }
    match (
        Visibility.visible_prefix(ray_bounds, origin, end_cell, 4, |tile| tile.x == 2),
        Visibility.visible_prefix(ray_bounds, origin, end_cell, 4, |tile| tile.x == 3),
        Visibility.visible_prefix(ray_bounds, origin, { x: 2, y: 2 }, 3, |tile| tile.x + tile.y == 1),
        Visibility.visible_prefix(ray_bounds, origin, end_cell, 3, |_| crash "trace budget comes first"),
    ) {
        (Ok(blocked), Ok(clear_ray), Ok(corner), Err(_)) => match (blocked.hit, clear_ray.hit, corner.hit) {
            (Visibility.Hit.BlockedAt(tile), Visibility.Hit.Clear, Visibility.Hit.CornerBlocked(_, _)) =>
                tile.x == 2 and List.map(blocked.cells, |cell| cell.x) == [0, 1]
                and List.map(clear_ray.cells, |cell| cell.x) == [0, 1, 2, 3]
                and List.map(corner.cells, |cell| (cell.x, cell.y)) == [(0, 0)]
            _ => Bool.False
        }
        _ => Bool.False
    }
}
