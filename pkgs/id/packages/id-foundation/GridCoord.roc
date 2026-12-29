## Pure deterministic 2D bounded grid coordinate and row-major index math portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Provides bounds-checked coordinate conversion, cardinal movement without underflow, and Manhattan distance.
GridCoord := {}.{
    Grid : {
        cols : U64,
        rows : U64,
    }

    Cell : {
        col : U64,
        row : U64,
    }

    ## Create a positive grid dimension specification (`cols > 0` and `rows > 0`).
    init : U64, U64 -> Try(Grid, [InvalidGrid])
    init = |cols, rows| {
        if cols == 0 or rows == 0 {
            Err(InvalidGrid)
        } else {
            Ok({
                cols: cols,
                rows: rows,
            })
        }
    }

    ## Total number of cells in `grid`.
    cell_count : Grid -> U64
    cell_count = |grid| grid.cols * grid.rows

    ## True when `cell` lies within `[0, grid.cols) x [0, grid.rows)`.
    in_bounds : Grid, Cell -> Bool
    in_bounds = |grid, cell| cell.col < grid.cols and cell.row < grid.rows

    ## Convert a bounded 2D cell to its row-major linear index.
    to_index : Grid, Cell -> Try(U64, [OutOfBounds])
    to_index = |grid, cell| {
        if in_bounds(grid, cell) {
            Ok((cell.row * grid.cols) + cell.col)
        } else {
            Err(OutOfBounds)
        }
    }

    ## Convert a row-major linear index back to a 2D cell.
    from_index : Grid, U64 -> Try(Cell, [OutOfBounds])
    from_index = |grid, index| {
        if index >= cell_count(grid) {
            Err(OutOfBounds)
        } else {
            Ok({
                col: index % grid.cols,
                row: index // grid.cols,
            })
        }
    }

    ## Move one cell up (decreasing `row`), rejecting out-of-bounds moves.
    step_up : Grid, Cell -> Try(Cell, [OutOfBounds])
    step_up = |grid, cell| {
        if in_bounds(grid, cell) and cell.row > 0 {
            Ok({ col: cell.col, row: cell.row - 1 })
        } else {
            Err(OutOfBounds)
        }
    }

    ## Move one cell down (increasing `row`), rejecting out-of-bounds moves.
    step_down : Grid, Cell -> Try(Cell, [OutOfBounds])
    step_down = |grid, cell| {
        if in_bounds(grid, cell) and (cell.row + 1) < grid.rows {
            Ok({ col: cell.col, row: cell.row + 1 })
        } else {
            Err(OutOfBounds)
        }
    }

    ## Move one cell left (decreasing `col`), rejecting out-of-bounds moves.
    step_left : Grid, Cell -> Try(Cell, [OutOfBounds])
    step_left = |grid, cell| {
        if in_bounds(grid, cell) and cell.col > 0 {
            Ok({ col: cell.col - 1, row: cell.row })
        } else {
            Err(OutOfBounds)
        }
    }

    ## Move one cell right (increasing `col`), rejecting out-of-bounds moves.
    step_right : Grid, Cell -> Try(Cell, [OutOfBounds])
    step_right = |grid, cell| {
        if in_bounds(grid, cell) and (cell.col + 1) < grid.cols {
            Ok({ col: cell.col + 1, row: cell.row })
        } else {
            Err(OutOfBounds)
        }
    }

    abs_diff : U64, U64 -> U64
    abs_diff = |a, b| if a >= b { a - b } else { b - a }

    ## Exact L1 (Manhattan) distance between two cells.
    manhattan_distance : Cell, Cell -> U64
    manhattan_distance = |a, b| abs_diff(a.col, b.col) + abs_diff(a.row, b.row)
}

expect GridCoord.init(0, 4) == Err(InvalidGrid)
expect GridCoord.init(4, 0) == Err(InvalidGrid)
expect {
    match GridCoord.init(5, 3) {
        Ok(g) => {
            c = { col: 2, row: 1 }
            GridCoord.cell_count(g) == 15
                and GridCoord.in_bounds(g, c) == Bool.True
                and GridCoord.in_bounds(g, { col: 5, row: 0 }) == Bool.False
                and GridCoord.to_index(g, c) == Ok(7)
                and GridCoord.to_index(g, { col: 0, row: 3 }) == Err(OutOfBounds)
                and GridCoord.from_index(g, 7) == Ok(c)
                and GridCoord.from_index(g, 15) == Err(OutOfBounds)
                and GridCoord.step_up(g, { col: 0, row: 0 }) == Err(OutOfBounds)
                and GridCoord.step_left(g, { col: 0, row: 0 }) == Err(OutOfBounds)
                and GridCoord.step_down(g, { col: 4, row: 2 }) == Err(OutOfBounds)
                and GridCoord.step_right(g, { col: 4, row: 2 }) == Err(OutOfBounds)
                and GridCoord.step_up(g, c) == Ok({ col: 2, row: 0 })
                and GridCoord.step_down(g, c) == Ok({ col: 2, row: 2 })
                and GridCoord.step_left(g, c) == Ok({ col: 1, row: 1 })
                and GridCoord.step_right(g, c) == Ok({ col: 3, row: 1 })
                and GridCoord.manhattan_distance({ col: 1, row: 2 }, { col: 4, row: 0 }) == 5
        }
        Err(_) => Bool.False
    }
}
