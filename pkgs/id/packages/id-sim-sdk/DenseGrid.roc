## Bounded row-major storage independent of clocks, hosts and rendering.
DenseGrid(a) := { columns : U64, rows : U64, cells : List(a) }.{
    ## Refuse empty or over-budget grids before filling a list. Both the
    ## caller's limit and the SDK maximum of 65,536 cells apply.
    filled : U64, U64, U64, a -> Try(DenseGrid(a), [Empty, OverCellBudget])
    filled = |columns, rows, max_cells, value| match count_cells(columns, rows, max_cells) {
        Err(problem) => Err(problem)
        Ok(count) => Ok({ columns: columns, rows: rows, cells: List.repeat(value, count) })
    }

    ## Import an exact row-major sequence. Missing or excess cells fail.
    from_cells : U64, U64, U64, List(a) -> Try(DenseGrid(a), [Empty, OverCellBudget, WrongLength])
    from_cells = |columns, rows, max_cells, cells| match count_cells(columns, rows, max_cells) {
        Err(Empty) => Err(Empty)
        Err(OverCellBudget) => Err(OverCellBudget)
        Ok(count) =>
            if List.len(cells) == count { Ok({ columns: columns, rows: rows, cells: cells }) }
            else { Err(WrongLength) }
    }

    dimensions : DenseGrid(a) -> { columns : U64, rows : U64 }
    dimensions = |grid| { columns: grid.columns, rows: grid.rows }

    values : DenseGrid(a) -> List(a)
    values = |grid| grid.cells

    get : DenseGrid(a), U64, U64 -> Try(a, [Outside])
    get = |grid, x, y| match offset(grid, x, y) {
        Err(Outside) => Err(Outside)
        Ok(at) => match List.get(grid.cells, at) {
            Ok(value) => Ok(value)
            Err(_) => Err(Outside)
        }
    }

    ## Return the old cell along with the changed grid. Other cells and
    ## the source value stay unchanged. Reuse the Roc List.replace path.
    replace : DenseGrid(a), U64, U64, a -> Try({ grid : DenseGrid(a), previous : a }, [Outside])
    replace = |grid, x, y, value| match offset(grid, x, y) {
        Err(Outside) => Err(Outside)
        Ok(at) => match List.replace(grid.cells, at, value) {
            Err(_) => Err(Outside)
            Ok(updated) => Ok({ grid: { ..grid, cells: updated.list }, previous: updated.prev })
        }
    }

    set : DenseGrid(a), U64, U64, a -> Try(DenseGrid(a), [Outside])
    set = |grid, x, y, value| match replace(grid, x, y, value) {
        Err(Outside) => Err(Outside)
        Ok(updated) => Ok(updated.grid)
    }

    ## Copy a rectangular row-major viewport. The caller must request the
    ## complete window inside the source; nothing wraps or clips at an edge.
    ## Validate both the cell budget and source bounds before copying.
    window : DenseGrid(a), U64, U64, U64, U64, U64 -> Try(DenseGrid(a), [Empty, OverCellBudget, Outside])
    window = |grid, x, y, width, height, max_cells| match count_cells(width, height, max_cells) {
        Err(Empty) => Err(Empty)
        Err(OverCellBudget) => Err(OverCellBudget)
        Ok(count) => {
            if x >= grid.columns or y >= grid.rows { Err(Outside) }
            else if width > grid.columns - x or height > grid.rows - y { Err(Outside) }
            else {
                copied = List.fold_with_index(List.repeat(Bool.True, height), List.with_capacity(count), |collected, _, row|
                    List.concat(collected, List.take_first(List.drop_first(grid.cells, (y + row) * grid.columns + x), width))
                )
                Ok({ columns: width, rows: height, cells: copied })
            }
        }
    }

    count_cells : U64, U64, U64 -> Try(U64, [Empty, OverCellBudget])
    count_cells = |columns, rows, max_cells| {
        limit = if max_cells < 65536 { max_cells } else { 65536 }
        if columns == 0 or rows == 0 { Err(Empty) }
        else if rows > limit / columns { Err(OverCellBudget) }
        else { Ok(columns * rows) }
    }

    offset : DenseGrid(a), U64, U64 -> Try(U64, [Outside])
    offset = |grid, x, y| {
        if x >= grid.columns or y >= grid.rows { Err(Outside) }
        else if y > (18446744073709551615 - x) / grid.columns { Err(Outside) }
        else { Ok(y * grid.columns + x) }
    }
}

window_fixture : DenseGrid(U64)
window_fixture = DenseGrid.from_cells(4, 3, 12, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]) ?? crash "exact fixture"

expect match DenseGrid.window(window_fixture, 1, 1, 2, 2, 4) {
    Err(_) => Bool.False
    Ok(viewport) => DenseGrid.dimensions(viewport) == { columns: 2, rows: 2 }
        and DenseGrid.values(viewport) == [5, 6, 9, 10]
        and DenseGrid.get(window_fixture, 3, 2) == Ok(11)
        and List.len(DenseGrid.values(window_fixture)) == 12
}

expect match DenseGrid.window(window_fixture, 3, 2, 1, 1, 1) {
    Err(_) => Bool.False
    Ok(edge) => DenseGrid.values(edge) == [11]
}

expect match (
    DenseGrid.window(window_fixture, 18446744073709551615, 0, 1, 1, 1),
    DenseGrid.window(window_fixture, 1, 1, 2, 2, 3),
    DenseGrid.window(window_fixture, 0, 0, 0, 2, 10),
    DenseGrid.window(window_fixture, 3, 1, 2, 1, 2),
) {
    (Err(Outside), Err(OverCellBudget), Err(Empty), Err(Outside)) => Bool.True
    _ => Bool.False
}
