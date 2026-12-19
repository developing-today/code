import routes.GridPath

Consumer := {}.{}

at : U64, U64 -> GridPath.Cell
at = |x, y| { x, y }

bounds = { columns: 3, rows: 3 }

coords : List(GridPath.Cell) -> List((U64, U64))
coords = |cells| List.map(cells, |p| (p.x, p.y))

middle_open : GridPath.Cell -> Bool
middle_open = |p| p.x != 1 or p.y != 1

expect match GridPath.shortest(bounds, at(0, 1), at(2, 1), 9, middle_open) {
    Ok(path) => coords(path) == [(0, 1), (0, 0), (1, 0), (2, 0), (2, 1)]
    _ => Bool.False
}

expect {
    line = { columns: 4, rows: 1 }
    match (
        GridPath.shortest(line, at(0, 0), at(3, 0), 3, |_| Bool.True),
        GridPath.shortest(line, at(0, 0), at(3, 0), 4, |_| Bool.True),
        GridPath.shortest(line, at(1, 0), at(1, 0), 1, |_| Bool.True),
    ) {
        (Err(GridPath.Failure.SearchLimit), Ok(full), Ok(single)) =>
            coords(full) == [(0, 0), (1, 0), (2, 0), (3, 0)] and coords(single) == [(1, 0)]
        _ => Bool.False
    }
}

wall_open : GridPath.Cell -> Bool
wall_open = |p| p.x != 1

expect match (
    GridPath.shortest(bounds, at(0, 1), at(2, 1), 9, wall_open),
    GridPath.shortest(bounds, at(0, 1), at(1, 1), 9, middle_open),
    GridPath.shortest(bounds, at(3, 0), at(0, 0), 9, |_| Bool.True),
    GridPath.shortest({ columns: 64, rows: 65 }, at(0, 0), at(0, 0), 9, |_| Bool.True),
) {
    (Err(GridPath.Failure.Unreachable), Err(GridPath.Failure.BlockedEndpoint),
        Err(GridPath.Failure.Outside), Err(GridPath.Failure.InvalidBounds)) => Bool.True
    _ => Bool.False
}

delta : U64, U64 -> U64
delta = |a, b| if a >= b { a - b } else { b - a }

expect {
    tiles = List.map_with_index(List.repeat(0.U64, 9), |_, i| at(i % 3, i / 3))
    List.all(tiles, |a| List.all(tiles, |b| match GridPath.shortest(bounds, a, b, 9, |_| Bool.True) {
        Ok(path) => List.len(path) == 1 + delta(a.x, b.x) + delta(a.y, b.y)
        _ => Bool.False
    }))
}
