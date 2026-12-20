import routes.GridPath

Consumer := {}.{}

at : U64, U64 -> GridPath.Cell
at = |x, y| { x, y }

bounds = { columns: 3, rows: 3 }

coords : List(GridPath.Cell) -> List((U64, U64))
coords = |cells| List.map(cells, |p| (p.x, p.y))

middle_open : GridPath.Cell -> Bool
middle_open = |p| p.x != 1 or p.y != 1

expect match GridPath.shortest(bounds, at(0, 1), at(2, 1), 9, middle_open) {
    Ok(path) => coords(path) == [(0, 1), (0, 0), (1, 0), (2, 0), (2, 1)]
    _ => Bool.False
}

expect {
    line = { columns: 4, rows: 1 }
    match (
        GridPath.shortest(line, at(0, 0), at(3, 0), 3, |_| Bool.True),
        GridPath.shortest(line, at(0, 0), at(3, 0), 4, |_| Bool.True),
        GridPath.shortest(line, at(1, 0), at(1, 0), 1, |_| Bool.True),
    ) {
        (Err(GridPath.Failure.SearchLimit), Ok(full), Ok(single)) =>
            coords(full) == [(0, 0), (1, 0), (2, 0), (3, 0)] and coords(single) == [(1, 0)]
        _ => Bool.False
    }
}

wall_open : GridPath.Cell -> Bool
wall_open = |p| p.x != 1

expect match (
    GridPath.shortest(bounds, at(0, 1), at(2, 1), 9, wall_open),
    GridPath.shortest(bounds, at(0, 1), at(1, 1), 9, middle_open),
    GridPath.shortest(bounds, at(3, 0), at(0, 0), 9, |_| Bool.True),
    GridPath.shortest({ columns: 64, rows: 65 }, at(0, 0), at(0, 0), 9, |_| Bool.True),
) {
    (Err(GridPath.Failure.Unreachable), Err(GridPath.Failure.BlockedEndpoint),
        Err(GridPath.Failure.Outside), Err(GridPath.Failure.InvalidBounds)) => Bool.True
    _ => Bool.False
}

delta : U64, U64 -> U64
delta = |a, b| if a >= b { a - b } else { b - a }

expect {
    tiles = List.map_with_index(List.repeat(0.U64, 9), |_, i| at(i % 3, i / 3))
    List.all(tiles, |a| List.all(tiles, |b| match GridPath.shortest(bounds, a, b, 9, |_| Bool.True) {
        Ok(path) => List.len(path) == 1 + delta(a.x, b.x) + delta(a.y, b.y)
        _ => Bool.False
    }))
}

expect match GridPath.cheapest(bounds, at(0, 1), at(2, 1), 9, [1, 1, 1, 1, 20, 1, 1, 1, 1]) {
    Ok(route) => route.cost == 4 and coords(route.cells) == [(0, 1), (0, 0), (1, 0), (2, 0), (2, 1)]
    Err(_) => Bool.False
}

expect {
    line = { columns: 4, rows: 1 }
    match (
        GridPath.cheapest(line, at(0, 0), at(3, 0), 3, [65_535, 2, 3, 4]),
        GridPath.cheapest(line, at(0, 0), at(3, 0), 4, [65_535, 2, 3, 4]),
        GridPath.cheapest(line, at(0, 0), at(0, 0), 1, [65_535, 2, 3, 4]),
    ) {
        (Err(GridPath.WeightedFailure.SearchLimit), Ok(full), Ok(stay)) =>
            full.cost == 9 and coords(full.cells) == [(0, 0), (1, 0), (2, 0), (3, 0)]
            and stay.cost == 0 and coords(stay.cells) == [(0, 0)]
        _ => Bool.False
    }
}

expect {
    line = { columns: 3, rows: 1 }
    match (
        GridPath.cheapest(line, at(0, 0), at(2, 0), 3, [1, 0, 1]),
        GridPath.cheapest(line, at(0, 0), at(2, 0), 3, [1, 1, 0]),
        GridPath.cheapest(line, at(0, 0), at(2, 0), 3, [1, 1, 65_536]),
        GridPath.cheapest(line, at(0, 0), at(2, 0), 3, [1, 1]),
    ) {
        (Err(GridPath.WeightedFailure.Unreachable), Err(GridPath.WeightedFailure.BlockedEndpoint),
         Err(GridPath.WeightedFailure.InvalidCosts), Err(GridPath.WeightedFailure.InvalidCosts)) => Bool.True
        _ => Bool.False
    }
}

# Positive entry costs cannot improve a path by adding a cycle. From one
# corner of a 2x2 square to its opposite corner, the only simple cardinal
# paths go through the east or south cell. Compare those directly,
# without using the search, position, parent, or neighbor helpers.
weighted_square_matches : U64, U64, U64, U64 -> Bool
weighted_square_matches = |start_fee, east_fee, south_fee, goal_fee| {
    actual = GridPath.cheapest({ columns: 2, rows: 2 }, at(0, 0), at(1, 1), 4, [start_fee, east_fee, south_fee, goal_fee])
    if start_fee == 0 or goal_fee == 0 {
        match actual {
            Err(GridPath.WeightedFailure.BlockedEndpoint) => Bool.True
            _ => Bool.False
        }
    } else if east_fee == 0 and south_fee == 0 {
        match actual {
            Err(GridPath.WeightedFailure.Unreachable) => Bool.True
            _ => Bool.False
        }
    } else {
        east_wins = east_fee != 0 and (south_fee == 0 or east_fee <= south_fee)
        match actual {
            Ok(route) =>
                if east_wins {
                    route.cost == east_fee + goal_fee and coords(route.cells) == [(0, 0), (1, 0), (1, 1)]
                } else {
                    route.cost == south_fee + goal_fee and coords(route.cells) == [(0, 0), (0, 1), (1, 1)]
                }
            Err(_) => Bool.False
        }
    }
}

expect {
    fees = [0.U64, 1, 2, 7]
    List.all(fees, |start_fee|
        List.all(fees, |east_fee|
            List.all(fees, |south_fee|
                List.all(fees, |goal_fee| weighted_square_matches(start_fee, east_fee, south_fee, goal_fee))
            )
        )
    )
}

reach_bounds : GridPath.Bounds
reach_bounds = { columns: 3, rows: 2 }
reach_start : GridPath.Cell
reach_start = { x: 0, y: 0 }
reach_costs : List(U64)
reach_costs = [1, 1, 4, 1, 0, 1]

reach_is : U64, U64, List((U64, U64, U64)) -> Bool
reach_is = |ceiling, limit, expected| match GridPath.reachable(reach_bounds, reach_start, ceiling, limit, reach_costs) {
    Err(_) => Bool.False
    Ok(cells) => List.map(cells, |item| (item.cell.x, item.cell.y, item.cost)) == expected
}

expect reach_is(0, 1, [(0, 0, 0)])
expect reach_is(1, 3, [(0, 0, 0), (1, 0, 1), (0, 1, 1)])
expect reach_is(4, 3, [(0, 0, 0), (1, 0, 1), (0, 1, 1)])
expect reach_is(6, 5, [(0, 0, 0), (1, 0, 1), (0, 1, 1), (2, 0, 5), (2, 1, 6)])
expect match GridPath.reachable(reach_bounds, reach_start, 6, 3, reach_costs) {
    Err(GridPath.WeightedFailure.SearchLimit) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable(reach_bounds, reach_start, 0, 0, reach_costs) {
    Err(GridPath.WeightedFailure.SearchLimit) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable(reach_bounds, { x: 1, y: 1 }, 6, 5, reach_costs) {
    Err(GridPath.WeightedFailure.BlockedEndpoint) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable(reach_bounds, { x: 3, y: 0 }, 6, 5, reach_costs) {
    Err(GridPath.WeightedFailure.Outside) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable(reach_bounds, reach_start, 6, 5, [1, 1]) {
    Err(GridPath.WeightedFailure.InvalidCosts) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable({ columns: 257, rows: 1 }, reach_start, 6, 5, reach_costs) {
    Err(GridPath.WeightedFailure.InvalidBounds) => Bool.True
    _ => Bool.False
}
