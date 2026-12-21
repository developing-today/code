## Bounded grid sampling for tile maps.
GridLine := {}.{
    Bounds := { columns : U64, rows : U64 }.{}
    Cell := { x : U64, y : U64 }.{}
    Failure := [InvalidBounds, Outside, OverCellBudget].{}

    ## Check whether a cell falls within bounds.
    contains : Bounds, Cell -> Bool
    contains = |bounds, cell| inside(bounds, cell)

    ## Chebyshev step distance (max(|dx|, |dy|)) between two cells.
    chebyshev_distance : Cell, Cell -> U64
    chebyshev_distance = |start, finish| chebyshev(start, finish)

    ## Cardinal Manhattan distance (|dx| + |dy|) between two cells.
    manhattan_distance : Cell, Cell -> U64
    manhattan_distance = |start, finish| distance(start.x, finish.x) + distance(start.y, finish.y)

    ## Exact number of cells trace emits between start and finish (inclusive).
    cell_count : Cell, Cell -> U64
    cell_count = |start, finish| chebyshev(start, finish) + 1

    ## Include both endpoints. Rounded integer interpolation makes the
    ## samples identical in reverse when the endpoints are swapped.
    trace : Bounds, Cell, Cell, U64 -> Try(List(Cell), Failure)
    trace = |bounds, start, finish, max_cells| {
        if bounds.columns == 0 or bounds.rows == 0 or bounds.columns > 4096 or bounds.rows > 4096 {
            Err(Failure.InvalidBounds)
        } else if !inside(bounds, start) or !inside(bounds, finish) {
            Err(Failure.Outside)
        } else {
            steps = chebyshev(start, finish)
            if steps + 1 > max_cells { Err(Failure.OverCellBudget) }
            else if steps == 0 { Ok([start]) }
            else {
                Ok(List.map_with_index(List.repeat(Bool.True, steps + 1), |_, index|
                    { x: interpolate(start.x, finish.x, steps, index), y: interpolate(start.y, finish.y, steps, index) }
                ))
            }
        }
    }
}

inside : GridLine.Bounds, GridLine.Cell -> Bool
inside = |bounds, cell| cell.x < bounds.columns and cell.y < bounds.rows

distance : U64, U64 -> U64
distance = |a, b| if a >= b { a - b } else { b - a }

chebyshev : GridLine.Cell, GridLine.Cell -> U64
chebyshev = |start, finish| {
    dx = distance(start.x, finish.x)
    dy = distance(start.y, finish.y)
    if dx > dy { dx } else { dy }
}

# Bounds keep the numerator comfortably within U64. At an exact half-cell
# the higher coordinate wins, whichever endpoint was passed first.
interpolate : U64, U64, U64, U64 -> U64
interpolate = |start, finish, steps, index| (start * (steps - index) + finish * index + steps / 2) / steps
