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
