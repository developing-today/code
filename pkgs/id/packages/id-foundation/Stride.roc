## Pure deterministic 2D row-major grid and stride arithmetic portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Maps `(row, col)` coordinates to flat `0..rows*cols-1` indices and back with explicit bounds checks.
Stride := {}.{
    Grid : {
        rows : U64,
        cols : U64,
    }

    ## Create a grid specification with `rows > 0` and `cols > 0`.
    init : U64, U64 -> Try(Grid, [InvalidGrid])
    init = |rows, cols| {
        if rows == 0 or cols == 0 {
            Err(InvalidGrid)
        } else {
            Ok({
                rows: rows,
                cols: cols,
            })
        }
    }

    ## Total number of cells (`rows * cols`).
    cell_count : Grid -> U64
    cell_count = |grid| grid.rows * grid.cols

    ## True when `(row, col)` is strictly inside the grid dimensions.
    in_bounds : Grid, U64, U64 -> Bool
    in_bounds = |grid, row, col| row < grid.rows and col < grid.cols

    ## Convert `(row, col)` to a flat row-major index, or `Err(OutOfBounds)`.
    to_index : Grid, U64, U64 -> Try(U64, [OutOfBounds])
    to_index = |grid, row, col| {
        if in_bounds(grid, row, col) {
            Ok((row * grid.cols) + col)
        } else {
            Err(OutOfBounds)
        }
    }

    ## Row coordinate for a flat index, or `Err(OutOfBounds)`.
    row_of : Grid, U64 -> Try(U64, [OutOfBounds])
    row_of = |grid, idx| {
        if idx >= cell_count(grid) {
            Err(OutOfBounds)
        } else {
            Ok(idx // grid.cols)
        }
    }

    ## Column coordinate for a flat index, or `Err(OutOfBounds)`.
    col_of : Grid, U64 -> Try(U64, [OutOfBounds])
    col_of = |grid, idx| {
        if idx >= cell_count(grid) {
            Err(OutOfBounds)
        } else {
            Ok(idx % grid.cols)
        }
    }
}

expect Stride.init(0, 4) == Err(InvalidGrid)
expect Stride.init(3, 0) == Err(InvalidGrid)
expect {
    match Stride.init(3, 4) {
        Ok(grid) => {
            Stride.cell_count(grid) == 12
                and Stride.in_bounds(grid, 2, 3) == Bool.True
                and Stride.in_bounds(grid, 3, 0) == Bool.False
                and Stride.in_bounds(grid, 0, 4) == Bool.False
                and Stride.to_index(grid, 2, 1) == Ok(9)
                and Stride.to_index(grid, 3, 0) == Err(OutOfBounds)
                and Stride.row_of(grid, 9) == Ok(2)
                and Stride.col_of(grid, 9) == Ok(1)
                and Stride.row_of(grid, 12) == Err(OutOfBounds)
                and Stride.col_of(grid, 12) == Err(OutOfBounds)
        }
        Err(_) => Bool.False
    }
}
