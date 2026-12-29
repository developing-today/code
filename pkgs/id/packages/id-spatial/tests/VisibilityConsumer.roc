import spatial.GridLine
import spatial.Visibility

VisibilityConsumer := {}.{}

at : U64, U64 -> GridLine.Cell
at = |x, y| { x, y }

bounds = { columns: 5, rows: 5 }

expect {
    same_ends = |cell| cell.y == 0 and (cell.x == 0 or cell.x == 3)
    interior = |cell| cell.x == 1 and cell.y == 0
    match (
        Visibility.clear(bounds, at(0, 0), at(3, 0), 4, same_ends),
        Visibility.clear(bounds, at(0, 0), at(3, 0), 4, interior),
        Visibility.clear(bounds, at(0, 0), at(0, 0), 1, |_| Bool.True),
        Visibility.clear(bounds, at(0, 0), at(3, 0), 3, |_| Bool.False),
    ) {
        (Ok(Bool.True), Ok(Bool.False), Ok(Bool.True), Err(GridLine.Failure.OverCellBudget)) => Bool.True
        _ => Bool.False
    }
}

expect {
    both = |cell| (cell.x == 0 and cell.y == 1) or (cell.x == 1 and cell.y == 0)
    one = |cell| cell.x == 0 and cell.y == 1
    start = at(0, 0)
    finish = at(1, 1)
    match (
        Visibility.clear(bounds, start, finish, 2, both),
        Visibility.clear(bounds, finish, start, 2, both),
        Visibility.clear(bounds, start, finish, 2, one),
    ) {
        (Ok(Bool.False), Ok(Bool.False), Ok(Bool.True)) => Bool.True
        _ => Bool.False
    }
}

fixture_opaque : GridLine.Cell -> Bool
fixture_opaque = |p| (3 * p.x + 2 * p.y) % 5 == 1

expect {
    cells = List.map_with_index(List.repeat(0.U64, 25), |_, i| at(i % 5, i / 5))
    List.all(cells, |a| List.all(cells, |b|
        match (Visibility.clear(bounds, a, b, 5, fixture_opaque), Visibility.clear(bounds, b, a, 5, fixture_opaque)) {
            (Ok(Bool.True), Ok(Bool.True)) | (Ok(Bool.False), Ok(Bool.False)) => Bool.True
            _ => Bool.False
        }
    ))
}
