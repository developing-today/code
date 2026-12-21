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
