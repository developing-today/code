## Bounded grid sampling for tile maps.
GridLine := {}.{
    Bounds := { columns : U64, rows : U64 }.{}
    Cell := { x : U64, y : U64 }.{}
    Failure := [InvalidBounds, Outside, OverCellBudget].{}

    ## Include both endpoints. Rounded integer interpolation makes the
    ## samples identical in reverse when the endpoints are swapped.
    trace : Bounds, Cell, Cell, U64 -> Try(List(Cell), Failure)
    trace = |bounds, start, finish, max_cells| {
        if bounds.columns == 0 or bounds.rows == 0 or bounds.columns > 4096 or bounds.rows > 4096 {
            Err(Failure.InvalidBounds)
        } else if !inside(bounds, start) or !inside(bounds, finish) {
            Err(Failure.Outside)
        } else {
            dx = distance(start.x, finish.x)
            dy = distance(start.y, finish.y)
            steps = if dx > dy { dx } else { dy }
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

# Bounds keep the numerator comfortably within U64. At an exact half-cell
# the higher coordinate wins, whichever endpoint was passed first.
interpolate : U64, U64, U64, U64 -> U64
interpolate = |start, finish, steps, index| (start * (steps - index) + finish * index + steps / 2) / steps
