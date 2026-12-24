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

    ## Reverse a cardinal direction by 180 degrees.
    opposite : Direction -> Direction
    opposite = |direction| match direction {
        Direction.North => Direction.South
        Direction.East => Direction.West
        Direction.South => Direction.North
        Direction.West => Direction.East
    }

    ## Rotate a cardinal direction 90 degrees clockwise.
    turn_right : Direction -> Direction
    turn_right = |direction| match direction {
        Direction.North => Direction.East
        Direction.East => Direction.South
        Direction.South => Direction.West
        Direction.West => Direction.North
    }

    ## Rotate a cardinal direction 90 degrees counterclockwise.
    turn_left : Direction -> Direction
    turn_left = |direction| match direction {
        Direction.North => Direction.West
        Direction.West => Direction.South
        Direction.South => Direction.East
        Direction.East => Direction.North
    }

    ## Whether an in-bounds cell lies on any outer edge of `board`.
    is_on_edge : Board, Cell -> Bool
    is_on_edge = |board, cell| {
        contains(board, cell)
            and (cell.x == 0 or cell.y == 0 or cell.x + 1 == board.columns or cell.y + 1 == board.rows)
    }

    ## Clamp any cell into a non-empty board, refusing zero-sized boards.
    clamp : Board, Cell -> Try(Cell, [Empty])
    clamp = |board, cell| {
        if board.columns == 0 or board.rows == 0 {
            Err(Empty)
        } else {
            x = if cell.x >= board.columns { board.columns - 1 } else { cell.x }
            y = if cell.y >= board.rows { board.rows - 1 } else { cell.y }
            Ok({ x, y })
        }
    }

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

    ## Distinct non-self neighbors in North, East, South, West order.
    ## On wrapped narrow boards, the first direction to a cell wins.
    neighbors : Board, Cell, Edges -> Try(List(Cell), [Outside])
    neighbors = |board, center, edges| {
        if !contains(board, center) {
            Err(Outside)
        } else {
            directions = [Direction.North, Direction.East, Direction.South, Direction.West]
            Ok(List.fold(directions, [], |found, direction| match step(board, center, direction, edges) {
                Err(_) => found
                Ok(next) =>
                    if same_cell(next, center) or List.any(found, |prior| same_cell(prior, next)) {
                        found
                    } else {
                        List.append(found, next)
                    }
            }))
        }
    }

    ## Shortest cardinal path length on an unobstructed grid. Wrapped axes
    ## take their shorter arc. Refuse an invalid endpoint or oversized sum.
    cardinal_distance : Board, Cell, Cell, Edges -> Try(U64, [Outside, Overflow])
    cardinal_distance = |board, first, second, edges| {
        if !contains(board, first) or !contains(board, second) {
            Err(Outside)
        } else {
            dx = axis_distance(first.x, second.x, board.columns, edges)
            dy = axis_distance(first.y, second.y, board.rows, edges)
            if dy > 18446744073709551615 - dx { Err(Overflow) }
            else { Ok(dx + dy) }
        }
    }

    axis_distance : U64, U64, U64, Edges -> U64
    axis_distance = |first, second, period, edges| {
        gap = if first < second { second - first } else { first - second }
        match edges {
            Edges.Stop => gap
            Edges.Wrap => {
                across_seam = period - gap
                if across_seam < gap { across_seam } else { gap }
            }
        }
    }

    ## Move one cardinal cell toward a target on an unobstructed board.
    ## Prefer the horizontal axis, and on equal wrapped arcs use the
    ## direction that would be chosen without wrapping.
    step_toward : Board, Cell, Cell, Edges -> Try(Cell, [Outside])
    step_toward = |board, origin, target, edges| {
        if !contains(board, origin) or !contains(board, target) {
            Err(Outside)
        } else if same_cell(origin, target) {
            Ok(origin)
        } else {
            direction = if origin.x != target.x {
                if toward_positive(origin.x, target.x, board.columns, edges) { Direction.East }
                else { Direction.West }
            } else {
                if toward_positive(origin.y, target.y, board.rows, edges) { Direction.South }
                else { Direction.North }
            }
            match step(board, origin, direction, edges) {
                Ok(next) => Ok(next)
                Err(_) => Err(Outside)
            }
        }
    }

    toward_positive : U64, U64, U64, Edges -> Bool
    toward_positive = |origin, target, period, edges| {
        positive = origin < target
        gap = if positive { target - origin } else { origin - target }
        match edges {
            Edges.Stop => positive
            Edges.Wrap => if period - gap < gap { !positive } else { positive }
        }
    }

    Route := { distance : U64, next : Cell }.{}
    RouteVisit := { cell : Cell, first : Cell }.{}

    ## Shortest cardinal distance around obstacles on a small board.
    obstacle_distance : Board, Cell, Cell, Edges, List(Cell), U64 -> Try(U64, [Outside, OverCellBudget, Blocked, NoPath])
    obstacle_distance = |area, origin, target, edges, obstacles, max_cells|
        match obstacle_route(area, origin, target, edges, obstacles, max_cells) {
            Ok(route) => Ok(route.distance)
            Err(problem) => Err(problem)
        }

    ## The distance and first move of a shortest unobstructed route around
    ## obstacles. At the target the first move is the origin itself. Equal
    ## routes use the first move in North, East, South, West order.
    ## Limit the board and obstacle list to 256 entries each. Duplicate
    ## obstacles have no effect; invalid positions are refused.
    obstacle_route : Board, Cell, Cell, Edges, List(Cell), U64 -> Try(Route, [Outside, OverCellBudget, Blocked, NoPath])
    obstacle_route = |area, origin, target, edges, obstacles, max_cells| {
        budget = if max_cells < 256 { max_cells } else { 256 }
        if !contains(area, origin) or !contains(area, target) {
            Err(Outside)
        } else {
            match cell_count(area, budget) {
                Err(Empty) => Err(Outside)
                Err(OverCellBudget) => Err(OverCellBudget)
                Ok(_) =>
                    if List.len(obstacles) > 256 {
                        Err(OverCellBudget)
                    } else if List.any(obstacles, |obstacle| !contains(area, obstacle)) {
                        Err(Outside)
                    } else if List.any(obstacles, |obstacle| same_cell(obstacle, origin) or same_cell(obstacle, target)) {
                        Err(Blocked)
                    } else {
                        match obstacle_layer(area, target, edges, [{ cell: origin, first: origin }], List.append(obstacles, origin), 0) {
                            Ok(route) => Ok(route)
                            Err(NoPath) => Err(NoPath)
                        }
                    }
            }
        }
    }

    obstacle_layer : Board, Cell, Edges, List(RouteVisit), List(Cell), U64 -> Try(Route, [NoPath])
    obstacle_layer = |area, target, edges, frontier, excluded, distance| {
        if List.len(frontier) == 0 {
            Err(NoPath)
        } else {
            reached = List.fold(frontier, Err(NoPath), |found, visit| match found {
                Ok(_) => found
                Err(NoPath) => if same_cell(visit.cell, target) { Ok(visit.first) } else { found }
            })
            match reached {
                Ok(next) => Ok({ distance, next })
                Err(NoPath) => {
                    next_layer = List.fold(frontier, { next: [], seen: excluded }, |layer, visit| match neighbors(area, visit.cell, edges) {
                        Err(Outside) => layer
                        Ok(adjacent) => List.fold(adjacent, layer, |wave, candidate|
                            if List.any(wave.seen, |prior| same_cell(prior, candidate)) {
                                wave
                            } else {
                                first = if distance == 0 { candidate } else { visit.first }
                                { next: List.append(wave.next, { cell: candidate, first }), seen: List.append(wave.seen, candidate) }
                            })
                    })
                    obstacle_layer(area, target, edges, next_layer.next, next_layer.seen, distance + 1)
                }
            }
        }
    }

    ## Move a fixed number of cardinal cells in constant time. Stop
    ## rejects overshoot without moving; Wrap reduces a stride modulo
    ## the selected axis. This does not inspect obstacles on the path.
    step_by : Board, Cell, Direction, Edges, U64 -> Try(Cell, [Outside, Boundary])
    step_by = |board, cell, direction, edges, count| {
        if !contains(board, cell) {
            Err(Outside)
        } else {
            match direction {
                Direction.North => match advance_axis(cell.y, board.rows, Bool.False, edges, count) {
                    Ok(y) => Ok({ ..cell, y })
                    Err(Boundary) => Err(Boundary)
                }
                Direction.East => match advance_axis(cell.x, board.columns, Bool.True, edges, count) {
                    Ok(x) => Ok({ ..cell, x })
                    Err(Boundary) => Err(Boundary)
                }
                Direction.South => match advance_axis(cell.y, board.rows, Bool.True, edges, count) {
                    Ok(y) => Ok({ ..cell, y })
                    Err(Boundary) => Err(Boundary)
                }
                Direction.West => match advance_axis(cell.x, board.columns, Bool.False, edges, count) {
                    Ok(x) => Ok({ ..cell, x })
                    Err(Boundary) => Err(Boundary)
                }
            }
        }
    }

    advance_axis : U64, U64, Bool, Edges, U64 -> Try(U64, [Boundary])
    advance_axis = |coordinate, period, positive, edges, count| {
        match edges {
            Edges.Stop =>
                if positive {
                    if count > period - 1 - coordinate { Err(Boundary) }
                    else { Ok(coordinate + count) }
                } else {
                    if count > coordinate { Err(Boundary) }
                    else { Ok(coordinate - count) }
                }
            Edges.Wrap => {
                stride = count % period
                if positive {
                    to_seam = period - coordinate
                    if stride >= to_seam { Ok(stride - to_seam) }
                    else { Ok(coordinate + stride) }
                } else {
                    if stride > coordinate { Ok(period - (stride - coordinate)) }
                    else { Ok(coordinate - stride) }
                }
            }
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

same_cell : Grid.Cell, Grid.Cell -> Bool
same_cell = |left, right| left.x == right.x and left.y == right.y

expect match Grid.opposite(Grid.Direction.North) {
    Grid.Direction.South => Bool.True
    _ => Bool.False
}
expect match Grid.opposite(Grid.Direction.East) {
    Grid.Direction.West => Bool.True
    _ => Bool.False
}
expect match Grid.turn_right(Grid.Direction.North) {
    Grid.Direction.East => Bool.True
    _ => Bool.False
}
expect match Grid.turn_left(Grid.Direction.North) {
    Grid.Direction.West => Bool.True
    _ => Bool.False
}
expect match Grid.turn_right(Grid.turn_left(Grid.Direction.South)) {
    Grid.Direction.South => Bool.True
    _ => Bool.False
}

expect {
    board = { columns: 3, rows: 3 }
    Grid.is_on_edge(board, { x: 0, y: 1 })
        and Grid.is_on_edge(board, { x: 2, y: 2 })
        and !Grid.is_on_edge(board, { x: 1, y: 1 })
        and !Grid.is_on_edge(board, { x: 3, y: 0 })
}

expect match Grid.clamp({ columns: 4, rows: 3 }, { x: 9, y: 5 }) {
    Ok({ x: 3, y: 2 }) => Bool.True
    _ => Bool.False
}
expect match Grid.clamp({ columns: 4, rows: 3 }, { x: 1, y: 1 }) {
    Ok({ x: 1, y: 1 }) => Bool.True
    _ => Bool.False
}
expect match Grid.clamp({ columns: 0, rows: 3 }, { x: 0, y: 0 }) {
    Err(Empty) => Bool.True
    _ => Bool.False
}
