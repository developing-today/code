## Bounded grid sampling for tile maps.
GridLine := {}.{
    Bounds := { columns : U64, rows : U64 }.{}
    Cell := { x : U64, y : U64 }.{}
    Failure := [InvalidBounds, Outside, OverCellBudget].{}

    ## Check whether bounds have positive dimensions within the 4096x4096 limit.
    is_valid_bounds : Bounds -> Bool
    is_valid_bounds = |bounds|
        bounds.columns > 0 and bounds.rows > 0 and bounds.columns <= 4096 and bounds.rows <= 4096

    ## Total number of cells in the grid bounds.
    area : Bounds -> U64
    area = |bounds| bounds.columns * bounds.rows

    ## Check whether a cell falls within bounds.
    contains : Bounds, Cell -> Bool
    contains = |bounds, cell| inside(bounds, cell)

    ## Check whether two cells are 8-way neighbors (Chebyshev distance 1).
    is_adjacent : Cell, Cell -> Bool
    is_adjacent = |first, second| chebyshev(first, second) == 1

    ## Check whether two cells share a cardinal edge (Manhattan distance 1).
    is_orthogonal_adjacent : Cell, Cell -> Bool
    is_orthogonal_adjacent = |first, second|
        distance(first.x, second.x) + distance(first.y, second.y) == 1

    ## Clamp a cell coordinate into valid bounds.
    clamp : Bounds, Cell -> Try(Cell, Failure)
    clamp = |bounds, cell| {
        if !is_valid_bounds(bounds) {
            Err(Failure.InvalidBounds)
        } else {
            clamped_x = if cell.x < bounds.columns { cell.x } else { bounds.columns - 1 }
            clamped_y = if cell.y < bounds.rows { cell.y } else { bounds.rows - 1 }
            Ok({ x: clamped_x, y: clamped_y })
        }
    }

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
        if !is_valid_bounds(bounds) {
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

expect {
    GridLine.is_valid_bounds({ columns: 16, rows: 8 })
    and !GridLine.is_valid_bounds({ columns: 0, rows: 8 })
    and !GridLine.is_valid_bounds({ columns: 4097, rows: 8 })
    and GridLine.area({ columns: 16, rows: 8 }) == 128
}

expect {
    origin = { x: 2, y: 2 }
    GridLine.is_adjacent(origin, { x: 3, y: 3 })
    and !GridLine.is_adjacent(origin, origin)
    and GridLine.is_orthogonal_adjacent(origin, { x: 2, y: 3 })
    and !GridLine.is_orthogonal_adjacent(origin, { x: 3, y: 3 })
}

expect {
    bounds = { columns: 5, rows: 4 }
    match (
        GridLine.clamp(bounds, { x: 9, y: 7 }),
        GridLine.clamp(bounds, { x: 2, y: 1 }),
        GridLine.clamp({ columns: 0, rows: 4 }, { x: 0, y: 0 }),
    ) {
        (Ok({ x: 4, y: 3 }), Ok({ x: 2, y: 1 }), Err(GridLine.Failure.InvalidBounds)) => Bool.True
        _ => Bool.False
    }
}

expect {
    bounds = { columns: 8, rows: 8 }
    start = { x: 1, y: 1 }
    finish = { x: 4, y: 2 }
    GridLine.cell_count(start, finish) == 4
    and match (GridLine.trace(bounds, start, finish, 4), GridLine.trace(bounds, finish, start, 4)) {
        (Ok(fwd), Ok(rev)) => fwd == List.reverse(rev)
        _ => Bool.False
    }
}
