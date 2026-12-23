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
    PolylineFailure := [InvalidWaypointCount, SegmentFailure(Failure), OverCellBudget].{}

    ## Exact count for a valid sampled line, without allocating samples.
    ## Consecutive joins count once; revisits count again.
    waypoint_budget : Bounds, List(Cell) -> Try(U64, PolylineFailure)
    waypoint_budget = |bounds, waypoints| {
        if List.len(waypoints) > 64 { Err(PolylineFailure.InvalidWaypointCount) }
        else { match List.get(waypoints, 0) {
            Err(_) => Err(PolylineFailure.InvalidWaypointCount)
            Ok(first) => if bounds.columns == 0 or bounds.rows == 0 or bounds.columns > 4096 or bounds.rows > 4096 {
                Err(PolylineFailure.SegmentFailure(Failure.InvalidBounds))
            } else if List.any(waypoints, |point| !inside(bounds, point)) {
                Err(PolylineFailure.SegmentFailure(Failure.Outside))
            } else {
                (_, needed) = List.fold(List.drop_first(waypoints, 1), (first, 1.U64), |(previous, total), point|
                    (point, total + chebyshev(previous, point)))
                if needed > 65_536 { Err(PolylineFailure.OverCellBudget) } else { Ok(needed) }
            }
        } }
    }

    ## Validate the complete path and output cap before allocating samples.
    trace_waypoints : Bounds, List(Cell), U64 -> Try(List(Cell), PolylineFailure)
    trace_waypoints = |bounds, waypoints, max_cells| match waypoint_budget(bounds, waypoints) {
        Err(reason) => Err(reason)
        Ok(needed) => if needed > max_cells { Err(PolylineFailure.OverCellBudget) }
            else { match List.get(waypoints, 0) {
                Err(_) => Err(PolylineFailure.InvalidWaypointCount)
                Ok(first) => {
                    stitched = List.fold(List.drop_first(waypoints, 1), Ok((first, [first])), |acc, point| match acc {
                        Err(reason) => Err(reason)
                        Ok((previous, samples)) => match trace(bounds, previous, point, 4096) {
                            Err(reason) => Err(PolylineFailure.SegmentFailure(reason))
                            Ok(segment) => Ok((point, List.concat(samples, List.drop_first(segment, 1))))
                        }
                    })
                    match stitched {
                        Err(reason) => Err(reason)
                        Ok((_, samples)) => Ok(samples)
                    }
                }
            } }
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
