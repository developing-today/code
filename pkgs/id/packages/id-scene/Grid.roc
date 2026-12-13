## Address dense row-major boards and move on bounded or wrapping grids.
Grid := {}.{
    Board := { columns : U64, rows : U64 }.{}
    Cell := { x : U64, y : U64 }.{}
    Direction := [North, East, South, West].{}
    Edges := [Stop, Wrap].{}

    ## Number of dense cells only when a nonempty board fits a caller's
    ## allocation budget. Dividing first avoids overflowing the U64 product.
    cell_count : Board, U64 -> Try(U64, [Empty, OverCellBudget])
    cell_count = |board, max_cells| {
        if board.columns == 0 or board.rows == 0 {
            Err(Empty)
        } else if board.rows > max_cells / board.columns {
            Err(OverCellBudget)
        } else {
            Ok(board.columns * board.rows)
        }
    }

    contains : Board, Cell -> Bool
    contains = |board, cell| cell.x < board.columns and cell.y < board.rows

    ## Large sparse boards can have cells with no representable dense index.
    index : Board, Cell -> Try(U64, [Outside, Overflow])
    index = |board, cell| {
        if !contains(board, cell) {
            Err(Outside)
        } else if cell.y > (18446744073709551615 - cell.x) / board.columns {
            Err(Overflow)
        } else {
            Ok(cell.y * board.columns + cell.x)
        }
    }

    at : Board, U64 -> Try(Cell, [Outside])
    at = |board, offset| {
        if board.columns == 0 or board.rows == 0 {
            Err(Outside)
        } else {
            y = offset / board.columns
            if y >= board.rows { Err(Outside) } else { Ok({ x: offset % board.columns, y }) }
        }
    }

    step : Board, Cell, Direction, Edges -> Try(Cell, [Outside, Boundary])
    step = |board, cell, direction, edges| {
        if !contains(board, cell) {
            Err(Outside)
        } else {
            wrap = match edges {
                Edges.Wrap => Bool.True
                Edges.Stop => Bool.False
            }
            match direction {
                Direction.North =>
                    if cell.y > 0 { Ok({ ..cell, y: cell.y - 1 }) }
                    else if wrap { Ok({ ..cell, y: board.rows - 1 }) }
                    else { Err(Boundary) }
                Direction.East =>
                    if cell.x < board.columns - 1 { Ok({ ..cell, x: cell.x + 1 }) }
                    else if wrap { Ok({ ..cell, x: 0 }) }
                    else { Err(Boundary) }
                Direction.South =>
                    if cell.y < board.rows - 1 { Ok({ ..cell, y: cell.y + 1 }) }
                    else if wrap { Ok({ ..cell, y: 0 }) }
                    else { Err(Boundary) }
                Direction.West =>
                    if cell.x > 0 { Ok({ ..cell, x: cell.x - 1 }) }
                    else if wrap { Ok({ ..cell, x: board.columns - 1 }) }
                    else { Err(Boundary) }
            }
        }
    }
}
